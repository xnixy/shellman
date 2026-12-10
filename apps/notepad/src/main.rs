#![windows_subsystem = "windows"]
//! Notepad (GPUI): plain text in tabs, quick on large files, in shellman's glass.
//!
//! `shellman-notepad [file...]` opens each file in a tab; with Notepad already open, the files go
//! to that window (`instance.rs`). Tabs left open when the window did not close normally (a crash,
//! a restart) come back, unsaved changes and all (`session.rs`).

mod app;
mod doc;
mod encoding;
mod find;
mod history;
mod instance;
mod print;
mod session;
mod text;
mod wrap;

use gpui::App;
use shellman_gpui::Palette;
use std::path::PathBuf;

fn main() {
    if shellman_core::warm::asked() {
        return;
    }
    shellman_core::timing::init("notepad");
    let files: Vec<PathBuf> = std::env::args_os()
        .skip(1)
        .filter(|a| !a.to_string_lossy().starts_with("--"))
        .map(PathBuf::from)
        .collect();
    let resident = match instance::claim(&files) {
        instance::Claim::HandedOver => return,
        instance::Claim::First(r) => r,
    };
    if resident.keeps_session {
        // After a Windows update restarts the PC, Windows starts Notepad again: its tabs come back.
        unsafe {
            let _ = windows::Win32::System::Recovery::RegisterApplicationRestart(
                windows::core::w!("--restored"),
                windows::Win32::System::Recovery::REGISTER_APPLICATION_RESTART_FLAGS(0),
            );
        }
    }
    let look = shellman_gpui::init_theme();
    let palette = Palette::current();
    let mut start = Some((files, resident));

    shellman_gpui::application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let Some((files, resident)) = start.take() else { return };
        let restore = resident.keeps_session;
        shellman_gpui::window::open_window(
            cx,
            980.0,
            680.0,
            Some((420.0, 280.0)),
            true,
            "Notepad",
            &palette,
            move |window, cx| app::NotepadView::new(files, restore, resident, look, palette, window, cx),
            |opened, cx| {
                if let Err(e) = opened {
                    eprintln!("shellman-notepad: {e}");
                    cx.quit();
                }
            },
        );
    });
}
