//! Helper to open a frameless client-decorated GPUI window honoring `Appearance` backdrop & bounds,
//! with reliable Win32 `WM_NCHITTEST` resize edges, caption hit-testing, and drag/maximize helpers.

use crate::theme::Palette;
use gpui::{
    px, size, App, AppContext, Bounds, Context, Render, TitlebarOptions, Window, WindowBounds,
    WindowHandle, WindowOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::cell::Cell;
use std::collections::HashMap;
use std::time::Duration;
use std::sync::{Mutex, OnceLock};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClientRect, GetCursorPos, GetWindowRect, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    PostMessageW, SendMessageW, ShowWindow, SC_MAXIMIZE, SC_MINIMIZE, SC_RESTORE, SM_CXPADDEDBORDER,
    SM_CXSIZEFRAME, SWP_NOMOVE, SW_MINIMIZE, WINDOWPOS, WM_CAPTURECHANGED, WM_CLOSE, WM_LBUTTONUP, WM_NCDESTROY,
    WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_NCLBUTTONDOWN, WM_NCLBUTTONUP, WM_SYSCOMMAND, WM_WINDOWPOSCHANGED,
    WM_WINDOWPOSCHANGING,
};

const SUBCLASS_ID: usize = 0x5348_4D46;
/// How long a new window waits for its first frame before it rises into place anyway.
const FIRST_FRAME_WAIT: Duration = Duration::from_millis(400);
/// How long a closed window that is still there waits before it is taken to have refused.
const REFUSED_AFTER: Duration = Duration::from_millis(300);
const CAPTION_W: f32 = 36.0;
const WM_NCMOUSELEAVE: u32 = 0x02A2;

const HTCLIENT: isize = 1;
const HTCAPTION: isize = 2;
const HTMINBUTTON: isize = 8;
const HTMAXBUTTON: isize = 9;
const HTCLOSE: isize = 20;

#[derive(Clone, Copy)]
struct FrameCfg {
    resizable: bool,
    caption_h: f32,
    close_enabled: bool,
    full_titlebar_drag: bool,
    pressed_nc: Option<usize>,
}

fn frame_configs() -> &'static Mutex<HashMap<isize, FrameCfg>> {
    static MAP: OnceLock<Mutex<HashMap<isize, FrameCfg>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Extracts the Win32 `HWND` (as `isize`) from a GPUI [`Window`], if available.
pub fn win32_hwnd(window: &Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Closes `window` once it has sunk and faded away (`motion`), as its close button does, but
/// without asking the app again: for an app that has already decided to close (a pick made, a
/// close command), where it would call [`Window::remove_window`], which this ends with. With
/// motion off, or the window not showing, it is removed at once.
pub fn remove_moving(window: &mut Window, cx: &mut App) {
    let Some(hwnd) = win32_hwnd(window).filter(|&h| moves(HWND(h as *mut _))) else {
        window.remove_window();
        return;
    };
    let m = motion_for(hwnd, crate::motion::WINDOW);
    // Once it has left it stays out of sight (rather than back at full opacity) until it goes.
    crate::motion::conceal(hwnd, m, move || crate::motion::hold(hwnd));
    let handle = gpui::Window::window_handle(window);
    let wait = m.leave + crate::motion::LEAVE_SETTLED;
    cx.spawn(async move |cx| {
        cx.background_executor().timer(wait).await;
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    })
    .detach();
}

/// Updates the caption bar height (in logical px) and whether the entire header left of the
/// caption buttons acts as `HTCAPTION` drag chrome.
pub fn set_frame_config(hwnd: isize, caption_h: f32, full_titlebar_drag: bool) {
    if hwnd == 0 {
        return;
    }
    if let Ok(mut map) = frame_configs().lock() {
        if let Some(cfg) = map.get_mut(&hwnd) {
            cfg.caption_h = caption_h;
            cfg.full_titlebar_drag = full_titlebar_drag;
        }
    }
}

/// Enables or disables `HTCLOSE` hit-testing on the close caption button (returns `HTCLIENT` when
/// disabled so clicks do not trigger closing).
pub fn set_close_enabled(hwnd: isize, enabled: bool) {
    if hwnd == 0 {
        return;
    }
    if let Ok(mut map) = frame_configs().lock() {
        if let Some(cfg) = map.get_mut(&hwnd) {
            cfg.close_enabled = enabled;
        }
    }
}

/// Initiates a native Win32 caption drag loop from a client-area mouse-down handler.
///
/// Uses `PostMessageW` so GPUI finishes unwinding its event dispatch before the modal move loop
/// begins, and passes packed screen coordinates so the window tracks the cursor smoothly.
pub fn begin_window_drag(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut _);
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = ReleaseCapture();
        let lparam = LPARAM(((pt.y as i16 as u16 as isize) << 16) | (pt.x as i16 as u16 as isize));
        let _ = PostMessageW(Some(h), WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), lparam);
    }
}

