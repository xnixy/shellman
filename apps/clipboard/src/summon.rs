//! Showing the panel on request (Win+V, through the switcher's hook), and only one history at a
//! time.
//!
//! As the launcher does: the process stays resident with its window cloaked and shrunk; running
//! `shellman-clipboard.exe` again (or setting `Local\shellman-clipboard-summon<instance>`) shows
//! the panel, or hides it when it is up. On showing, the window that was in front is remembered,
//! to paste into, and the panel is put under its text caret (or the pointer) on that monitor, at
//! that monitor's scale.

use crate::place;
use shellman_gpui::wake::Waker;
use shellman_ui::glass;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::Arc;
use windows::core::HSTRING;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowRect, GetWindowThreadProcessId,
    SetForegroundWindow, SetWindowPos, ShowWindow, ASFW_ANY, GUITHREADINFO, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SW_HIDE, SW_SHOWNOACTIVATE,
};

/// The panel's size in logical pixels.
pub const WIDTH: f32 = 380.0;
pub const HEIGHT: f32 = 500.0;
/// Its corner radius: Glasshouse's dialog.
pub const RADIUS: f32 = shellman_ui::theme::shape::DIALOG;

pub enum Claim {
    Resident(Instance),
    Signalled,
}

/// The resident history's end of the signal.
pub struct Instance {
    event: HANDLE,
    _mutex: HANDLE,
}

/// What the window and the signal thread tell each other.
#[derive(Default)]
pub struct Shared {
    hide_requested: AtomicBool,
    shown: AtomicU32,
    showing: AtomicBool,
    /// The window that was in front when the panel was asked for: where a pick is pasted.
    target: AtomicIsize,
}

impl Shared {
    pub fn mark_hidden(&self) {
        self.showing.store(false, Ordering::Release);
    }

    pub fn is_showing(&self) -> bool {
        self.showing.load(Ordering::Acquire)
    }

    pub fn take_hide_request(&self) -> bool {
        self.hide_requested.swap(false, Ordering::AcqRel)
    }

    pub fn shown_count(&self) -> u32 {
        self.shown.load(Ordering::Acquire)
    }

    pub fn target(&self) -> isize {
        self.target.load(Ordering::Acquire)
    }

    /// The preview shows itself once, as if it had been summoned.
    pub fn mark_preview_shown(&self) {
        self.showing.store(true, Ordering::Release);
        self.shown.fetch_add(1, Ordering::AcqRel);
    }
}

/// A kernel object's name, with `SHELLMAN_INSTANCE` added so a test copy has its own.
fn name(what: &str) -> HSTRING {
    let instance = std::env::var("SHELLMAN_INSTANCE").unwrap_or_default();
    HSTRING::from(format!("Local\\shellman-clipboard-{what}{instance}"))
}

/// Become the resident history, or signal the one that is (unless only `background` was asked).
pub fn claim(background: bool) -> Claim {
    unsafe {
        let Ok(event) = CreateEventW(None, false, false, &name("summon")) else {
            return Claim::Resident(Instance { event: HANDLE::default(), _mutex: HANDLE::default() });
        };
        let mutex = CreateMutexW(None, false, &name("resident"));
        if mutex.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS {
            if !background {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = SetEvent(event);
            }
            return Claim::Signalled;
        }
        Claim::Resident(Instance { event, _mutex: mutex.unwrap_or_default() })
    }
}

impl Instance {
    /// No instance: the preview, which must not answer summons meant for the real history.
    pub fn detached() -> Self {
        Self { event: HANDLE::default(), _mutex: HANDLE::default() }
    }

    /// Show the panel now, as if it had been asked for.
    pub fn summon(&self) {
        if !self.event.is_invalid() {
            unsafe {
                let _ = SetEvent(self.event);
            }
        }
    }

    /// Serve summons for the window `hwnd` from a thread of its own; `wake` has the window look
    /// at `shared` again.
    pub fn serve(&self, hwnd: isize, wake: Waker, shared: Arc<Shared>) {
        if self.event.is_invalid() {
            return;
        }
        let event = self.event.0 as isize;
        std::thread::spawn(move || {
            let event = HANDLE(event as *mut _);
            while unsafe { WaitForSingleObject(event, INFINITE) }.0 == 0 {
                shellman_core::timing::mark_mem("summon received");
                if shared.showing.load(Ordering::Acquire) {
                    shared.hide_requested.store(true, Ordering::Release);
                } else {
                    let front = unsafe { GetForegroundWindow() };
                    if front.0 as isize != hwnd {
                        shared.target.store(front.0 as isize, Ordering::Release);
                    }
                    shared.showing.store(true, Ordering::Release);
                    shared.shown.fetch_add(1, Ordering::AcqRel);
                    show(HWND(hwnd as *mut _), front, test_point().is_none());
                    shellman_core::timing::mark("window shown");
                }
                wake.wake();
            }
        });
    }
}

