//! Shell surfaces as GPUI windows: the bars, the dock, the shelf, the launcher, the switcher, Task
//! View, the control centre, the desktop and their popups. Unlike an app window
//! (`crate::window::open_window`) a surface has no frame and no taskbar button, sits where the shell
//! puts it in physical pixels, and can stay on top, keep the focus where it was, or let clicks
//! through.
//!
//! The content is drawn on a transparent window (GPUI composes it with DirectComposition, so
//! anything not painted shows what is behind). A floating panel keeps shellman's rounded glass
//! from `shellman_ui::glass`: attach a [`GlassPanel`] to the window's handle in `build`, keep it
//! in the view, and pass it [`glass_style`] when the theme may have changed. An overlay that covers
//! a whole monitor (Task View, the switcher) uses [`Backdrop::Acrylic`] instead.
//!
//! Moving, sizing, showing or hiding a GPUI window sends it messages that GPUI handles at once,
//! and GPUI cannot take them while it is in one of its own updates (inside `render`, a listener,
//! `update`, `open_window`): the window then never learns its new size. So call [`place`],
//! [`show`], [`hide`] and any other `SetWindowPos`/`ShowWindow` from outside one: a spawned task
//! between awaits, another thread, or [`later`] ([`later_on_ui_thread`] where no `App` is at hand).
//!
//! Where the glass is not composed (high contrast, Remote Desktop, `SHELLMAN_SOLID`), a panel
//! paints its islands itself: [`solid_islands`].

use crate::theme::Palette;
use gpui::{
    point, px, size, App, AppContext, Bounds, Context, Render, TitlebarOptions, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions,
};
pub use shellman_ui::glass::{GlassPanel, Island};
use shellman_ui::glass::Style;
use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, GWL_STYLE,
    HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_SHOWNA, WS_CAPTION, WS_EX_APPWINDOW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP, WS_SYSMENU, WS_THICKFRAME,
};

/// What shows behind a surface's content.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Backdrop {
    /// Nothing: unpainted pixels show the desktop. Floating panels put a [`GlassPanel`] here.
    Transparent,
    /// Windows' acrylic edge to edge, for an overlay over a whole monitor.
    Acrylic,
    /// A solid window (no transparency, high contrast).
    Opaque,
}

/// Where a surface stacks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// Over ordinary windows (bars, docks, popups, overlays).
    Top,
    /// Among ordinary windows.
    Normal,
    /// Under every window (the desktop's widgets).
    Bottom,
}

/// How to open a surface.
#[derive(Clone, Copy, Debug)]
pub struct SurfaceOptions<'a> {
    /// The window's title: not shown, but screen readers, Task Manager and `FindWindow` see it.
    pub title: &'a str,
    /// Where on the screen, in physical pixels: `[left, top, width, height]`.
    pub rect: [i32; 4],
    pub layer: Layer,
    /// Clicks do not take the focus from the window that has it (bars, docks, the switcher).
    pub no_activate: bool,
    /// Whether it shows as soon as it opens; a resident surface opens hidden and shows on demand.
    pub show: bool,
    pub backdrop: Backdrop,
}

impl Default for SurfaceOptions<'_> {
    fn default() -> Self {
        Self {
            title: "shellman",
            rect: [0, 0, 400, 300],
            layer: Layer::Top,
            no_activate: true,
            show: true,
            backdrop: Backdrop::Transparent,
        }
    }
}

/// The backdrop that suits the theme: acrylic or transparent normally, opaque with no
/// transparency or in high contrast.
pub fn backdrop_for(p: &Palette, wanted: Backdrop) -> Backdrop {
    if p.backdrop_appearance() == WindowBackgroundAppearance::Opaque {
        Backdrop::Opaque
    } else {
        wanted
    }
}

/// Opens a surface. GPUI opens windows on its next turn, not inside this call: `build` runs then,
/// with the window's handle (`HWND` as `isize`) to attach glass, hooks or an accessibility adapter
/// to; the window is then placed and shown (out of GPUI's update), and `then` gets the result.
pub fn open_surface<V: Render + 'static>(
    cx: &mut App,
    opts: SurfaceOptions<'_>,
    build: impl FnOnce(&mut Window, &mut Context<V>, isize) -> V + 'static,
    then: impl FnOnce(gpui::Result<WindowHandle<V>>, &mut App) + 'static,
) {
    let [_, _, w, h] = opts.rect;
    let title: gpui::SharedString = opts.title.to_owned().into();
    let options = WindowOptions {
        // Placed for real (in physical pixels) right after it opens.
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            point(px(0.), px(0.)),
            size(px(w.max(1) as f32), px(h.max(1) as f32)),
        ))),
        titlebar: Some(TitlebarOptions { title: Some(title.clone()), appears_transparent: true, traffic_light_position: None }),
        focus: !opts.no_activate && opts.show,
        show: false,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: match opts.backdrop {
            Backdrop::Transparent => WindowBackgroundAppearance::Transparent,
            Backdrop::Acrylic => WindowBackgroundAppearance::Blurred,
            Backdrop::Opaque => WindowBackgroundAppearance::Opaque,
        },
        ..Default::default()
    };
    crate::motion::sync_gpui(cx);
    let made = std::rc::Rc::new(std::cell::Cell::new(0isize));
    let made_in = made.clone();
    let opening = cx.open_window(options, move |window, cx| {
        window.set_window_title(&title);
        let hwnd = crate::window::win32_hwnd(window).unwrap_or(0);
        if hwnd != 0 {
            whole_client(hwnd);
        }
        made_in.set(hwnd);
        cx.new(|cx| build(window, cx, hwnd))
    });
    let (layer, no_activate, rect, shown) = (opts.layer, opts.no_activate, opts.rect, opts.show);
    cx.spawn(async move |cx| {
        let result = opening.await;
        // Framed, placed and shown out of GPUI's update (see the module's notes).
        let hwnd = made.get();
        if result.is_ok() && hwnd != 0 {
            dress(hwnd, layer, no_activate);
            // Layered, so it can fade (`motion`); showing and hiding it with motion is the app's.
            crate::motion::prepare(hwnd, false);
            place(hwnd, rect);
            if shown {
                show(hwnd, layer);
            }
        }
        cx.update(|cx| then(result, cx));
    })
    .detach();
}

