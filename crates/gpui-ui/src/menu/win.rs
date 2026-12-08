//! The Win32 side of the menu window: the monitor under a point, putting the window on a
//! rectangle of physical pixels, showing it with the keyboard focus, hiding it, and handing the
//! focus back.
//!
//! Each of these makes Windows send the window messages (a move, a size, an activation) that
//! GPUI answers by updating the window. So they are never called while the app is being updated
//! (GPUI would find it busy and skip the update, leaving the window's size stale), only from a
//! task of their own (see `view::apply`).

use super::place::Px;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, RedrawWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST, RDW_INTERNALPAINT,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowRect, IsWindow, SetForegroundWindow, SetWindowPos, ShowWindow, HWND_TOPMOST,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
};

fn h(hwnd: isize) -> HWND {
    HWND(hwnd as *mut _)
}

/// The work area and scale (physical px per logical px) of the monitor at a point.
pub fn monitor_at(x: i32, y: i32) -> Option<(Px, f32)> {
    unsafe {
        let m = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(m, &mut info).as_bool() {
            return None;
        }
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let w = info.rcWork;
        Some((Px { left: w.left, top: w.top, right: w.right, bottom: w.bottom }, dx.max(96) as f32 / 96.0))
    }
}

pub fn rect_of(hwnd: isize) -> Option<Px> {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h(hwnd), &mut r) }.ok()?;
    Some(Px { left: r.left, top: r.top, right: r.right, bottom: r.bottom })
}

/// Move and size the window to `r`, topmost, without activating it. Landing on a monitor with
/// another scale makes GPUI resize it by the ratio of the scales (`WM_DPICHANGED`), so the
/// rectangle is checked and set once more. Never changes whether it is shown.
pub fn put(hwnd: isize, r: Px) {
    for _ in 0..2 {
        if rect_of(hwnd) == Some(r) {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                h(hwnd),
                Some(HWND_TOPMOST),
                r.left,
                r.top,
                r.width(),
                r.height(),
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}

/// Show the (already placed and sized) window on top and give it the keyboard focus, for Esc
/// and the arrows. Windows lets the process that got the click do so; if it refuses, one press
/// of an unused key makes this process the last input's sender and it is asked again.
pub fn show_focused(hwnd: isize) {
    let hwnd = h(hwnd);
    unsafe {
        let flags = SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER;
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        let _ = SetForegroundWindow(hwnd);
        if GetForegroundWindow() != hwnd {
            shellman_core::foreground::send_mask();
            let _ = SetForegroundWindow(hwnd);
        }
        // A frame asked for while it was hidden was dropped; ask again.
        let _ = RedrawWindow(Some(hwnd), None, None, RDW_INTERNALPAINT);
    }
}

pub fn hide(hwnd: isize) {
    unsafe {
        let _ = ShowWindow(h(hwnd), SW_HIDE);
    }
}

pub fn foreground() -> isize {
    unsafe { GetForegroundWindow().0 as isize }
}

/// Hand the foreground to `hwnd`, if it is still a window.
pub fn set_foreground(hwnd: isize) {
    unsafe {
        if IsWindow(Some(h(hwnd))).as_bool() {
            let _ = SetForegroundWindow(h(hwnd));
        }
    }
}

/// Put the window's glass (the backdrop window `shellman_ui::glass` keeps in a property of the
/// window it serves) right under it again. The glass follows the window as it moves, but after
/// the window is raised to the top and activated its backdrop was seen above it, hiding the
/// rows (GPUI draws through DirectComposition, so its content is not in the window's own
/// surface); so the order is set once more after each move and show.
pub fn glass_under(hwnd: isize) {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::GetPropW;
    unsafe {
        let backdrop = GetPropW(h(hwnd), w!("ShellmanGlassBackdrop"));
        if !backdrop.is_invalid() {
            let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER;
            let _ = SetWindowPos(HWND(backdrop.0), Some(h(hwnd)), 0, 0, 0, 0, flags);
        }
    }
}