/// Set the window up as resident and out of sight. Called once, before it is first shown.
pub fn prepare(hwnd: isize) {
    glass::cloak(hwnd, true);
    shellman_ui::park::shrink(hwnd);
}

/// Out of sight: cloaked and shrunk, its buffers let go. Hiding and showing again without
/// activating hands the keyboard to the window behind. Outside a GPUI update only.
pub fn hide(hwnd: isize) {
    glass::cloak(hwnd, true);
    shellman_ui::park::shrink(hwnd);
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

pub fn is_visible(hwnd: isize) -> bool {
    unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(HWND(hwnd as *mut _)) }.as_bool()
        && !glass::is_cloaked(hwnd)
}

/// The preview: placed like a summoned panel, leaving the keyboard where it is.
pub fn show_preview(hwnd: isize) {
    let front = unsafe { GetForegroundWindow() };
    show(HWND(hwnd as *mut _), front, false);
}

/// Place the panel by the caret of `front` (or the pointer), and show it, with the keyboard
/// when `take_keyboard`.
fn show(hwnd: HWND, front: HWND, take_keyboard: bool) {
    let anchor = test_point().map(|p| [p.x, p.y, p.x, p.y]).or_else(|| caret(front)).unwrap_or_else(pointer);
    unsafe {
        let monitor = MonitorFromPoint(POINT { x: anchor[0], y: anchor[3] }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
        let (mut dpi_x, mut dpi_y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let scale = dpi_x as f32 / 96.0;
        let w = info.rcWork;
        let size = ((WIDTH * scale) as i32, (HEIGHT * scale) as i32);
        let gap = (place::GAP as f32 * scale) as i32;
        let (x, y, w, h) = place::panel_at(anchor, [w.left, w.top, w.right, w.bottom], size, gap);
        glass::cloak(hwnd.0 as isize, true);
        let flags = SWP_SHOWWINDOW | if take_keyboard { Default::default() } else { SWP_NOACTIVATE };
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, flags);
        // Onto a monitor of another scale, GPUI resizes the window to keep its logical size;
        // the place is set once more.
        let mut now = RECT::default();
        if GetWindowRect(hwnd, &mut now).is_ok() && now != (RECT { left: x, top: y, right: x + w, bottom: y + h }) {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        }
        glass::cloak(hwnd.0 as isize, false);
        if take_keyboard {
            take_foreground(hwnd);
        }
    }
}

/// The text caret of the window in front, in screen pixels, when it shows a system caret
/// (classic edit fields, Notepad, most browsers' text fields). `[left, top, right, bottom]`.
fn caret(front: HWND) -> Option<place::Rect> {
    if front.is_invalid() {
        return None;
    }
    unsafe {
        let thread = GetWindowThreadProcessId(front, None);
        let mut info = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(thread, &mut info).ok()?;
        if info.hwndCaret.is_invalid() {
            return None;
        }
        let r = info.rcCaret;
        let mut a = POINT { x: r.left, y: r.top };
        let mut b = POINT { x: r.right, y: r.bottom };
        if !ClientToScreen(info.hwndCaret, &mut a).as_bool() || !ClientToScreen(info.hwndCaret, &mut b).as_bool() {
            return None;
        }
        Some([a.x, a.y, b.x, b.y])
    }
}

fn pointer() -> place::Rect {
    let mut at = POINT::default();
    let _ = unsafe { GetCursorPos(&mut at) };
    [at.x, at.y, at.x, at.y]
}

/// Ask for the keyboard again (it did not arrive, or flickered while the window settled).
pub fn focus(hwnd: isize) {
    if hwnd != 0 && test_point().is_none() {
        take_foreground(HWND(hwnd as *mut _));
    }
}

/// Give `hwnd` the foreground. Windows refuses it to a process that did not get the last input;
/// then one press of a key no keyboard has (0xE8) makes this process the last input's sender.
fn take_foreground(hwnd: HWND) {
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        if GetForegroundWindow() != hwnd {
            let key = |flags| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: flags, ..Default::default() } },
            };
            SendInput(&[key(Default::default()), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
            let _ = SetForegroundWindow(hwnd);
        }
    }
    shellman_gpui::surface::keep_glass_under(hwnd.0 as isize);
}

/// A test copy (`SHELLMAN_INSTANCE` set) can be shown at `SHELLMAN_TEST_AT=x,y` (screen pixels),
/// and then never takes the keyboard.
fn test_point() -> Option<POINT> {
    std::env::var("SHELLMAN_INSTANCE").ok().filter(|i| !i.is_empty())?;
    let at = std::env::var("SHELLMAN_TEST_AT").ok()?;
    let (x, y) = at.split_once(',')?;
    Some(POINT { x: x.trim().parse().ok()?, y: y.trim().parse().ok()? })
}
