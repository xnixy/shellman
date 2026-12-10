#![windows_subsystem = "windows"]
//! Clipboard history: what is copied is kept, and Win+V (through the switcher's keyboard hook)
//! shows it in a glass panel by the text caret, to paste again.
//!
//! A resident process, started by the session with `--background`. It holds both halves:
//!
//! - the watcher (`watch`), a message-only window on its own thread that Windows tells about each
//!   copy; it sleeps in `GetMessageW` between copies and costs nothing while nothing is copied;
//! - the panel (`panel`), a GPUI surface that stays cloaked and shrunk (its buffers let go) until
//!   Win+V, so it shows in a frame or two rather than after a GPUI start.
//!
//! Why its own process: the panel must be warm to open at once, and the history must live with
//! it (pictures are large; passing them between processes on every Win+V would cost more than
//! keeping them here). Clipboard data comes from every program and is parsed here (bitmaps,
//! HTML, file lists), so a fault in that never takes down Alt+Tab, the bar or the launcher; the
//! session restarts this process alone, and only unpinned items not kept on disk are lost.
//!
//! Running the exe again shows the panel (or hides it). `--gpui-preview` opens a stand-alone
//! copy with sample items, to look at: no single instance, no watcher, nothing pasted.

mod draw;
mod history;
mod html;
mod item;
mod layout;
mod panel;
mod paste;
mod pixels;
mod place;
mod read;
mod state;
mod store;
mod summon;
mod watch;
mod write;

use shellman_core::settings::clipboard::ClipboardSettings;
use shellman_gpui::surface::{self, Backdrop, Layer, SurfaceOptions};
use std::sync::Arc;

fn main() {
    shellman_core::timing::init("clipboard");
    let has = |flag: &str| std::env::args().any(|a| a == flag);
    let background = has("--background");
    let preview = has("--gpui-preview");
    let instance = if preview {
        summon::Instance::detached()
    } else {
        match summon::claim(background) {
            summon::Claim::Signalled => return,
            summon::Claim::Resident(instance) => instance,
        }
    };
    let settings = if preview { ClipboardSettings::default() } else { ClipboardSettings::load() };
    let dir = if preview { None } else { store::dir() };
    let shared = Arc::new(state::Shared::new(state::State::new(settings, store::Saver::new(dir.clone()))));
    if preview {
        sample(&shared);
    } else {
        watch::start(shared.clone(), dir);
    }
    let look = shellman_gpui::init_theme();
    let mut slot = Some((instance, shared));
    shellman_core::timing::mark("gpui start");
    shellman_gpui::application().run(move |cx| {
        let Some((instance, shared)) = slot.take() else { return };
        let opts = SurfaceOptions {
            title: "shellman clipboard history",
            // Placed for real on each showing (`summon`); out of sight until then.
            rect: [0, 0, 1, 1],
            layer: Layer::Top,
            // It takes the keyboard while open: its search field is typed into.
            no_activate: false,
            show: false,
            backdrop: Backdrop::Transparent,
        };
        surface::open_surface(
            cx,
            opts,
            move |window, cx, hwnd| panel::Panel::new(window, cx, hwnd, look, shared, instance, background, preview),
            |opened, cx| {
                if opened.is_err() {
                    cx.quit();
                }
            },
        );
    });
}

/// Made-up items for the preview.
fn sample(shared: &state::Shared) {
    use item::Content;
    let mut st = shared.lock();
    let gradient: Vec<u8> = (0..64u32 * 40).flat_map(|i| [(i % 64 * 4) as u8, (i / 64 * 6) as u8, 200, 255]).collect();
    if let Some(img) = pixels::image(&pixels::Rgba { width: 64, height: 40, data: gradient }, None) {
        st.history.add(Content::Image(Arc::new(img)), 1);
    }
    let files = ["C:\\Users\\Sam\\Documents\\Quarterly report.pdf", "C:\\Users\\Sam\\Documents\\Budget.xlsx"];
    st.history.add(Content::Files { paths: files.iter().map(std::path::PathBuf::from).collect(), effect: None }, 2);
    let pinned = st.history.add(Content::Text { text: "sam@example.com".into(), html: None, rtf: None }, 3);
    st.history.set_pinned(pinned, true);
    let long = "Meeting moved to Thursday at 10:30.\nRoom 4B, second floor. Bring the printed agenda and the notes from last week's review.";
    st.history.add(Content::Text { text: long.into(), html: None, rtf: None }, 4);
    st.history.add(Content::Text { text: "cargo test --workspace".into(), html: None, rtf: None }, 5);
}
