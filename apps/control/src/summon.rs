//! Appearing on request, and only one control centre at a time.
//!
//! The same pattern as the launcher's (copied rather than shared while the launcher is being
//! reworked; the two could move to `shellman_core` together). The process stays resident with
//! its window hidden. Running `shellman-control.exe` again finds the first one through a named
//! mutex, signals it through a named event, and exits at once; the resident process then shows
//! its window, or hides it if it is showing. `SHELLMAN_INSTANCE` is appended to both names, so a
//! test copy can run beside the real one.
//!
//! Every move, size, show and hide of the window is posted to the window itself and done in a
//! subclass of its window procedure (`window_proc`). GPUI hears of a new size through the
//! window's own messages; a size changed while GPUI is in the middle of an update (in a render,
//! or a timer the view runs) would reach it while it is busy and be lost, and the window would
//! keep drawing at its old size.

use crate::place;
use shellman_core::outside;
use shellman_gpui::motion;
use shellman_gpui::wake::Waker;
use shellman_ui::glass;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetCursorPos, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, PostMessageW,
    SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, ASFW_ANY, GWL_EXSTYLE, GWL_STYLE,
    HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, WM_APP, WS_CAPTION,
    WS_EX_APPWINDOW, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
};

/// The environment variable that names a separate instance, for testing.
pub const INSTANCE_VAR: &str = "SHELLMAN_INSTANCE";
/// A summon this soon after a click outside closed the panel is that same click reaching the
/// top bar's button: it closes, it does not reopen.
const CLICK_CLOSE_GRACE: Duration = Duration::from_millis(500);

/// The subclass id on the panel's window.
const SUBCLASS: usize = 0x6374_726c;
/// Posted to the window: show it on the monitor under the pointer (`Shared::monitor` and the rest).
const MSG_SHOW: u32 = WM_APP + 0x51;
/// Posted to the window: put it out of sight (`park`).
const MSG_PARK: u32 = WM_APP + 0x52;
/// Posted to the window: move and size it to `Shared::want`.
const MSG_PLACE: u32 = WM_APP + 0x53;
/// Posted to the window: ask for the keyboard focus again.
const MSG_FOCUS: u32 = WM_APP + 0x54;

/// Whether this process is the resident one; if not, the resident one has been signalled and
/// this process has nothing more to do.
pub enum Claim {
    Resident(Instance),
    Signalled,
}

/// The resident process's end of the signal.
pub struct Instance {
    event: HANDLE,
    /// Keeps the mutex alive for as long as the process runs.
    _mutex: HANDLE,
}

/// What the window, its window procedure and the signal thread tell each other.
#[derive(Default)]
pub struct Shared {
    /// Whether the panel is showing (or about to: a show is posted).
    showing: AtomicBool,
    hide_requested: AtomicBool,
    /// Counts showings, so the view notices a new one.
    shown: AtomicU32,
    /// The monitor the panel shows on, `(left, top, right, bottom)` in pixels, and its scale.
    monitor: Mutex<Option<Monitor>>,
    /// The content's height in points, as last laid out (f32 bits).
    height: AtomicU32,
    /// Where the window should be, for the next `MSG_PLACE`.
    want: Mutex<Option<place::Px>>,
    /// Frames still to lay out at the right size before the panel is let out from behind the cloak.
    reveal: AtomicU32,
    /// Frames laid out since the showing began, so a size that never settles still reveals.
    waited: AtomicU32,
    /// When a click outside last closed the panel.
    closed_by_click: Mutex<Option<Instant>>,
    /// Wakes the view (a showing, a hide request).
    waker: Mutex<Option<Waker>>,
    /// A preview (`--gpui-preview`): shown without taking the focus by a synthesised key.
    preview: AtomicBool,
}

impl Shared {
    pub fn new(waker: Waker, preview: bool) -> Self {
        let shared = Self::default();
        if let Ok(mut w) = shared.waker.lock() {
            *w = Some(waker);
        }
        shared.preview.store(preview, Ordering::Relaxed);
        shared
    }

    pub fn take_hide_request(&self) -> bool {
        self.hide_requested.swap(false, Ordering::AcqRel)
    }

    pub fn shown_count(&self) -> u32 {
        self.shown.load(Ordering::Acquire)
    }

    pub fn closed_by_click(&self) {
        if let Ok(mut at) = self.closed_by_click.lock() {
            *at = Some(Instant::now());
        }
    }

    fn height(&self) -> f32 {
        f32::from_bits(self.height.load(Ordering::Relaxed))
    }

    fn wake(&self) {
        if let Some(w) = self.waker.lock().ok().and_then(|w| w.clone()) {
            w.wake();
        }
    }
}

