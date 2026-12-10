#![windows_subsystem = "windows"]
//! Shellman's bar: a top bar and a dock on every monitor, all windows of this one process, which
//! keeps one window list, one icon cache and the tray.
//!
//! `--no-shell` runs it beside a bar that is already the shell, for testing: no tray, and no
//! reserved space or work area changes. `--gpui-preview` shows the surfaces on screen with sample
//! data, for looking at them: like `--no-shell`, and also without the keyboard's named events,
//! the window hooks, the notifications store, Windows' banner or the residents.

mod app;
mod appbar;
mod bars;
mod calpanel;
mod dock;
mod fullscreen;
mod geom;
mod host;
mod live;
mod monitors;
mod notify;
mod place;
mod preview;
mod reserve;
mod shape;
mod topbar;
mod tray;
mod ui;
mod view;
mod wake;
mod workarea;

use reserve::Mode;

fn main() {
    shellman_core::timing::init("bar");
    let preview = std::env::args().any(|a| a == "--gpui-preview");
    let test = preview || std::env::args().any(|a| a == "--no-shell");
    shellman_gpui::application().run(move |cx: &mut gpui::App| {
        let look = app::apply_look();
        // The host window: hears monitors, power, the clock and the look change (see `host.rs`).
        host::start();
        // Become the tray first: without Explorer, app-bar requests then come to shellman,
        // which declines them, and work areas are set directly instead.
        let tray = if test { None } else { tray::Tray::start(|| wake::wake(wake::TRAY)) };
        let mode = match (test, tray.is_some()) {
            (true, _) => Mode::Off,
            (false, true) => Mode::Shell,
            (false, false) => Mode::Explorer,
        };
        let minimized = (mode == Mode::Shell).then(workarea::HiddenMinimized::start);
        // When shellman-session runs this bar (it sets SHELLMAN_SESSION), the session owns the
        // residents and restarts them; started by hand, the bar still brings them up itself.
        if mode == Mode::Shell && std::env::var_os("SHELLMAN_SESSION").is_none() {
            // The launcher and control centre live on as resident processes, hidden. A
            // `--background` start while one runs already does nothing.
            std::thread::spawn(|| {
                shellman_core::sibling::start_with("launcher", &["--background"]);
                shellman_core::sibling::start_with("control", &["--background"]);
            });
        }
        let start = app::Start { test, preview, mode };
        // The shell lives as long as the process: its windows hold it only weakly.
        std::mem::forget(app::run(start, tray, minimized, look, cx));
    });
}
