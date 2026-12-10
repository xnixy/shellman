//! Appearing on request, and only one launcher at a time.
//!
//! The process stays resident with its window out of sight (cloaked; see `hide`). Running
//! `shellman-launcher.exe` again finds the first one through a named mutex, signals it through a
//! named event, and exits at once; the resident process then shows its window (or hides it, if it
//! is already showing). Two more events ask for a mode: `run` (Win+R, or `--run`) for the run
//! mode, `search` (Win+S, or `--search`) for the search; what each does depends on what is showing
//! (`decide`).
//! Showing is a few Win32 calls on a window that already exists, so there is no start-up cost
//! at the moment of summoning.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU8, Ordering};
use shellman_gpui::wake::Waker;
use std::sync::Arc;
use windows::core::HSTRING;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HMONITOR, MONITORINFO,
    MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, SetEvent, WaitForMultipleObjects, INFINITE,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use shellman_gpui::motion;
use shellman_ui::glass;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetCursorPos, GetForegroundWindow, GetWindowRect, IsIconic,
    IsWindowVisible, GetWindowLongPtrW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, ASFW_ANY, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, SET_WINDOW_POS_FLAGS, SWP_FRAMECHANGED, SWP_NOACTIVATE,
    SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNOACTIVATE, WS_CAPTION, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
};

/// The panel's size in logical pixels, where its centre sits in the work area (a little above the middle),
/// and the margin it keeps from the work area's edges.
pub const WIDTH: f32 = 560.0;
pub const HEIGHT: f32 = 560.0;
const CENTRE_FRACTION: f64 = 0.46;
const MARGIN: f32 = 24.0;
/// The panel's corner radius in logical pixels: Glasshouse's dialog.
pub const RADIUS: f32 = shellman_ui::theme::shape::DIALOG;

/// What the panel is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Mode {
    /// The app grid and search (the Win key, the bar's button, Win+S).
    #[default]
    Apps = 0,
    /// The run box (Win+R).
    Run = 1,
}

/// What a summon asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Show the launcher, or hide it (the Win key, the bar's button, running it again).
    Toggle = 0,
    /// Win+R.
    Run = 1,
    /// Win+S.
    Search = 2,
}

/// What to do about a summon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Hide,
    Show(Mode),
    /// Already showing: change to this mode.
    Switch(Mode),
}

/// The whole rule. A key for what is showing hides it, as the Win key does; a key for the other
/// mode changes to it; anything shows the launcher when it is hidden.
pub fn decide(ask: Ask, showing: bool, mode: Mode) -> Action {
    let wanted = if ask == Ask::Run { Mode::Run } else { Mode::Apps };
    match (ask, showing) {
        (_, false) => Action::Show(wanted),
        (Ask::Toggle, true) => Action::Hide,
        (_, true) if mode == wanted => Action::Hide,
        (_, true) => Action::Switch(wanted),
    }
}

/// Whether this process is the resident launcher; if not, the resident one has been signalled
/// and this process has nothing more to do.
pub enum Claim {
    Resident(Instance),
    Signalled,
}

/// The resident launcher's end of the signal.
pub struct Instance {
    event: HANDLE,
    /// The run and search events, in `Ask` order after `event`.
    modes: [HANDLE; 2],
    /// Keeps the mutex alive for as long as the process runs.
    _mutex: HANDLE,
}

/// What the window and the signal thread tell each other.
#[derive(Default)]
pub struct Shared {
    /// The signal thread asks the window to hide itself (it owns the state to reset).
    hide_requested: AtomicBool,
    /// Counts showings, so the window notices a new one.
    shown: AtomicU32,
    /// Whether the panel is up, as this launcher last set it.
    showing: AtomicBool,
    /// The mode asked for (`Mode` as a number), and how many times it was set, so the window
    /// notices each.
    mode: AtomicU8,
    mode_set: AtomicU32,
}

impl Shared {
    /// The window hid itself.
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