/// How many frames a showing waits behind the cloak, once the window has its size: the first
/// ones are laid out for a size and style the window has not settled on, and Windows would show
/// them (a panel at the wrong height) for an instant.
const REVEAL_AFTER: u32 = 3;
/// A showing whose size has not settled after this many frames is revealed anyway.
const REVEAL_AT_MOST: u32 = 30;

/// A monitor's rectangle `(left, top, right, bottom)` in pixels, and its scale.
type Monitor = ((i32, i32, i32, i32), f32);

/// The mutex and event names, with the instance's suffix.
fn names(instance: Option<&str>) -> (String, String) {
    let suffix = instance.filter(|s| !s.is_empty()).map(|s| format!("-{s}")).unwrap_or_default();
    (
        format!("Local\\shellman-control-summon{suffix}"),
        format!("Local\\shellman-control-resident{suffix}"),
    )
}

/// Become the resident process, or signal the one that is. Both sides create the event before
/// the mutex, so whichever order two starts interleave in, the one that loses the mutex finds
/// the event.
pub fn claim(background: bool) -> Claim {
    let instance = std::env::var(INSTANCE_VAR).ok();
    let (event_name, mutex_name) = names(instance.as_deref());
    unsafe {
        let Ok(event) = CreateEventW(None, false, false, &HSTRING::from(event_name)) else {
            // Cannot coordinate; run on our own rather than not at all.
            return Claim::Resident(Instance { event: HANDLE::default(), _mutex: HANDLE::default() });
        };
        let mutex = CreateMutexW(None, false, &HSTRING::from(mutex_name));
        if mutex.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS {
            // The resident process may take the foreground for the window it is about to show.
            // A `--background` start only asks for a resident to exist: it is there, so no
            // signal (which would pop the panel open).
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
    /// Show the window now, as if the exe had been run again.
    pub fn summon(&self) {
        if !self.event.is_invalid() {
            unsafe {
                let _ = SetEvent(self.event);
            }
        }
    }

    /// Serve summons for the window `hwnd` from a thread of its own, until the process ends.
    pub fn serve(&self, hwnd: isize, shared: Arc<Shared>) {
        if self.event.is_invalid() {
            return;
        }
        let event = self.event.0 as isize;
        std::thread::spawn(move || {
            let event = HANDLE(event as *mut _);
            // The event wakes this thread, so nothing polls while the panel is hidden.
            while unsafe { WaitForSingleObject(event, INFINITE) }.0 == 0 {
                shellman_core::timing::mark_mem("summon received");
                let just_closed = shared
                    .closed_by_click
                    .lock()
                    .ok()
                    .and_then(|mut at| at.take())
                    .is_some_and(|at| at.elapsed() < CLICK_CLOSE_GRACE);
                if shared.showing.load(Ordering::Acquire) {
                    shared.hide_requested.store(true, Ordering::Release);
                    shared.wake();
                } else if !just_closed {
                    request_show(hwnd, &shared);
                }
            }
        });
    }
}

/// Show the panel: the window does it in its own window procedure (see the module's notes),
/// then wakes the view.
pub fn request_show(hwnd: isize, shared: &Shared) {
    shared.showing.store(true, Ordering::Release);
    post(hwnd, MSG_SHOW);
}

/// Put the panel out of sight. Called by the view itself.
pub fn hide(hwnd: isize, shared: &Shared) {
    shared.showing.store(false, Ordering::Release);
    shared.reveal.store(0, Ordering::Release);
    post(hwnd, MSG_PARK);
}

/// Ask for the keyboard focus again (it did not arrive with the showing).
pub fn refocus(hwnd: isize) {
    post(hwnd, MSG_FOCUS);
}

fn post(hwnd: isize, msg: u32) {
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0));
        }
    }
}

/// Set the window up as resident and out of sight: cloaked, and a tool window, so it is never
/// listed as a running app; and give its window procedure the panel's own messages. Called
/// once, before the window is first shown. `shared` lives as long as the window (the process).
pub fn prepare(hwnd: isize, shared: Arc<Shared>) {
    glass::cloak(hwnd, true);
    tool_window(HWND(hwnd as *mut _));
    // The window procedure holds one reference for as long as the process runs.
    let data = Arc::into_raw(shared) as usize;
    unsafe {
        let _ = SetWindowSubclass(HWND(hwnd as *mut _), Some(window_proc), SUBCLASS, data);
    }
}