/// Toggles between maximized and restored state via `WM_SYSCOMMAND`.
pub fn toggle_maximize(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut _);
    unsafe {
        let cmd = if IsZoomed(h).as_bool() {
            SC_RESTORE
        } else {
            SC_MAXIMIZE
        };
        let _ = PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
    }
}

fn install_frame_subclass(hwnd: isize, resizable: bool) {
    if hwnd == 0 {
        return;
    }
    if let Ok(mut map) = frame_configs().lock() {
        map.insert(
            hwnd,
            FrameCfg {
                resizable,
                caption_h: crate::titlebar::TITLEBAR_H,
                close_enabled: true,
                // The title bar's own `WindowControlArea::Drag` strips move the window, so its
                // buttons, tabs and search fields stay clickable.
                full_titlebar_drag: false,
                pressed_nc: None,
            },
        );
    }
    unsafe {
        let _ = SetWindowSubclass(HWND(hwnd as *mut _), Some(gpui_frame_proc), SUBCLASS_ID, 0);
    }
}

unsafe extern "system" fn gpui_frame_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    match msg {
        WM_NCDESTROY => {
            if let Ok(mut map) = frame_configs().lock() {
                map.remove(&(hwnd.0 as isize));
            }
            let _ = RemoveWindowSubclass(hwnd, Some(gpui_frame_proc), id);
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_NCHITTEST => {
            let cfg = frame_configs()
                .lock()
                .ok()
                .and_then(|map| map.get(&(hwnd.0 as isize)).copied());
            let Some(cfg) = cfg else {
                return DefSubclassProc(hwnd, msg, wparam, lparam);
            };

            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            let dpi = GetDpiForWindow(hwnd).max(96);

            if cfg.resizable && !IsZoomed(hwnd).as_bool() {
                let border =
                    (GetSystemMetricsForDpi(SM_CXSIZEFRAME, dpi)
                        + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi))
                    .max(6);
                let mut win_rc = RECT::default();
                if GetWindowRect(hwnd, &mut win_rc).is_ok() {
                    if let Some(edge) = edge_hit(x, y, &win_rc, border) {
                        return LRESULT(edge);
                    }
                }
            }

            let mut pt = POINT { x, y };
            let mut client_rc = RECT::default();
            if ScreenToClient(hwnd, &mut pt).as_bool() && GetClientRect(hwnd, &mut client_rc).is_ok()
            {
                let scale = dpi as f32 / 96.0;
                let cap_w = (CAPTION_W * scale).round() as i32;
                let bar_h = (cfg.caption_h * scale).round() as i32;

                if pt.y >= 0 && pt.y < bar_h {
                    if pt.x >= client_rc.right - cap_w {
                        return LRESULT(if cfg.close_enabled { HTCLOSE } else { HTCLIENT });
                    }
                    if cfg.resizable {
                        if pt.x >= client_rc.right - cap_w * 2 {
                            return LRESULT(HTMAXBUTTON);
                        }
                        if pt.x >= client_rc.right - cap_w * 3 {
                            return LRESULT(HTMINBUTTON);
                        }
                        if cfg.full_titlebar_drag {
                            return LRESULT(HTCAPTION);
                        }
                    } else {
                        if pt.x >= client_rc.right - cap_w * 2 {
                            return LRESULT(HTMINBUTTON);
                        }
                        if cfg.full_titlebar_drag {
                            return LRESULT(HTCAPTION);
                        }
                    }
                }
            }

            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        // A press or double-click on a drag strip (`WindowControlArea::Drag`) goes straight to
        // Windows, which moves the window (or maximizes it on a double-click). GPUI would offer it
        // to the view first, and any focusable view under it (Files' and the terminal's roots)
        // takes it, so the window would never move.
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK if wparam.0 == HTCAPTION as usize => {
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        // Closing, minimising and restoring move (see `motion`): the window leaves first and is
        // then closed or minimised; a restored one is held out of sight until it is in place.
        WM_CLOSE if close_moves(hwnd) => {
            let h = hwnd.0 as isize;
            crate::motion::conceal(h, motion_for(h, crate::motion::WINDOW), move || close_now(h));
            LRESULT(0)
        }
        WM_SYSCOMMAND if wparam.0 & 0xFFF0 == SC_MINIMIZE as usize && moves(hwnd) => {
            let h = hwnd.0 as isize;
            crate::motion::conceal(h, motion_for(h, crate::motion::MINIMISE), move || unsafe {
                let _ = ShowWindow(HWND(h as *mut _), SW_MINIMIZE);
            });
            LRESULT(0)
        }
        WM_WINDOWPOSCHANGING => {
            // SAFETY: Windows passes a WINDOWPOS with this message.
            let pos = unsafe { &*(lparam.0 as *const WINDOWPOS) };
            // Restoring: Windows no longer calls it minimised by now, but it still sits where
            // minimised windows go, and is about to move out of there.
            let mut now = RECT::default();
            let _ = GetWindowRect(hwnd, &mut now);
            if now.left <= -32000 && pos.flags.0 & SWP_NOMOVE.0 == 0 && pos.x > -32000 && crate::motion::enabled() {
                crate::motion::hold(hwnd.0 as isize);
                RESTORING.with(|r| r.set(hwnd.0 as isize));
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        WM_WINDOWPOSCHANGED => {
            let result = DefSubclassProc(hwnd, msg, wparam, lparam);
            let h = hwnd.0 as isize;
            if RESTORING.with(|r| r.get()) == h && !IsIconic(hwnd).as_bool() {
                RESTORING.with(|r| r.set(0));
                crate::motion::release(h, motion_for(h, crate::motion::MINIMISE));
            }
            result
        }
        WM_NCLBUTTONDOWN => {
            let hit = wparam.0;
            if hit == HTMINBUTTON as usize || hit == HTMAXBUTTON as usize || hit == HTCLOSE as usize {
                if let Ok(mut map) = frame_configs().lock() {
                    if let Some(cfg) = map.get_mut(&(hwnd.0 as isize)) {
                        let allowed = hit == HTMINBUTTON as usize
                            || (hit == HTMAXBUTTON as usize && cfg.resizable)
                            || (hit == HTCLOSE as usize && cfg.close_enabled);
                        cfg.pressed_nc = allowed.then_some(hit);
                    }
                }
                LRESULT(0)
            } else {
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
        }
        WM_NCLBUTTONUP => {
            let hit = wparam.0;
            if hit == HTMINBUTTON as usize || hit == HTMAXBUTTON as usize || hit == HTCLOSE as usize {
                let state = frame_configs().lock().ok().and_then(|mut map| {
                    let cfg = map.get_mut(&(hwnd.0 as isize))?;
                    let pressed = cfg.pressed_nc.take();
                    Some((pressed, cfg.resizable, cfg.close_enabled))
                });
                if let Some((pressed, resizable, close_enabled)) = state {
                    if pressed == Some(hit) {
                        if hit == HTMINBUTTON as usize {
                            let _ = PostMessageW(
                                Some(hwnd),
                                WM_SYSCOMMAND,
                                WPARAM(SC_MINIMIZE as usize),
                                LPARAM(0),
                            );
                        } else if hit == HTMAXBUTTON as usize && resizable {
                            let cmd = if IsZoomed(hwnd).as_bool() {
                                SC_RESTORE
                            } else {
                                SC_MAXIMIZE
                            };
                            let _ =
                                PostMessageW(Some(hwnd), WM_SYSCOMMAND, WPARAM(cmd as usize), LPARAM(0));
                        } else if hit == HTCLOSE as usize && close_enabled {
                            let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                    }
                }
                LRESULT(0)
            } else {
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
        }
        WM_NCMOUSELEAVE | WM_CAPTURECHANGED | WM_LBUTTONUP => {
            if let Ok(mut map) = frame_configs().lock() {
                if let Some(cfg) = map.get_mut(&(hwnd.0 as isize)) {
                    cfg.pressed_nc = None;
                }
            }
            DefSubclassProc(hwnd, msg, wparam, lparam)
        }
        _ => DefSubclassProc(hwnd, msg, wparam, lparam),
    }
}

thread_local! {
    /// A window let through to close for real (its leaving is done), so its `WM_CLOSE` passes.
    static CLOSING: Cell<isize> = const { Cell::new(0) };
    /// A window being restored from minimised, held out of sight until it is in place.
    static RESTORING: Cell<isize> = const { Cell::new(0) };
}

/// Whether the window would move now: motion is on and the window shows.
fn moves(hwnd: HWND) -> bool {
    crate::motion::enabled() && unsafe { IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() }
}

/// Whether a `WM_CLOSE` should first take the window out of sight (not one let through by
/// [`close_now`]).
fn close_moves(hwnd: HWND) -> bool {
    CLOSING.with(|c| c.get()) != hwnd.0 as isize && moves(hwnd)
}

/// `m`, or a fade alone for a maximised window, which has no room to move in.
fn motion_for(hwnd: isize, m: crate::motion::Motion) -> crate::motion::Motion {
    if unsafe { IsZoomed(HWND(hwnd as *mut _)) }.as_bool() {
        m.from(crate::motion::From::Nowhere)
    } else {
        m
    }
}

/// Closes a window that has left. GPUI closes it a moment later, or the app refuses (it asks
/// first, say): the window stays out of sight meanwhile, and comes back if it is still there
/// after [`REFUSED_AFTER`].
fn close_now(hwnd: isize) {
    let h = HWND(hwnd as *mut _);
    CLOSING.with(|c| c.set(hwnd));
    unsafe {
        let _ = SendMessageW(h, WM_CLOSE, Some(WPARAM(0)), Some(LPARAM(0)));
    }
    CLOSING.with(|c| c.set(0));
    if unsafe { IsWindow(Some(h)) }.as_bool() {
        crate::motion::hold(hwnd);
        std::thread::spawn(move || {
            std::thread::sleep(REFUSED_AFTER);
            if unsafe { IsWindow(Some(HWND(hwnd as *mut _))) }.as_bool() {
                crate::motion::release(hwnd, motion_for(hwnd, crate::motion::WINDOW));
            }
        });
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

/// Opens a centered GPUI window using shellman's frameless titlebar and backdrop preference.
/// GPUI opens it on its next turn, not inside this call: `build` runs then, and `then` gets the
/// result.
pub fn open_window<V: Render + 'static>(
    cx: &mut App,
    width: f32,
    height: f32,
    min_size: Option<(f32, f32)>,
    resizable: bool,
    title: &str,
    palette: &Palette,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V + 'static,
    then: impl FnOnce(gpui::Result<WindowHandle<V>>, &mut App) + 'static,
) {
    crate::motion::sync_gpui(cx);
    let bounds = Bounds::centered(None, size(px(width), px(height)), cx);
    let title_owned = title.to_owned();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some(title_owned.clone().into()),
            appears_transparent: true,
            traffic_light_position: None,
        }),
        window_background: palette.backdrop_appearance(),
        is_resizable: resizable,
        is_minimizable: true,
        window_min_size: min_size.map(|(w, h)| size(px(w), px(h))),
        // Shown below, once it is layered and out of sight, so it can rise into place.
        show: false,
        ..Default::default()
    };
    let made = std::rc::Rc::new(Cell::new(0isize));
    let made_in = made.clone();
    let opening = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title_owned);
        if let Some(hwnd) = win32_hwnd(window) {
            install_frame_subclass(hwnd, resizable);
            made_in.set(hwnd);
        }
        cx.new(|cx| build(window, cx))
    });
    cx.spawn(async move |cx| {
        let result = opening.await;
        let hwnd = made.get();
        if let Ok(handle) = &result {
            // Out of GPUI's update: layered, held out of sight, shown and given the focus; it
            // rises into place once its first frame is drawn (or after a moment, if none comes).
            crate::motion::prepare(hwnd, true);
            crate::motion::hold(hwnd);
            let _ = handle.update(cx, |_, window, _| {
                window.activate_window();
                window.on_next_frame(move |_, _| crate::motion::release(hwnd, crate::motion::WINDOW));
            });
            let fallback = cx.background_executor().timer(FIRST_FRAME_WAIT);
            cx.spawn(async move |_| {
                fallback.await;
                crate::motion::release(hwnd, crate::motion::WINDOW);
            })
            .detach();
        }
        cx.update(|cx| then(result, cx));
    })
    .detach();
}