    /// The preview shows itself once, as if it had been summoned.
    pub fn mark_preview_shown(&self) {
        self.showing.store(true, Ordering::Release);
        self.shown.fetch_add(1, Ordering::AcqRel);
    }

    pub fn mode(&self) -> Mode {
        if self.mode.load(Ordering::Acquire) == Mode::Run as u8 {
            Mode::Run
        } else {
            Mode::Apps
        }
    }

    /// Ask the window for a mode (it was summoned in one, or the window changes it itself).
    pub fn set_mode(&self, mode: Mode) {
        self.mode.store(mode as u8, Ordering::Release);
        self.mode_set.fetch_add(1, Ordering::AcqRel);
    }

    pub fn mode_set_count(&self) -> u32 {
        self.mode_set.load(Ordering::Acquire)
    }
}

/// A kernel object's name. `SHELLMAN_INSTANCE` is added to it, so a test build can run next to the
/// real launcher without the two finding each other.
fn name(what: &str) -> HSTRING {
    let instance = std::env::var("SHELLMAN_INSTANCE").unwrap_or_default();
    HSTRING::from(format!("Local\\shellman-launcher-{what}{instance}"))
}

/// Become the resident launcher, or signal the one that is (for `ask`). Both sides create the
/// events before the mutex, so whichever order two starts interleave in, the one that loses the
/// mutex finds them.
pub fn claim(background: bool, ask: Ask) -> Claim {
    unsafe {
        let Ok(event) = CreateEventW(None, false, false, &name("summon")) else {
            // Cannot coordinate; run on our own rather than not at all.
            return Claim::Resident(Instance::detached());
        };
        let modes = ["run", "search"].map(|m| CreateEventW(None, false, false, &name(m)).unwrap_or_default());
        let mutex = CreateMutexW(None, false, &name("resident"));
        let taken = mutex.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS;
        if taken {
            // The resident process may take the foreground for the window it is about to show.
            // A `--background` start only asks for a resident to exist: it is there, so no
            // signal (which would pop the panel open).
            if !background {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = SetEvent(match ask {
                    Ask::Toggle => event,
                    Ask::Run => modes[0],
                    Ask::Search => modes[1],
                });
            }
            return Claim::Signalled;
        }
        Claim::Resident(Instance {
            event,
            modes,
            _mutex: mutex.unwrap_or_default(),
        })
    }
}

impl Instance {
    /// Show the window now, as if the launcher had been run again (with `--run` or `--search`
    /// for those).
    pub fn summon(&self, ask: Ask) {
        let event = match ask {
            Ask::Toggle => self.event,
            Ask::Run => self.modes[0],
            Ask::Search => self.modes[1],
        };
        if !event.is_invalid() {
            unsafe {
                let _ = SetEvent(event);
            }
        }
    }

    /// Serve summons for the window `hwnd` from a thread of its own, until the process ends.
    /// `wake` has the window look at `shared` again.
    pub fn serve(&self, hwnd: isize, wake: Waker, shared: Arc<Shared>) {
        if self.event.is_invalid() {
            return;
        }
        // Raw handles are not `Send`: carried across as numbers.
        let events: Vec<isize> =
            std::iter::once(self.event).chain(self.modes).filter(|e| !e.is_invalid()).map(|e| e.0 as isize).collect();
        let asks: Vec<Ask> = [(self.event, Ask::Toggle), (self.modes[0], Ask::Run), (self.modes[1], Ask::Search)]
            .into_iter()
            .filter(|(e, _)| !e.is_invalid())
            .map(|(_, a)| a)
            .collect();
        std::thread::spawn(move || {
            let events: Vec<HANDLE> = events.into_iter().map(|e| HANDLE(e as *mut _)).collect();
            let hwnd = HWND(hwnd as *mut _);
            // The events wake this thread, so nothing polls while the launcher is hidden.
            loop {
                let which = unsafe { WaitForMultipleObjects(&events, false, INFINITE) }.0 as usize;
                let Some(&ask) = asks.get(which) else { return };
                shellman_core::timing::mark_mem("summon received");
                // Decided on what this launcher last did, not on `IsWindowVisible`: out of
                // sight, the window is cloaked, which `IsWindowVisible` does not see.
                match decide(ask, shared.showing.load(Ordering::Acquire), shared.mode()) {
                    Action::Hide => shared.hide_requested.store(true, Ordering::Release),
                    Action::Switch(mode) => shared.set_mode(mode),
                    Action::Show(mode) => {
                        shared.set_mode(mode);
                        // Count the showing first: a frame run by the show itself must already know.
                        shared.showing.store(true, Ordering::Release);
                        shared.shown.fetch_add(1, Ordering::AcqRel);
                        show(hwnd);
                        shellman_core::timing::mark("window shown");
                    }
                }
                wake.wake();
            }
        });
    }