/// The panel's own messages, done here rather than where they were asked for: see the module's
/// notes.
unsafe extern "system" fn window_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    data: usize,
) -> LRESULT {
    // SAFETY: `data` is the `Arc<Shared>` leaked in `prepare`, never released.
    let shared: &'static Shared = unsafe { &*(data as *const Shared) };
    match msg {
        MSG_SHOW => {
            if shared.showing.load(Ordering::Acquire) {
                if show(hwnd, shared) {
                    shellman_core::timing::mark("window shown (cloaked)");
                    shared.shown.fetch_add(1, Ordering::AcqRel);
                } else {
                    shared.showing.store(false, Ordering::Release);
                }
                shared.wake();
            }
            LRESULT(0)
        }
        MSG_PARK => {
            if !shared.showing.load(Ordering::Acquire) {
                // Up into the top bar and away (`motion`), then parked, unless summoned again.
                let h = hwnd.0 as isize;
                motion::conceal(h, motion::FLYOUT, move || {
                    if !shared.showing.load(Ordering::Acquire) {
                        park(h);
                    }
                });
            }
            LRESULT(0)
        }
        MSG_PLACE => {
            if let Some(want) = shared.want.lock().ok().and_then(|w| *w) {
                place_now(hwnd, want);
            }
            LRESULT(0)
        }
        MSG_FOCUS => {
            unsafe {
                let _ = SetForegroundWindow(hwnd);
            }
            shellman_gpui::surface::keep_glass_under(hwnd.0 as isize);
            LRESULT(0)
        }
        _ => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}

/// Out of sight: cloaked (with its glass), shrunk so its buffers go (`shellman_ui::park`), and
/// hidden, which hands the focus back to the window below. A hidden GPUI window draws nothing,
/// so a hidden panel costs nothing; `show` sets the size again.
fn park(hwnd: isize) {
    glass::cloak(hwnd, true);
    shellman_ui::park::shrink(hwnd);
    unsafe {
        let _ = ShowWindow(HWND(hwnd as *mut _), SW_HIDE);
    }
}

/// A tool window, never an app window: the dock and the window list leave it out.
fn tool_window(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let tool = (ex & !WS_EX_APPWINDOW.0) | WS_EX_TOOLWINDOW.0;
        if tool != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, tool as isize);
        }
    }
}

/// Show the panel on the monitor under the pointer, and take the keyboard focus. False when
/// the monitor could not be read.
fn show(hwnd: HWND, shared: &Shared) -> bool {
    unsafe {
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let test = test_point();
        if let Some(p) = test {
            at = p;
        }
        let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return false;
        }
        let (mut dpi_x, mut dpi_y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let scale = dpi_x as f32 / 96.0;
        // The panel hangs just under the top bar, which reserves its space (islands and the gap
        // below them) out of the work area, and stops at the work area's bottom, so it never
        // covers the tray island or runs under the dock. On a monitor without a top bar it keeps
        // a gap from the screen's edge.
        let (m, work) = (info.rcMonitor, info.rcWork);
        let top = if work.top > m.top { work.top } else { m.top + (place::GAP * scale).round() as i32 };
        let rect = (m.left, top, m.right, work.bottom.min(m.bottom));
        if let Ok(mut slot) = shared.monitor.lock() {
            *slot = Some((rect, scale));
        }
        let r = place::panel_rect(rect, scale, shared.height());
        if let Ok(mut want) = shared.want.lock() {
            *want = Some(r);
        }
        // Placed while still cloaked, so it is never seen where it was or at a passing size.
        glass::cloak(hwnd.0 as isize, true);
        strip_frame(hwnd);
        tool_window(hwnd);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), r.x, r.y, r.w, r.h, SWP_SHOWWINDOW | SWP_FRAMECHANGED);
        // Still cloaked: the view lets it out once a few frames have been laid out at its size.
        shared.waited.store(0, Ordering::Release);
        shared.reveal.store(REVEAL_AFTER, Ordering::Release);
        outside::set_rect(r.x, r.y, r.w, r.h);
        if shared.preview.load(Ordering::Relaxed) {
            let _ = SetForegroundWindow(hwnd);
        } else if test.is_none() {
            take_foreground(hwnd);
        }
        // Taking the foreground can raise the window over its glass.
        shellman_gpui::surface::keep_glass_under(hwnd.0 as isize);
        true
    }
}

/// Keep the window where it belongs for content `height` points tall: called on every frame
/// while the panel shows, it corrects a height change, and Windows resizing the window when it
/// lands on a monitor with another scale.
pub fn fit(hwnd: isize, shared: &Shared, height: f32) {
    shared.height.store(height.to_bits(), Ordering::Relaxed);
    let Some((rect, scale)) = shared.monitor.lock().ok().and_then(|m| *m) else {
        return;
    };
    let want = place::panel_rect(rect, scale, height);
    if let Ok(mut w) = shared.want.lock() {
        *w = Some(want);
    }
    let h = HWND(hwnd as *mut _);
    let have = window_rect(h);
    let caption = unsafe { GetWindowLongPtrW(h, GWL_STYLE) as u32 } & (WS_CAPTION.0 | WS_THICKFRAME.0) != 0;
    // While it slides into place (`motion`) only a wrong size needs fixing.
    let sliding = motion::moving(hwnd) && have.is_some_and(|r| r.w == want.w && r.h == want.h);
    if (have != Some(want) && !sliding) || caption {
        post(hwnd, MSG_PLACE);
    }
    outside::set_rect(want.x, want.y, want.w, want.h);
}