/// Runs `f` on the UI thread once GPUI is out of the current update: for window calls that GPUI
/// must hear about (see the module's notes).
pub fn later(cx: &App, f: impl FnOnce() + 'static) {
    cx.spawn(async move |_| f()).detach();
}

/// The whole window is client area. GPUI insets the client area of a window whose title bar it
/// hides, popups included: a full-screen surface would leave strips uncovered, and one shrunk to
/// a pixel (`park::shrink`) a negative client size that GPUI's renderer fails on and then
/// crashes. Installed before anything sizes the window.
fn whole_client(hwnd: isize) {
    use windows::Win32::UI::Shell::SetWindowSubclass;
    unsafe {
        let _ = SetWindowSubclass(HWND(hwnd as *mut _), Some(whole_client_proc), WHOLE_CLIENT, 0);
    }
}

const WHOLE_CLIENT: usize = 0x5753_4643;

unsafe extern "system" fn whole_client_proc(
    hwnd: HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    id: usize,
    _data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::Foundation::LRESULT;
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{WM_NCCALCSIZE, WM_NCDESTROY};
    // A shell surface is never left minimized ("minimize all" included).
    if let Some(result) = shellman_core::stay_shown::message(hwnd.0 as isize, msg, wparam.0) {
        return LRESULT(result);
    }
    match msg {
        // The proposed window rectangle stays the client rectangle.
        WM_NCCALCSIZE if wparam.0 != 0 => LRESULT(0),
        WM_NCDESTROY => {
            let _ = unsafe { RemoveWindowSubclass(hwnd, Some(whole_client_proc), id) };
            unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
        }
        _ => unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) },
    }
}

/// A popup's frame: no caption or sizing border, no taskbar button, the layer's z-order and
/// whether clicks take the focus.
fn dress(hwnd: isize, layer: Layer, no_activate: bool) {
    let h = HWND(hwnd as *mut _);
    unsafe {
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        let style = (style & !(WS_CAPTION.0 | WS_THICKFRAME.0 | WS_SYSMENU.0 | WS_MAXIMIZEBOX.0 | WS_MINIMIZEBOX.0))
            | WS_POPUP.0;
        SetWindowLongPtrW(h, GWL_STYLE, style as isize);
        let mut ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        ex = (ex & !WS_EX_APPWINDOW.0) | WS_EX_TOOLWINDOW.0;
        if no_activate {
            ex |= WS_EX_NOACTIVATE.0;
        } else {
            ex &= !WS_EX_NOACTIVATE.0;
        }
        if layer == Layer::Top {
            ex |= WS_EX_TOPMOST.0;
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex as isize);
        let after = match layer {
            Layer::Top => Some(HWND_TOPMOST),
            Layer::Normal => Some(HWND_NOTOPMOST),
            Layer::Bottom => Some(HWND_BOTTOM),
        };
        let _ = SetWindowPos(h, after, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
    }
}

/// Moves and sizes a surface, in physical pixels, without changing its z-order or the focus.
pub fn place(hwnd: isize, [x, y, w, h]: [i32; 4]) {
    if hwnd == 0 {
        return;
    }
    unsafe {
        let _ = SetWindowPos(HWND(hwnd as *mut _), None, x, y, w.max(1), h.max(1), SWP_NOZORDER | SWP_NOACTIVATE);
    }
    keep_glass_under(hwnd);
}

/// [`place`] from a `RECT`.
pub fn place_rect(hwnd: isize, r: RECT) {
    place(hwnd, [r.left, r.top, r.right - r.left, r.bottom - r.top]);
}

/// Shows a surface without taking the focus, at the top of its layer.
pub fn show(hwnd: isize, layer: Layer) {
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut _);
    unsafe {
        let after = match layer {
            Layer::Top => Some(HWND_TOPMOST),
            Layer::Normal => None,
            Layer::Bottom => Some(HWND_BOTTOM),
        };
        let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW;
        if after.is_none() {
            flags |= SWP_NOZORDER;
        }
        let _ = SetWindowPos(h, after, 0, 0, 0, 0, flags);
        let _ = ShowWindow(h, SW_SHOWNA);
    }
    keep_glass_under(hwnd);
}

