#![windows_subsystem = "windows"]
//! Control centre: Wi-Fi, Bluetooth, sound, brightness, now playing and power, in a glass panel
//! that drops from the top-right corner of the screen under the pointer.
//!
//! Run once, it stays resident with its window hidden; run again (the top bar's status group
//! does), it tells the resident one to show or hide, and exits. `--background` starts the
//! resident process without showing the panel.
//!
//! `--gpui-preview` opens the panel on its own with sample data, to look at: no single instance,
//! no hooks, nothing live and nothing done to the system; Esc ends it. With it, `--light` shows
//! the light palette, `--power` the power choices, `--expanded` every sound output and `--focus`
//! a keyboard focus ring.

mod app;
mod place;
mod power_menu;
mod settings_page;
mod summon;
mod views;

use gpui::App;
use shellman_gpui::surface::{self, glass_style, GlassPanel, Layer, SurfaceOptions};
use std::sync::atomic::Ordering;
use std::sync::Arc;

fn main() {
    shellman_core::timing::init("control");
    let has = |flag: &str| std::env::args().any(|a| a == flag);
    let preview = has("--gpui-preview");
    let background = has("--background");
    // SHELLMAN_FORCE_LIGHT: look at the light palette without changing Windows' setting.
    if std::env::var_os("SHELLMAN_FORCE_LIGHT").is_some() || (preview && has("--light")) {
        app::FORCE_LIGHT.store(true, Ordering::Relaxed);
    }
    let instance = if preview {
        None
    } else {
        match summon::claim(background) {
            summon::Claim::Signalled => return,
            summon::Claim::Resident(instance) => Some(instance),
        }
    };
    let sample = (has("--power"), has("--expanded"), has("--focus"));
    let look = shellman_gpui::init_theme();
    shellman_core::timing::mark("gpui start");
    shellman_gpui::application().run(move |cx: &mut App| {
        let opts = SurfaceOptions {
            title: "shellman control centre",
            // Placed and sized at each showing (see `summon`).
            rect: [0, 0, 1, 1],
            layer: Layer::Top,
            // The panel takes the keyboard: Esc, Tab and the arrows work in it.
            no_activate: false,
            show: false,
            backdrop: surface::Backdrop::Transparent,
        };
        // The instance's mutex and event stay open for as long as the process runs (nothing
        // closes them), so the next start finds this one.
        let resident: Option<&'static _> = instance.map(|i| &*Box::leak(Box::new(i)));
        surface::open_surface(cx, opts, move |window, cx, hwnd| {
            let waker = shellman_gpui::wake::waker(cx, |this: &mut app::Control, cx| this.on_wake(cx));
            let shared = Arc::new(summon::Shared::new(waker.clone(), preview));
            // Rounded glass under the island; without it (not composed), the island paints its
            // own surface.
            let panel = (hwnd != 0).then(|| GlassPanel::attach(hwnd, glass_style(place::RADIUS)));
            if hwnd != 0 {
                summon::prepare(hwnd, shared.clone());
            }
            let mut view = app::Control::new(window, cx, hwnd, shared.clone(), waker, panel, look, preview);
            if preview {
                view.sample(sample.0, sample.1, sample.2);
                summon::request_show(hwnd, &shared);
            } else if let Some(instance) = resident {
                instance.serve(hwnd, shared.clone());
                if !background {
                    instance.summon();
                }
            }
            view
        }, |opened, cx| {
            if opened.is_err() {
                cx.quit();
            }
        });
    });
}
