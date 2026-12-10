#![windows_subsystem = "windows"]
//! Settings (GPUI): one window for everything shellman can be set up for. It edits the same
//! files the other apps watch, so they follow as you change things.

mod app;
mod instance;
mod page;
mod pick;
mod saver;
mod search;
mod sections;
mod state;

use gpui::App;
use shellman_gpui::theme::Palette;

fn main() {
    // A warming run (see `core::warm`): nothing to do but have run.
    if shellman_core::warm::asked() {
        return;
    }
    shellman_core::timing::init("settings");
    // `--page sound` opens on that page; a window already open is brought to it.
    let mut page = std::env::args()
        .skip_while(|a| a != "--page")
        .nth(1)
        .and_then(|slug| sections::Section::from_slug(&slug));
    // `--check-fonts`, at sign-in: window text comes back if a theme reset it, and the window
    // opens on the Fonts page only if a Windows update put Segoe UI back.
    if std::env::args().any(|a| a == shellman_sysfont::autostart::CHECK_FLAG) {
        if !shellman_sysfont::check::at_signin().segoe_back {
            return;
        }
        page = Some(sections::Section::Fonts);
    }
    let first = match instance::claim(page) {
        instance::Claim::Signalled => return,
        instance::Claim::First(first) => first,
    };

    let look = shellman_gpui::init_theme();
    let palette = Palette::current();
    let mut first_slot = Some(first);

    shellman_gpui::application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let instance = first_slot.take().expect("settings instance taken");
        shellman_gpui::window::open_window(
            cx,
            960.0,
            720.0,
            Some((700.0, 540.0)),
            true,
            "shellman Settings",
            &palette,
            move |window, cx| {
                let hwnd = shellman_gpui::window::win32_hwnd(window).unwrap_or(0);
                instance.serve(hwnd);
                app::SettingsView::new(look, instance, page, window, cx)
            },
            |handle, cx| {
                if handle.is_err() {
                    cx.quit();
                }
            },
        );
    });
}