    /// No instance at all: for the preview, which must not claim the single instance or answer
    /// summons meant for the real launcher.
    pub fn detached() -> Self {
        Self { event: HANDLE::default(), modes: [HANDLE::default(); 2], _mutex: HANDLE::default() }
    }
}

/// Whether the window is on screen right now (shown and not cloaked).
pub fn is_visible(hwnd: isize) -> bool {
    unsafe { IsWindowVisible(HWND(hwnd as *mut _)) }.as_bool() && !glass::is_cloaked(hwnd)
}

/// Set the window up as resident and out of sight: cloaked, and a tool window, so it is never
/// listed as a running app. Called once, before the window library first shows it.
pub fn prepare(hwnd: isize) {
    glass::cloak(hwnd, true);
    tool_window(HWND(hwnd as *mut _));
    shellman_ui::park::shrink(hwnd);
}

/// Put the window out of sight: it fades away (`motion`), then is cloaked, still at its size, so
/// the window can draw its emptied content there before [`park`]. Called by the window itself.
///
/// Out of sight means cloaked, not hidden: a hidden window gets no paint messages, so a frame
/// already asked for would only come at the next showing, and the window would show a stale
/// frame first. Like every call that sizes or shows the window, it must run outside a GPUI update
/// (`shellman_gpui::surface::later`).
pub fn hide(hwnd: isize) {
    motion::conceal(hwnd, motion::PANEL, move || glass::cloak(hwnd, true));
}

/// Out of sight for good, once the window has drawn what it shows when it is next summoned:
/// cloaked, its buffers gone (`park`; `show` sets the size again). Hiding and showing again
/// without activation hands the keyboard back to the window behind. Parked with a frame still to
/// draw, the window would draw it during the next showing's resize, and show later. Outside a
/// GPUI update, like [`hide`].
pub fn park(hwnd: isize) {
    glass::cloak(hwnd, true);
    shellman_ui::park::shrink(hwnd);
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

/// The preview: placed and shown like a summoned launcher, but it leaves the keyboard where it is.
pub fn show_preview(hwnd: isize) {
    place_and_show(HWND(hwnd as *mut _), false);
}

/// Place the panel on the monitor of the window in front (else the one with the cursor), and
/// show it with the keyboard focus.
fn show(hwnd: HWND) {
    place_and_show(hwnd, test_point().is_none());
}

fn place_and_show(hwnd: HWND, take_keyboard: bool) {
    unsafe {
        let monitor = front_monitor();
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return;
        }
        let (mut dpi_x, mut dpi_y) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
        let scale = dpi_x as f32 / 96.0;
        let (x, y, w, h) = panel_rect(info.rcWork, scale);
        // Placed while still cloaked, so it is never seen where it was or at a passing size.
        glass::cloak(hwnd.0 as isize, true);
        strip_frame(hwnd);
        tool_window(hwnd);
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            w,
            h,
            // The preview leaves the window in front active.
            SWP_SHOWWINDOW | SWP_FRAMECHANGED | if take_keyboard { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOACTIVATE },
        );
        // Moving onto a monitor of another scale makes the window library resize the window to
        // keep its old size in logical pixels (and move it to match), so the place is set once
        // more.
        let mut now = RECT::default();
        let wanted = RECT { left: x, top: y, right: x + w, bottom: y + h };
        if GetWindowRect(hwnd, &mut now).is_ok() && now != wanted {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        }
        // Out from behind the cloak, rising into place.
        motion::reveal(hwnd.0 as isize, motion::PANEL);
        if take_keyboard {
            take_foreground(hwnd);
        }
    }
}

