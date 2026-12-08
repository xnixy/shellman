//! The bar process's host window: an invisible top-level window that hears what Windows tells
//! every window, so the bars follow without polling: monitors added, removed or
//! re-arranged and resolution changes (`WM_DISPLAYCHANGE`), work-area changes
//! (`WM_SETTINGCHANGE`), scale changes (`WM_DPICHANGED`, which bar windows forward here), the
//! power status, the clock, and Windows' light or dark mode and colours. It is never shown (a
//! bar is hidden while a fullscreen app covers its monitor, so no bar could do this).
//!
//! Work-area changes and Explorer's `TaskbarCreated` also start a timer: once things are quiet
//! and no Explorer taskbar runs, shellman's work areas are put back (`workarea::Keeper`).

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, KillTimer, RegisterClassW, RegisterWindowMessageW, SetTimer, SPI_SETHIGHCONTRAST,
    SPI_SETWORKAREA, WINDOW_EX_STYLE, WM_DISPLAYCHANGE, WM_DPICHANGED, WM_SETTINGCHANGE, WM_SYSCOLORCHANGE, WM_THEMECHANGED,
    WM_TIMER, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

/// The monitors (or something about them) changed since the last layout.
static LAYOUT: AtomicBool = AtomicBool::new(true);
/// Explorer said app bar positions changed: ask it again where the bars may go.
static REQUERY: AtomicBool = AtomicBool::new(false);
/// The work areas are to be put back (if someone else changed them) on the next layout.
static REASSERT: AtomicBool = AtomicBool::new(false);
/// The registered "TaskbarCreated" message: an Explorer taskbar just started (or a shell host
/// was replaced and the tray re-announced).
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
/// The work-area timer's id on the host window.
const WORK_AREA_TIMER: usize = 0x5741;
/// Windows said the power status changed (on battery, charging, the level): the top bars read
/// the battery again.
static POWER: AtomicBool = AtomicBool::new(false);
/// The clock jumped (set by hand, a new time zone, daylight saving) or the machine woke: what
/// shows the time or counts from it is drawn again, and the calendar read again.
static CLOCK: AtomicBool = AtomicBool::new(false);
/// Windows' light or dark mode, its colours or high contrast changed: the look is read again.
static LOOK: AtomicBool = AtomicBool::new(false);
const WM_POWERBROADCAST: u32 = 0x0218;
const WM_TIMECHANGE: u32 = 0x001E;
const PBT_APMRESUMESUSPEND: usize = 0x0007;
const PBT_APMPOWERSTATUSCHANGE: usize = 0x000A;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;

/// What a message to the host says changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// On battery or not, the level.
    Power,
    /// The time, or the machine woke (wait timeouts do not count sleep, so the minute timer is
    /// late after it).
    Clock,
}

/// Which change a message is, if any.
pub fn change_of(msg: u32, wparam: usize) -> Option<Change> {
    match (msg, wparam) {
        (WM_TIMECHANGE, _) => Some(Change::Clock),
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND) => Some(Change::Clock),
        (WM_POWERBROADCAST, PBT_APMPOWERSTATUSCHANGE) => Some(Change::Power),
        _ => None,
    }
}

/// True once after the clock jumped or the machine woke.
pub fn take_clock() -> bool {
    CLOCK.swap(false, Ordering::AcqRel)
}

/// True once after the power status changed.
pub fn take_power() -> bool {
    POWER.swap(false, Ordering::AcqRel)
}

/// True once after Windows' theme, colours or high contrast changed.
pub fn take_look() -> bool {
    LOOK.swap(false, Ordering::AcqRel)
}

/// Make the host window: never shown, never focused, and listening. Returns its handle.
pub fn start() -> isize {
    let hwnd = unsafe {
        let instance = GetModuleHandleW(None).unwrap_or_default();
        let class = WNDCLASSW {
            lpfnWndProc: Some(host_proc),
            hInstance: instance.into(),
            lpszClassName: w!("shellman bar host"),
            ..Default::default()
        };
        RegisterClassW(&class);
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Release);
        // A top-level window (a message-only one hears no broadcasts), never shown.
        CreateWindowExW(
            WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0),
            w!("shellman bar host"),
            w!("shellman bar"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance.into()),
            None,
        )
    };
    let hwnd = hwnd.map_or(0, |h| h.0 as isize);
    if hwnd != 0 {
        crate::fullscreen::start(hwnd);
    }
    hwnd
}

/// Lay the bars out again on the next host frame. Safe from any thread.
pub fn request_layout() {
    LAYOUT.store(true, Ordering::Release);
    request_frame();
}

