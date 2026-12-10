#![windows_subsystem = "windows"]
//! Task Manager (GPUI): what runs, what it uses, and ending what hangs.

mod actions;
mod app;
mod graph;
mod histories;
mod instance;
mod model;
mod performance;
mod processes;
mod services;

use gpui::App;
use shellman_gpui::theme::Palette;

fn main() {
    if shellman_core::warm::asked() {
        return;
    }
    shellman_core::timing::init("tasks");
    let first = match instance::claim() {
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

        let instance = first_slot.take().expect("tasks instance taken");
        shellman_gpui::window::open_window(
            cx,
            1060.0,
            720.0,
            Some((760.0, 520.0)),
            true,
            "Task Manager",
            &palette,
            move |window, cx| {
                let hwnd = shellman_gpui::window::win32_hwnd(window).unwrap_or(0);
                instance.serve(hwnd);
                app::TasksView::new(look, palette, hwnd, instance, window, cx)
            },
            |handle, cx| {
                if handle.is_err() {
                    cx.quit();
                }
            },
        );
    });
}