/// A tool window, never an app window: the dock and the window list leave it out. (The window
/// library's "no taskbar button" only removes the button.)
fn tool_window(hwnd: HWND) {
    unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let tool = (ex & !WS_EX_APPWINDOW.0) | WS_EX_TOOLWINDOW.0;
        if tool != ex {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, tool as isize);
        }
    }
}

/// Ask for the keyboard again (it did not arrive, or flickered away while the window settled).
pub fn focus(hwnd: isize) {
    if hwnd != 0 && test_point().is_none() {
        take_foreground(HWND(hwnd as *mut _));
    }
}

/// Give `hwnd` the foreground and the keyboard. Windows refuses that to a process that did not
/// get the last input, and the summoner here is a click on a bar that never activates. So when
/// the first request is refused, send one press of a key no keyboard has (which makes this
/// process the last input's sender; the switcher does the same) and ask again.
fn take_foreground(hwnd: HWND) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY,
    };
    // Taking the foreground can raise the window over its glass.
    let _glass = GlassUnder(hwnd.0 as isize);
    unsafe {
        let _ = SetForegroundWindow(hwnd);
        if GetForegroundWindow() == hwnd {
            return;
        }
        let key = |flags| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0xE8), dwFlags: flags, ..Default::default() },
            },
        };
        SendInput(&[key(Default::default()), key(KEYEVENTF_KEYUP)], size_of::<INPUT>() as i32);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// No caption, system menu or sizing frame: over glass, Windows would otherwise draw its
/// minimize, maximize and close buttons into the panel. Done on every showing, since the window
/// library re-applies its own styles now and then.
fn strip_frame(hwnd: HWND) {
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        let bare = style
            & !(WS_CAPTION.0 | WS_SYSMENU.0 | WS_THICKFRAME.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0);
        SetWindowLongPtrW(hwnd, GWL_STYLE, bare as isize);
    }
}

/// The panel's rectangle in pixels within a monitor's work area: centred across, centred down with
/// a slight upward bias, always inside the work area with a margin; on a short screen the panel
/// gets shorter rather than reach the top bar or the dock.
fn panel_rect(work: RECT, scale: f32) -> (i32, i32, i32, i32) {
    let (work_w, work_h) = (work.right - work.left, work.bottom - work.top);
    let margin = (MARGIN * scale) as i32;
    let w = ((WIDTH * scale) as i32).min((work_w - 2 * margin).max(1));
    let h = ((HEIGHT * scale) as i32).min((work_h - 2 * margin).max(1));
    let x = work.left + (work_w - w) / 2;
    let centre = work.top + (work_h as f64 * CENTRE_FRACTION) as i32;
    let y = (centre - h / 2).clamp(work.top + margin.min(work_h - h), work.bottom - h - margin.min(work_h - h));
    (x, y, w, h)
}

/// The monitor under the mouse pointer: where the click that summoned the launcher happened. Only
/// when the pointer can't be read, the monitor of the window in front.
unsafe fn front_monitor() -> HMONITOR {
    if let Some(at) = test_point() {
        return MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
    }
    let mut at = POINT::default();
    if GetCursorPos(&mut at).is_ok() {
        return MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
    }
    let front = GetForegroundWindow();
    if !front.is_invalid() && !IsIconic(front).as_bool() {
        return MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST);
    }
    MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST)
}

