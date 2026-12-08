//! Win32 and DWM window frame: frosted glass, no caption, resize edges, and caption buttons.

use crate::theme;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmDefWindowProc, DwmExtendFrameIntoClientArea, DwmGetWindowAttribute, DwmSetWindowAttribute,
    DWMSBT_TRANSIENTWINDOW, DWMWA_BORDER_COLOR, DWMWA_CAPTION_BUTTON_BOUNDS, DWMWA_CAPTION_COLOR,
    DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DWMWINDOWATTRIBUTE,
};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumThreadWindows, GetWindowLongPtrW, GetWindowRect, IsZoomed, PostMessageW, SetWindowLongPtrW,
    SetWindowPos, GWL_STYLE, NCCALCSIZE_PARAMS, SC_MAXIMIZE, SC_RESTORE, SM_CXPADDEDBORDER,
    SM_CYFRAME, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WM_NCACTIVATE,
    WM_NCCALCSIZE, WM_NCHITTEST, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_SYSCOMMAND, WS_CAPTION,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_SYSMENU, WS_THICKFRAME,
};

fn max_rects() -> &'static Mutex<HashMap<isize, RECT>> {
    static MAP: OnceLock<Mutex<HashMap<isize, RECT>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Register the Maximize/Restore button's rectangle in client physical pixels so `WM_NCHITTEST`
/// returns `HTMAXBUTTON` (enabling Windows 11 Snap Layouts on hover).
pub fn set_max_button_rect(hwnd: isize, rect: Option<RECT>) {
    if let Ok(mut map) = max_rects().lock() {
        match rect {
            Some(r) => { map.insert(hwnd, r); }
            None => { map.remove(&hwnd); }
        }
    }
}

/// Bind an `egui::Context` to its `HWND` so shared caption buttons can report `HTMAXBUTTON`.
pub fn bind_ctx(ctx: &egui::Context, hwnd: isize) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("shellman-hwnd"), hwnd));
}

pub(crate) fn set_max_button_rect_for_ctx(ctx: &egui::Context, rect: egui::Rect) {
    let bound = ctx.data(|d| d.get_temp::<isize>(egui::Id::new("shellman-hwnd")));
    let hwnd = bound.or_else(current_thread_frameless_hwnd);
    let Some(hwnd) = hwnd else { return };
    let ppp = ctx.pixels_per_point();
    let r = RECT {
        left: (rect.left() * ppp).round() as i32,
        top: (rect.top() * ppp).round() as i32,
        right: (rect.right() * ppp).round() as i32,
        bottom: (rect.bottom() * ppp).round() as i32,
    };
    set_max_button_rect(hwnd, Some(r));
}

fn current_thread_frameless_hwnd() -> Option<isize> {
    let tid = unsafe { windows::Win32::System::Threading::GetCurrentThreadId() };
    let mut found: isize = 0;
    let map = max_rects().lock().ok()?;
    if map.is_empty() {
        return None;
    }
    drop(map);
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> windows::core::BOOL {
        let out = &mut *(lparam.0 as *mut isize);
        let h = hwnd.0 as isize;
        if max_rects().lock().is_ok_and(|m| m.contains_key(&h)) {
            *out = h;
            return windows::core::BOOL(0);
        }
        windows::core::BOOL(1)
    }
    unsafe {
        let _ = EnumThreadWindows(tid, Some(visit), LPARAM((&raw mut found) as isize));
    }
    (found != 0).then_some(found)
}

fn set_dwm_u32(hwnd: HWND, attribute: DWMWINDOWATTRIBUTE, value: u32) {
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            attribute,
            (&raw const value).cast(),
            size_of::<u32>() as u32,
        );
    }
}

fn colorref(c: egui::Color32) -> u32 {
    (c.b() as u32) << 16 | (c.g() as u32) << 8 | c.r() as u32
}

/// Border in the palette's mode and accent tint, and no caption fill.
pub fn paint_frame(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let hwnd = HWND(hwnd as *mut _);
    let c = theme::colors();
    set_dwm_u32(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, u32::from(!c.light));
    set_dwm_u32(
        hwnd,
        DWMWA_BORDER_COLOR,
        colorref(theme::mix(c.sidebar_solid, c.accent, 0.35)),
    );
    // DWMWA_COLOR_NONE: no caption fill, so the top of the window is the same glass as the rest.
    set_dwm_u32(hwnd, DWMWA_CAPTION_COLOR, 0xFFFF_FFFE);
}

/// The Windows 11 acrylic backdrop, so the window itself is frosted glass. False where Windows
/// has no system backdrops and the window stays opaque.
pub fn frost_window(hwnd: HWND) -> bool {
    paint_frame(hwnd.0 as isize);
    set_dwm_u32(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0 as u32);
    let margins = MARGINS {
        cxLeftWidth: -1,
        cxRightWidth: -1,
        cyTopHeight: -1,
        cyBottomHeight: -1,
    };
    let value = DWMSBT_TRANSIENTWINDOW.0;
    let frosted = unsafe {
        DwmExtendFrameIntoClientArea(hwnd, &margins).is_ok()
            && DwmSetWindowAttribute(
                hwnd,
                DWMWA_SYSTEMBACKDROP_TYPE,
                (&raw const value).cast(),
                size_of::<i32>() as u32,
            )
            .is_ok()
    };
    frosted
}

/// Let the tab strip be the title bar. The window keeps a thick frame (no caption), so it still
/// gets Snap, the shadow, and rounded corners. Over glass, DWM draws the real Windows 11
/// minimize, maximize and close buttons; `frame_proc` routes them through `DwmDefWindowProc`, so
/// they hover, click, and open Snap layouts like any window's.
pub fn remove_caption(hwnd: HWND, glass: bool) {
    unsafe {
        let _ = SetWindowSubclass(hwnd, Some(frame_proc), 1, usize::from(glass));
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) & !(WS_CAPTION.0 as isize);
        let style =
            style | (WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MINIMIZEBOX.0 | WS_MAXIMIZEBOX.0) as isize;
        SetWindowLongPtrW(hwnd, GWL_STYLE, style);
        // Ask Windows to measure the frame again, now through `frame_proc`.
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        );
    }
}

