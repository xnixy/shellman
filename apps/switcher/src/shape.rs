//! The switcher window's behaviour: a glass panel that never takes focus (the app in front keeps
//! it, and its keys come from the hook), has no taskbar button or caption, stays above other
//! windows, and is put on screen and taken off directly.
//!
//! `shellman_gpui::surface` gives it the popup frame, the top layer and no activation; this adds
//! three states:
//! - between uses: hidden, cloaked and one pixel in size (`shellman_ui::park`), so its buffers
//!   go. A hidden window gets no paint messages, and the window library draws nothing for it:
//!   the resident process costs nothing while idle.
//! - out of sight: on and at full size, but cloaked (the compositor leaves it out, and clicks
//!   pass it by). It gets paint messages again, so the frames drawn before it shows are complete.
//!   This is the state while Alt+Tab is held but before the panel should be seen.
//! - shown: uncloaked.
//!
//! Moving and sizing the window send it messages at once, which the window library only handles
//! while it is not in the middle of an update (otherwise it misses the new size). So the
//! switcher calls `presize`, `place` and `hide` through `shellman_gpui::surface::later`, never
//! from inside an update or a render; `conceal` and `reveal` send no message and are called
//! anywhere.

use shellman_ui::glass;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, IsWindowVisible, SetWindowPos, ShowWindow, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST,
    STYLESTRUCT, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, WM_STYLECHANGING,
    WS_CAPTION, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_MAXIMIZEBOX,
    WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
};

/// Keep the window from ever being activated by a click, and its frame from coming back.
/// `shellman_gpui::surface` already set the styles; this keeps them set.
pub fn never_activate(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let _ = SetWindowSubclass(HWND(hwnd as *mut _), Some(panel_proc), 1, 0);
    }
}

fn fix_ex_style(ex: u32) -> u32 {
    (ex & !WS_EX_APPWINDOW.0) | WS_EX_NOACTIVATE.0 | WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0
}

fn fix_style(style: u32) -> u32 {
    style & !(WS_CAPTION.0 | WS_SYSMENU.0 | WS_THICKFRAME.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0)
}

unsafe extern "system" fn panel_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    const WM_MOUSEACTIVATE: u32 = 0x0021;
    const MA_NOACTIVATE: isize = 3;
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE),
        WM_STYLECHANGING if wparam.0 as i32 == GWL_EXSTYLE.0 => {
            let change = &mut *(lparam.0 as *mut STYLESTRUCT);
            change.styleNew = fix_ex_style(change.styleNew);
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_STYLECHANGING if wparam.0 as i32 == GWL_STYLE.0 => {
            let change = &mut *(lparam.0 as *mut STYLESTRUCT);
            change.styleNew = fix_style(change.styleNew);
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        _ => DefSubclassProc(hwnd, msg, wparam, lparam),
    }
}

/// A monitor's work area in physical pixels, and its pixels per point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Screen {
    pub work: RECT,
    pub scale: f32,
}

impl Screen {
    /// The monitor most of `hwnd` is on; the primary one for no window.
    pub fn of(hwnd: isize) -> Self {
        unsafe {
            let monitor = match test_point() {
                Some(at) => windows::Win32::Graphics::Gdi::MonitorFromPoint(at, MONITOR_DEFAULTTOPRIMARY),
                None => MonitorFromWindow(HWND(hwnd as *mut _), MONITOR_DEFAULTTOPRIMARY),
            };
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(monitor, &mut info);
            let (mut dpi_x, mut dpi_y) = (96u32, 96u32);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y);
            Self { work: info.rcWork, scale: dpi_x.max(96) as f32 / 96.0 }
        }
    }

    /// The work area's size in points.
    pub fn size_points(&self) -> (f32, f32) {
        (
            (self.work.right - self.work.left) as f32 / self.scale,
            (self.work.bottom - self.work.top) as f32 / self.scale,
        )
    }

    /// A rectangle of `size` pixels, centred in the work area.
    pub fn centred(&self, size: (i32, i32)) -> RECT {
        let left = (self.work.left + self.work.right - size.0) / 2;
        let top = (self.work.top + self.work.bottom - size.1) / 2;
        RECT { left, top, right: left + size.0, bottom: top + size.1 }
    }
}

