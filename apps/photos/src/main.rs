#![windows_subsystem = "windows"]
//! Photos: shellman's picture viewer, and a library of the user's photos by date. Started with a
//! picture (as the app for a file type, or from "Open with") it shows that picture with the others
//! in its folder either side; started on its own it shows the library.

mod actions;
mod app;
mod args;
mod com;
mod decode;
mod exif;
mod folder;
mod grid;
mod group;
mod library;
mod loader;
mod meta;
mod settings;
mod thumbs;
mod ui;
mod viewer;
mod zoom;

use gpui::App;
use shellman_gpui::Palette;
use shellman_ui::theme;

fn main() {
    if shellman_core::warm::asked() {
        return;
    }
    shellman_core::timing::init("photos");
    let start = args::parse(std::env::args_os().skip(1));
    unsafe {
        // The clipboard and Windows' folder dialog want OLE on the UI thread.
        let _ = windows::Win32::System::Ole::OleInitialize(None);
    }
    let look = shellman_gpui::init_theme();
    let palette = Palette::current();
    let z = theme::env::text_scale();
    let (size, min) = theme::env::scaled_window([1180.0, 780.0], [560.0, 420.0], z, theme::env::work_area_points());
    let mut start_slot = Some(start);

    shellman_gpui::application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let start = start_slot.take().expect("start taken once");
        shellman_gpui::window::open_window(
            cx,
            size[0],
            size[1],
            Some((min[0], min[1])),
            true,
            "Photos",
            &palette,
            move |window, cx| {
                let hwnd = shellman_gpui::window::win32_hwnd(window).unwrap_or(0);
                app::PhotosView::new(start, look, hwnd, window, cx)
            },
            |opened, cx| match opened {
                Ok(_) => cx.activate(true),
                Err(_) => cx.quit(),
            },
        );
    });
}