/// Make `hwnd` an islands window (see `glass::islands`): no caption and no frame drawn by
/// Windows, but its outer edges still resize it and Snap still works; maximized, its client area
/// is the monitor's work area. The app draws its own window buttons
/// (`chips::window_buttons`). Call before attaching its `GlassPanel`, which takes away the
/// rest of what Windows draws (border, corners, shadow, backdrop).
pub fn frameless(hwnd: isize) {
    set_max_button_rect(hwnd, Some(RECT::default()));
    remove_caption(HWND(hwnd as *mut _), false);
}

/// Size of the Windows caption buttons in physical pixels, or None when Windows draws none.
pub fn caption_buttons_size(hwnd: isize) -> Option<(i32, i32)> {
    if hwnd == 0 {
        return None;
    }
    let mut rc = RECT::default();
    unsafe {
        DwmGetWindowAttribute(
            HWND(hwnd as *mut _),
            DWMWA_CAPTION_BUTTON_BOUNDS,
            (&raw mut rc).cast(),
            size_of::<RECT>() as u32,
        )
    }
    .ok()?;
    let size = (rc.right - rc.left, rc.bottom - rc.top);
    (size.0 > 0 && size.1 > 0).then_some(size)
}

/// How thick the sizing frame is at the window's DPI.
unsafe fn frame_thickness(hwnd: HWND) -> i32 {
    let dpi = GetDpiForWindow(hwnd);
    GetSystemMetricsForDpi(SM_CYFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
}

/// The window's frame, without a caption.
///
/// - The client area is the whole window; a maximized window is inset by its frame, which hangs
///   off the screen edge.
/// - The outer few pixels of the client area resize the window.
/// - With glass, the frame is always drawn active: Windows otherwise swaps the backdrop for a flat
///   color while the window is inactive.
unsafe extern "system" fn frame_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    glass: usize,
) -> LRESULT {
    if glass != 0 {
        let mut handled = LRESULT(0);
        if DwmDefWindowProc(hwnd, msg, wparam, lparam, &mut handled).as_bool() {
            return handled;
        }
    }
    match msg {
        WM_NCACTIVATE if glass != 0 => DefSubclassProc(hwnd, msg, WPARAM(1), lparam),
        WM_NCCALCSIZE if wparam.0 != 0 => {
            if IsZoomed(hwnd).as_bool() {
                let params = lparam.0 as *mut NCCALCSIZE_PARAMS;
                let f = frame_thickness(hwnd);
                let r = &mut (*params).rgrc[0];
                r.left += f;
                r.top += f;
                r.right -= f;
                r.bottom -= f;
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            const HTCLIENT: isize = 1;
            const HTMAXBUTTON: isize = 9;
            let hit = DefSubclassProc(hwnd, msg, wparam, lparam);
            if hit.0 != HTCLIENT {
                return hit;
            }
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            if !IsZoomed(hwnd).as_bool() {
                let mut rc = RECT::default();
                let _ = GetWindowRect(hwnd, &mut rc);
                if let Some(edge) = edge_hit(x, y, &rc, frame_thickness(hwnd)) {
                    return LRESULT(edge);
                }
            }
            if let Ok(map) = max_rects().lock() {
                if let Some(max_rc) = map.get(&(hwnd.0 as isize)) {
                    if max_rc.right > max_rc.left {
                        let mut pt = POINT { x, y };
                        if unsafe { ScreenToClient(hwnd, &mut pt) }.as_bool()
                            && pt.x >= max_rc.left
                            && pt.x < max_rc.right
                            && pt.y >= max_rc.top
                            && pt.y < max_rc.bottom
                        {
                            return LRESULT(HTMAXBUTTON);
                        }
                    }
                }
            }
            hit
        }
        WM_NCLBUTTONDOWN if wparam.0 == 9 => LRESULT(0),
        WM_NCLBUTTONUP if wparam.0 == 9 => {
            let cmd = if IsZoomed(hwnd).as_bool() { SC_RESTORE } else { SC_MAXIMIZE };
            let _ = PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
            LRESULT(0)
        }
        _ => DefSubclassProc(hwnd, msg, wparam, lparam),
    }
}

/// Which sizing edge or corner a point is on, if any. Corners are twice as forgiving.
fn edge_hit(x: i32, y: i32, rc: &RECT, border: i32) -> Option<isize> {
    let corner = border * 2;
    let left = x < rc.left + border;
    let right = x >= rc.right - border;
    let top = y < rc.top + border;
    let bottom = y >= rc.bottom - border;
    let near_left = x < rc.left + corner;
    let near_right = x >= rc.right - corner;
    let near_top = y < rc.top + corner;
    let near_bottom = y >= rc.bottom - corner;
    // HTLEFT 10, HTRIGHT 11, HTTOP 12, HTTOPLEFT 13, HTTOPRIGHT 14, HTBOTTOM 15,
    // HTBOTTOMLEFT 16, HTBOTTOMRIGHT 17.
    Some(match () {
        _ if (top && near_left) || (left && near_top) => 13,
        _ if (top && near_right) || (right && near_top) => 14,
        _ if (bottom && near_left) || (left && near_bottom) => 16,
        _ if (bottom && near_right) || (right && near_bottom) => 17,
        _ if top => 12,
        _ if bottom => 15,
        _ if left => 10,
        _ if right => 11,
        _ => return None,
    })
}