/// Give the panel its place and size and turn it on, still cloaked, so the frames drawn before
/// it shows are drawn at full size and the first frame on screen is complete.
pub fn presize(hwnd: isize, r: RECT) {
    if !is_on(hwnd) {
        conceal(hwnd);
    }
    let hwnd = HWND(hwnd as *mut _);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    unsafe {
        let _ = SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW);
        let mut now = RECT::default();
        if GetWindowRect(hwnd, &mut now).is_ok() && now != r {
            let _ = SetWindowPos(hwnd, None, r.left, r.top, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }
}

/// Place the panel above every window, without activating it, still cloaked: [`reveal`] shows
/// it once a frame at this size is drawn. Moving onto a monitor of another scale makes the
/// window library resize the window to keep its size in points, so the size is set again once
/// the move is done.
pub fn place(hwnd: isize, r: RECT) {
    let hwnd = HWND(hwnd as *mut _);
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    unsafe {
        if !is_on(hwnd.0 as isize) {
            glass::cloak(hwnd.0 as isize, true);
        }
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), r.left, r.top, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        let mut now = RECT::default();
        if GetWindowRect(hwnd, &mut now).is_ok() && now != r {
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), r.left, r.top, w, h, SWP_NOACTIVATE);
        }
    }
    // Raising the window can leave its glass above it, blurring the panel's content.
    shellman_gpui::surface::keep_glass_under(hwnd.0 as isize);
}

/// Show the placed panel: uncloak it and its glass, rising into place (`motion`). Sends the
/// window no message.
pub fn reveal(hwnd: isize) {
    shellman_gpui::motion::reveal(hwnd, shellman_gpui::motion::SWITCHER);
}

/// Take the panel out of sight at once (sends the window no message). [`hide`] then frees its
/// buffers.
pub fn conceal(hwnd: isize) {
    glass::cloak(hwnd, true);
}

/// Between uses: cloaked, one pixel in size so its buffers go (`shellman_ui::park`), and hidden
/// so it is never painted; `presize` sets the size again and turns it on. The window never takes
/// focus, so there is none to hand back.
pub fn hide(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    conceal(hwnd);
    shellman_ui::park::shrink(hwnd);
    unsafe {
        let _ = ShowWindow(HWND(hwnd as *mut _), SW_HIDE);
    }
}

/// Whether the panel is on screen: shown and not cloaked.
pub fn is_on(hwnd: isize) -> bool {
    unsafe { IsWindowVisible(HWND(hwnd as *mut _)) }.as_bool() && !glass::is_cloaked(hwnd)
}

/// A test copy (`SHELLMAN_INSTANCE` set) shows on the monitor holding `SHELLMAN_TEST_AT=x,y`
/// (screen pixels) instead of the one in front, as the launcher's does.
fn test_point() -> Option<windows::Win32::Foundation::POINT> {
    std::env::var("SHELLMAN_INSTANCE").ok().filter(|i| !i.is_empty())?;
    let at = std::env::var("SHELLMAN_TEST_AT").ok()?;
    let (x, y) = at.split_once(',')?;
    Some(windows::Win32::Foundation::POINT { x: x.trim().parse().ok()?, y: y.trim().parse().ok()? })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn styles_stay_a_frameless_never_active_tool_window() {
        let ex = fix_ex_style(WS_EX_APPWINDOW.0);
        assert_eq!(ex & WS_EX_APPWINDOW.0, 0, "no taskbar button");
        assert_ne!(ex & WS_EX_NOACTIVATE.0, 0);
        assert_ne!(ex & WS_EX_TOOLWINDOW.0, 0);
        assert_ne!(ex & WS_EX_TOPMOST.0, 0);
        assert_eq!(fix_style(WS_CAPTION.0 | WS_THICKFRAME.0), 0);
    }

    #[test]
    fn a_panel_is_centred_in_the_work_area() {
        let s = Screen { work: RECT { left: 0, top: 0, right: 1920, bottom: 1040 }, scale: 1.5 };
        assert_eq!(s.centred((200, 100)), RECT { left: 860, top: 470, right: 1060, bottom: 570 });
        assert_eq!(s.size_points(), (1280.0, 1040.0 / 1.5));
    }
}