/// Run the host's next frame without laying anything out (it opens or closes the preview panel).
/// Safe from any thread.
pub fn request_frame() {
    crate::wake::wake(crate::wake::HOST);
}

/// Ask Explorer again where the app bars may go, on the next host frame.
pub fn request_requery() {
    REQUERY.store(true, Ordering::Release);
    request_layout();
}

/// True once after a layout was asked for (and on the first call).
pub fn take_layout() -> bool {
    LAYOUT.swap(false, Ordering::AcqRel)
}

pub fn take_requery() -> bool {
    REQUERY.swap(false, Ordering::AcqRel)
}

/// True once after the work-area timer decided the work areas are to be put back.
pub fn take_reassert() -> bool {
    REASSERT.swap(false, Ordering::AcqRel)
}

/// (Re)start the work-area timer: it fires `after` the last call.
fn watch_work_area(hwnd: HWND, after: std::time::Duration) {
    unsafe { SetTimer(Some(hwnd), WORK_AREA_TIMER, after.as_millis() as u32, None) };
}

/// The work-area timer fired: decide, and either ask for a layout that puts the work areas back,
/// or look again while an Explorer taskbar runs.
fn work_area_timer(hwnd: HWND) {
    use crate::workarea::{self, Verdict};
    unsafe {
        let _ = KillTimer(Some(hwnd), WORK_AREA_TIMER);
    }
    let explorer = workarea::explorer_taskbar();
    let verdict = workarea::KEEPER.lock().map(|mut k| k.decide(explorer, std::time::Instant::now()));
    workarea::trace(&format!("quiet; Explorer taskbar: {explorer}; {verdict:?}"));
    match verdict {
        Ok(Verdict::Reassert) => {
            REASSERT.store(true, Ordering::Release);
            request_layout();
        }
        Ok(Verdict::Wait) => watch_work_area(hwnd, workarea::WHILE_EXPLORER),
        _ => {}
    }
}

unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        crate::fullscreen::WM_CHECK => {
            crate::fullscreen::check();
            return LRESULT(0);
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => request_layout(),
        WM_SETTINGCHANGE if is_look_change(wparam, lparam) => {
            LOOK.store(true, Ordering::Release);
            request_frame();
        }
        WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            LOOK.store(true, Ordering::Release);
            request_frame();
        }
        WM_SETTINGCHANGE if wparam.0 == SPI_SETWORKAREA.0 as usize => {
            crate::workarea::trace("work area changed");
            watch_work_area(hwnd, crate::workarea::QUIET);
            request_layout();
        }
        m if change_of(m, wparam.0).is_some() => {
            match change_of(m, wparam.0) {
                Some(Change::Power) => POWER.store(true, Ordering::Release),
                _ => {
                    // The battery may have changed while asleep, too.
                    POWER.store(true, Ordering::Release);
                    CLOCK.store(true, Ordering::Release);
                    request_frame();
                }
            }
            crate::wake::wake(crate::wake::TOPS);
        }
        WM_TIMER if wparam.0 == crate::fullscreen::FOLLOW_UP_TIMER => {
            crate::fullscreen::on_timer();
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == WORK_AREA_TIMER => {
            work_area_timer(hwnd);
            return LRESULT(0);
        }
        m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Acquire) => {
            crate::workarea::trace("TaskbarCreated");
            watch_work_area(hwnd, crate::workarea::QUIET);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Whether a `WM_SETTINGCHANGE` is about the look: Windows' light or dark mode and accent
/// ("ImmersiveColorSet"), or high contrast.
fn is_look_change(wparam: WPARAM, lparam: LPARAM) -> bool {
    if wparam.0 == SPI_SETHIGHCONTRAST.0 as usize {
        return true;
    }
    if lparam.0 == 0 {
        return false;
    }
    let text = unsafe { windows::core::PCWSTR(lparam.0 as *const u16).to_string() };
    text.is_ok_and(|t| t == "ImmersiveColorSet")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_changes_and_wakes_are_told_apart_from_power() {
        assert_eq!(change_of(WM_TIMECHANGE, 0), Some(Change::Clock));
        assert_eq!(change_of(WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC), Some(Change::Clock));
        assert_eq!(change_of(WM_POWERBROADCAST, PBT_APMRESUMESUSPEND), Some(Change::Clock));
        assert_eq!(change_of(WM_POWERBROADCAST, PBT_APMPOWERSTATUSCHANGE), Some(Change::Power));
        // Going to sleep (PBT_APMSUSPEND) and other messages change nothing shown.
        assert_eq!(change_of(WM_POWERBROADCAST, 0x0004), None);
        assert_eq!(change_of(WM_DISPLAYCHANGE, 0), None);
    }
}