//! Helper to open a frameless client-decorated GPUI window honoring `Appearance` backdrop & bounds.

use crate::theme::Palette;
use gpui::{
    px, size, App, AppContext, Bounds, Context, Render, TitlebarOptions, Window, WindowBounds,
    WindowHandle, WindowOptions,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Extracts the Win32 `HWND` (as `isize`) from a GPUI [`Window`], if available.
pub fn win32_hwnd(window: &Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Opens a centered GPUI window using shellman's frameless titlebar and backdrop preference.
pub fn open_window<V: Render + 'static>(
    cx: &mut App,
    width: f32,
    height: f32,
    min_size: Option<(f32, f32)>,
    resizable: bool,
    title: &str,
    palette: &Palette,
    build: impl FnOnce(&mut Window, &mut Context<V>) -> V,
) -> gpui::Result<WindowHandle<V>> {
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
        ..Default::default()
    };
    cx.open_window(options, move |window, cx| {
        window.set_window_title(&title_owned);
        cx.new(|cx| build(window, cx))
    })
}