/// After a frame laid out while the panel shows: whether the window has the size it should,
/// and, once a few such frames have been drawn, let it out from behind the cloak. True while
/// more frames are wanted for that.
pub fn reveal(hwnd: isize, shared: &Shared, drawn: (f32, f32), scale: f32) -> bool {
    let waiting = shared.reveal.load(Ordering::Acquire);
    if waiting == 0 {
        return false;
    }
    let want = shared.want.lock().ok().and_then(|w| *w);
    let have = window_rect(HWND(hwnd as *mut _));
    // The frame is drawn at the window's size as GPUI knows it, which follows a move a message later.
    let drawn_px = ((drawn.0 * scale).round() as i32, (drawn.1 * scale).round() as i32);
    let settled = want.is_some_and(|w| have == Some(w) && (drawn_px.0 - w.w).abs() <= 1 && (drawn_px.1 - w.h).abs() <= 1);
    let waited = shared.waited.fetch_add(1, Ordering::AcqRel) + 1;
    if settled || waited >= REVEAL_AT_MOST {
        shared.reveal.store(waiting - 1, Ordering::Release);
        if waiting == 1 || waited >= REVEAL_AT_MOST {
            shared.reveal.store(0, Ordering::Release);
            // Out from behind the cloak, dropping from the top bar into place.
            motion::reveal(hwnd, motion::FLYOUT);
            shellman_core::timing::mark("uncloaked");
            return false;
        }
    }
    true
}

fn window_rect(hwnd: HWND) -> Option<place::Px> {
    let mut now = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut now) }.ok()?;
    Some(place::Px { x: now.left, y: now.top, w: now.right - now.left, h: now.bottom - now.top })
}

/// Move and size the window to `want`. The content fills the whole client area, so a caption the
/// window library gave the window back would cover the top of the panel: take it off again, with
/// the frame recalculated.
fn place_now(hwnd: HWND, want: place::Px) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let mut flags = SWP_NOZORDER | SWP_NOACTIVATE;
        if style & (WS_CAPTION.0 | WS_THICKFRAME.0) != 0 {
            strip_frame(hwnd);
            flags |= SWP_FRAMECHANGED;
        } else if window_rect(hwnd) == Some(want) {
            return;
        }
        let _ = SetWindowPos(hwnd, None, want.x, want.y, want.w, want.h, flags);
    }
}

/// Windows lets a process take the foreground only in narrow cases, chiefly when it sent the
/// last input; the top bar that summons the panel never takes the focus, so the first request
/// is often refused. Then one press of a key no keyboard has (the switcher's trick) makes this
/// process the last input's sender, and the second request is granted.
fn take_foreground(hwnd: HWND) {
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        if GetForegroundWindow() == hwnd {
            return;
        }
        send_mask();
        let _ = SetForegroundWindow(hwnd);
    }
}

/// One press and release of VK 0xE8, which is unassigned.
fn send_mask() {
    let key = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: flags, ..Default::default() },
        },
    };
    let inputs = [key(Default::default()), key(KEYEVENTF_KEYUP)];
    unsafe {
        SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

/// No caption, system menu or sizing frame: over glass, Windows would otherwise draw its
/// caption buttons into the panel. Done on every showing, in case the window library re-applied
/// its own styles.
fn strip_frame(hwnd: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let bare = style & !(WS_CAPTION.0 | WS_SYSMENU.0 | WS_THICKFRAME.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0);
        if bare != style {
            SetWindowLongPtrW(hwnd, GWL_STYLE, bare as isize);
        }
    }
}

/// A test copy (`SHELLMAN_INSTANCE` set) can be shown on a chosen monitor with
/// `SHELLMAN_TEST_AT=x,y` (a point in screen pixels), as the launcher can; it then never takes the
/// keyboard (no synthesised key), so it can be measured beside someone's work.
fn test_point() -> Option<POINT> {
    std::env::var(INSTANCE_VAR).ok().filter(|i| !i.is_empty())?;
    let at = std::env::var("SHELLMAN_TEST_AT").ok()?;
    let (x, y) = at.split_once(',')?;
    Some(POINT { x: x.trim().parse().ok()?, y: y.trim().parse().ok()? })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instances_get_their_own_names() {
        let (event, mutex) = names(None);
        assert_eq!(event, "Local\\shellman-control-summon");
        assert_eq!(mutex, "Local\\shellman-control-resident");
        assert_eq!(names(Some("")), names(None));
        let (event, mutex) = names(Some("test"));
        assert!(event.ends_with("-summon-test") && mutex.ends_with("-resident-test"));
    }
}
