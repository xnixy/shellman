#![windows_subsystem = "windows"]
//! Task View: every open window at once, as live previews over the whole monitor (Win+Tab).
//!
//! Run once, it stays resident with its window out of sight; run again, or signalled by the
//! switcher's keyboard hook on Win+Tab, it shows (or hides). `--background` starts the resident
//! process without showing it. Unlike the switcher, it takes the foreground while showing, so its
//! keys come to it directly and screen readers follow its focus.
//!
//! `--gpui-preview` opens it once over the primary monitor's work area with made-up windows, for
//! looking at: no single instance, no summons, no foreground. `SHELLMAN_THEME=light`,
//! `SHELLMAN_HIGH_CONTRAST` and `SHELLMAN_SOLID` show the other looks.
//!
//! The overlay is one GPUI surface edge to edge, with Windows' acrylic behind it (a solid page
//! without transparency or in high contrast), above every window.

mod app;
mod layout;
mod select;
mod summon;
mod view;

use gpui::App;
use shellman_gpui::surface::{self, backdrop_for, Backdrop, Layer, SurfaceOptions};
use shellman_gpui::Palette;

fn main() {
    let preview = std::env::args().any(|a| a == "--gpui-preview");
    let background = std::env::args().any(|a| a == "--background");
    let instance = if preview {
        None
    } else {
        match summon::claim(background) {
            summon::Claim::Signalled => return,
            summon::Claim::Resident(instance) => Some(instance),
        }
    };
    let look = app::init_theme();
    shellman_gpui::application().run(move |cx: &mut App| {
        let palette = Palette::current();
        let opts = SurfaceOptions {
            title: "shellman task view",
            // Placed over a monitor at each showing; until then out of sight and one pixel big.
            // The preview opens on the work area (and the view places it there again, see
            // `TaskView::new`): opened at one pixel, it could be put back to that after the
            // view's placing.
            rect: if preview { app::work_area() } else { [0, 0, 1, 1] },
            layer: Layer::Top,
            no_activate: preview,
            show: preview,
            backdrop: backdrop_for(&palette, Backdrop::Acrylic),
        };
        surface::open_surface(cx, opts, move |window, cx, hwnd| {
            app::TaskView::new(window, cx, hwnd, instance, background, look)
        }, |opened, cx| {
            if opened.is_err() {
                cx.quit();
            }
        });
    });
}