/// Puts the surface's glass (its [`GlassPanel`] backdrop window, if it has one) right under it
/// again. Showing, raising or activating a surface can leave the glass above it, blurring its
/// content; [`show`] and [`place`] do this themselves, and a surface that takes the foreground
/// (`SetForegroundWindow`) calls it after.
pub fn keep_glass_under(hwnd: isize) {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{GetPropW, SWP_NOOWNERZORDER};
    if hwnd == 0 {
        return;
    }
    unsafe {
        let backdrop = GetPropW(HWND(hwnd as *mut _), w!("ShellmanGlassBackdrop"));
        if !backdrop.is_invalid() {
            let flags = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER;
            let _ = SetWindowPos(HWND(backdrop.0), Some(HWND(hwnd as *mut _)), 0, 0, 0, 0, flags);
        }
    }
}

/// Hides a surface (a resident one stays alive to show again quickly).
pub fn hide(hwnd: isize) {
    if hwnd != 0 {
        unsafe {
            let _ = ShowWindow(HWND(hwnd as *mut _), SW_HIDE);
        }
    }
}

/// Lets clicks pass through the whole window to what is under it (a fading notification, an
/// overlay that is only showing), or takes them again. A window that can move (`motion::prepare`)
/// stays layered either way.
pub fn set_click_through(hwnd: isize, through: bool) {
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut _);
    let keep_layered = crate::motion::is_prepared(hwnd);
    unsafe {
        let mut ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if through {
            ex |= WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0;
        } else if keep_layered {
            ex &= !WS_EX_TRANSPARENT.0;
        } else {
            ex &= !(WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0);
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex as isize);
    }
}

/// Changes whether clicks take the focus (a launcher takes it while its search field is open).
pub fn set_no_activate(hwnd: isize, no_activate: bool) {
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut _);
    unsafe {
        let mut ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if no_activate {
            ex |= WS_EX_NOACTIVATE.0;
        } else {
            ex &= !WS_EX_NOACTIVATE.0;
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, ex as isize);
    }
}

/// The fill and edge of an island the window paints itself, where its glass is not composed
/// (see `shellman_ui::glass::islands::solid_look`).
pub fn solid_look(style: &Style) -> (gpui::Rgba, gpui::Rgba) {
    let (fill, edge) = shellman_ui::glass::islands::solid_look(style);
    (crate::theme::to_rgba(fill), crate::theme::to_rgba(edge))
}

/// The islands painted solid, to go under the content when there is no composed glass: each a
/// rounded fill of [`solid_look`] with a 1 px edge, faded by the island's opacity (not in high
/// contrast). Positioned absolutely, in the window's points.
pub fn solid_islands(islands: &[Island], style: &Style) -> Vec<gpui::AnyElement> {
    use gpui::{div, IntoElement, Styled};
    let (fill, edge) = solid_look(style);
    let hc = shellman_ui::theme::colors().high_contrast;
    islands
        .iter()
        .map(|island| {
            let r = island.rect;
            let radius = island.radius.min(r.height().min(r.width()) / 2.0);
            let fade = |c: gpui::Rgba| if hc { c } else { gpui::Rgba { a: c.a * island.opacity.clamp(0.0, 1.0), ..c } };
            div()
                .absolute()
                .left(px(r.left()))
                .top(px(r.top()))
                .w(px(r.width()))
                .h(px(r.height()))
                .rounded(px(radius))
                .bg(fade(fill))
                .border_1()
                .border_color(fade(edge))
                .into_any_element()
        })
        .collect()
}

thread_local! {
    static UI_EXECUTOR: RefCell<Option<gpui::ForegroundExecutor>> = const { RefCell::new(None) };
}

/// Hands this (the UI) thread the app's executor, for [`later_on_ui_thread`]. Call once at start.
pub fn init_later(cx: &App) {
    UI_EXECUTOR.with(|e| *e.borrow_mut() = Some(cx.foreground_executor().clone()));
}

/// [`later`] for code with no `App` at hand (a window procedure's helpers, a frame callback):
/// runs `f` on the UI thread once GPUI is out of its current update. Before [`init_later`] (and
/// in tests, or on another thread) it runs `f` at once.
pub fn later_on_ui_thread(f: impl FnOnce() + 'static) {
    match UI_EXECUTOR.with(|e| e.borrow().clone()) {
        Some(exec) => exec.spawn(async move { f() }).detach(),
        None => f(),
    }
}

/// The theme's floating glass for a panel with corners of `radius` (logical px), to pass to
/// [`GlassPanel::attach`] and [`GlassPanel::set_style`].
pub fn glass_style(radius: f32) -> shellman_ui::glass::Style {
    shellman_ui::glass::Style::from_theme(radius)
}
