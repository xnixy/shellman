#![windows_subsystem = "windows"]
//! Launcher: shellman's Start menu and search, a floating glass panel.
//!
//! Run once, it stays resident with its window hidden; run again (the top bar's launcher button
//! does), it tells the resident one to show or hide, and exits. `--background` starts the
//! resident process without showing the panel.
//!
//! `--gpui-preview` opens a stand-alone copy to look at: it claims no single instance, answers
//! no summons, leaves the keyboard where it is, starts nothing that is picked, and ends on Esc or
//! a click away. `--query <text>` starts it with text typed (the result list).

mod app;
mod fade;
mod grid;
mod icon;
mod label;
mod menu;
mod rank;
mod results;
mod section;
mod summon;
mod usage;

use shellman_gpui::surface::{self, Backdrop, Layer, SurfaceOptions};

fn main() {
    shellman_core::timing::init("launcher");
    let args: Vec<String> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let background = has("--background");
    let preview = has("--gpui-preview");
    let query = args.iter().skip_while(|a| *a != "--query").nth(1).cloned();
    let instance = if preview {
        summon::Instance::detached()
    } else {
        match summon::claim(background) {
            summon::Claim::Signalled => return,
            summon::Claim::Resident(instance) => instance,
        }
    };
    let look = shellman_gpui::init_theme();
    let mut slot = Some(instance);
    shellman_core::timing::mark("gpui start");
    shellman_gpui::application().run(move |cx| {
        let Some(instance) = slot.take() else { return };
        let opts = SurfaceOptions {
            title: "shellman launcher",
            // Placed for real on each showing (`summon::show`); out of sight (and shrunk) until then.
            rect: [0, 0, 800, 800],
            layer: Layer::Top,
            // It takes the keyboard while open: its search field is typed into.
            no_activate: false,
            show: false,
            backdrop: Backdrop::Transparent,
        };
        surface::open_surface(cx, opts, move |window, cx, hwnd| {
            app::Launcher::new(window, cx, hwnd, look, instance, background, preview, query)
        }, |opened, cx| {
            if opened.is_err() {
                cx.quit();
            }
        });
    });
}