/// A test copy (`SHELLMAN_INSTANCE` set) can be shown on a chosen monitor with
/// `SHELLMAN_TEST_AT=x,y` (a point in screen pixels), and then never takes the keyboard from the
/// window in front, so it can be measured and looked at beside someone's work.
fn test_point() -> Option<POINT> {
    std::env::var("SHELLMAN_INSTANCE").ok().filter(|i| !i.is_empty())?;
    let at = std::env::var("SHELLMAN_TEST_AT").ok()?;
    let (x, y) = at.split_once(',')?;
    Some(POINT { x: x.trim().parse().ok()?, y: y.trim().parse().ok()? })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside(work: RECT, r: (i32, i32, i32, i32)) -> bool {
        r.0 >= work.left && r.1 >= work.top && r.0 + r.2 <= work.right && r.1 + r.3 <= work.bottom
    }

    #[test]
    fn summons_show_hide_or_change_the_mode() {
        use Action::*;
        // Hidden: anything shows it, in its mode.
        assert_eq!(decide(Ask::Toggle, false, Mode::Run), Show(Mode::Apps));
        assert_eq!(decide(Ask::Run, false, Mode::Apps), Show(Mode::Run));
        assert_eq!(decide(Ask::Search, false, Mode::Run), Show(Mode::Apps));
        // Showing: the Win key hides it whatever it shows.
        assert_eq!(decide(Ask::Toggle, true, Mode::Run), Hide);
        assert_eq!(decide(Ask::Toggle, true, Mode::Apps), Hide);
        // Win+R and Win+S hide their own mode and change from the other.
        assert_eq!(decide(Ask::Run, true, Mode::Run), Hide);
        assert_eq!(decide(Ask::Run, true, Mode::Apps), Switch(Mode::Run));
        assert_eq!(decide(Ask::Search, true, Mode::Apps), Hide);
        assert_eq!(decide(Ask::Search, true, Mode::Run), Switch(Mode::Apps));
    }

    #[test]
    fn primary_150_percent() {
        let work = RECT { left: 0, top: 48, right: 3840, bottom: 2043 };
        let r = panel_rect(work, 1.5);
        assert_eq!((r.2, r.3), (840, 840));
        assert_eq!(r.0, (3840 - 840) / 2);
        assert_eq!(r.1 + r.3 / 2, 48 + (1995.0 * 0.46) as i32);
        assert!(inside(work, r));
    }

    #[test]
    fn left_monitor_is_centred_in_its_own_work_area() {
        let work = RECT { left: -3840, top: 48, right: 0, bottom: 2043 };
        let r = panel_rect(work, 1.5);
        assert_eq!(r.0, -3840 + (3840 - 840) / 2);
        assert!(inside(work, r));
    }

    #[test]
    fn monitor_300_percent_keeps_full_height_inside() {
        let work = RECT { left: 3746, top: 2256, right: 7586, bottom: 4086 };
        let r = panel_rect(work, 3.0);
        assert_eq!((r.2, r.3), (1680, 1680));
        assert_eq!(r.0, 3746 + (3840 - 1680) / 2);
        assert!(inside(work, r));
        assert!(r.1 - work.top >= 72 && work.bottom - (r.1 + r.3) >= 72);
    }

    #[test]
    fn short_screen_shrinks_the_panel_to_fit() {
        let work = RECT { left: 0, top: 0, right: 700, bottom: 500 };
        let r = panel_rect(work, 1.5);
        assert_eq!(r.2, 700 - 72);
        assert_eq!(r.3, 500 - 72);
        assert!(inside(work, r));
    }
}

/// Puts the window's glass back under it when dropped.
struct GlassUnder(isize);

impl Drop for GlassUnder {
    fn drop(&mut self) {
        shellman_gpui::surface::keep_glass_under(self.0);
    }
}
