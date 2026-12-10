#![windows_subsystem = "windows"]
//! Shellman's shelf: what sits on the wallpaper, and the wallpaper's right-click menu.
//!
//! The shelf is one slim island of glass on an edge of each monitor (or the primary only, as
//! Settings › Desktop says): a drop zone, then a stack per folder (Desktop, Downloads, Recent)
//! that fans open on click. The widgets (Today, Now playing) sit top right (`widgets`). All of
//! it lives at desktop level, above the wallpaper and below every window. The right-click menu
//! is asked for by the desktop process (see `shellman_core::desktop_menu`) and shown here, on
//! any monitor.
//!
//! Its own process, apart from the desktop's: the desktop process stays plain Win32 (it carries
//! Windows' modern-app host and must not fall over), while this one loads GPUI, the GPU and the
//! shell's thumbnail and drag-and-drop handlers, any of which can crash; the session restarts it.
//!
//! `--menu x y` opens the menu at a point as it starts (the desktop starts it so when none runs);
//! `--arrange` starts in arrange mode (Edit desktop…), for tests. `--gpui-preview` opens the
//! shelf and the widgets on top of everything with sample folders, for looking at them while
//! the real shelf runs: no single instance, no hooks, nothing the shell shares (add `--fan` to
//! open the Downloads stack, `--arrange` for arrange mode, `--menu x y` for the menu).

mod actions;
mod app;
mod arrange;
mod cards;
mod displays;
mod drag_image;
mod draw;
mod drop;
mod folders;
mod geom;
mod geometry;
mod log;
mod look;
mod menu;
mod stacks;
mod test_monitor;
mod text;
mod thumbs;
mod ui;
mod views;
mod wallpaper;
mod widgets;
mod window;

use folders::Folders;
use gpui::AppContext;
use shellman_core::settings::desktop::Stack;
use windows::core::HSTRING;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::FindWindowW;

/// Sample folders for `--gpui-preview`, under the temp folder: a few files in each stack, a
/// picture among them for a thumbnail.
fn sample_folders() -> Folders {
    let root = std::env::temp_dir().join("shellman-shelf-preview");
    let f = Folders::under(&root);
    let write = |dir: &Option<std::path::PathBuf>, name: &str, bytes: &[u8]| {
        if let Some(d) = dir {
            let p = d.join(name);
            if !p.exists() {
                let _ = std::fs::write(p, bytes);
            }
        }
    };
    write(&f.desktop, "Notes.txt", b"Shelf preview notes\r\n");
    write(&f.desktop, "Plan.md", b"# Plan\r\n");
    write(&f.desktop, "Sunset.bmp", &sample_bmp());
    write(&f.downloads, "Report 2026.pdf", b"%PDF-1.4\n%%EOF\n");
    write(&f.downloads, "Photo.bmp", &sample_bmp());
    write(&f.downloads, "setup.zip", b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
    write(&f.downloads, "Song.txt", b"la la\r\n");
    if let Some(d) = &f.downloads {
        let _ = std::fs::create_dir_all(d.join("Project files"));
    }
    write(&f.recent, "Notes.txt", b"");
    f
}

/// A small 24-bit picture with a warm gradient, as a BMP file.
fn sample_bmp() -> Vec<u8> {
    let (w, h) = (160u32, 120u32);
    let row = (w * 3).div_ceil(4) * 4;
    let size = 54 + row * h;
    let mut b = Vec::with_capacity(size as usize);
    b.extend_from_slice(b"BM");
    b.extend_from_slice(&size.to_le_bytes());
    b.extend_from_slice(&0u32.to_le_bytes());
    b.extend_from_slice(&54u32.to_le_bytes());
    b.extend_from_slice(&40u32.to_le_bytes());
    b.extend_from_slice(&(w as i32).to_le_bytes());
    b.extend_from_slice(&(h as i32).to_le_bytes());
    b.extend_from_slice(&1u16.to_le_bytes());
    b.extend_from_slice(&24u16.to_le_bytes());
    b.extend_from_slice(&[0u8; 24]);
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            // Bottom row first: deep blue below, orange above.
            let r = (255.0 * (0.3 + 0.7 * fy)) as u8;
            let g = (90.0 + 100.0 * fy * (1.0 - fx * 0.5)) as u8;
            let bl = (160.0 * (1.0 - fy)) as u8;
            b.extend_from_slice(&[bl, g, r]);
        }
        b.resize(b.len() + (row - w * 3) as usize, 0);
    }
    b
}

fn main() {
    shellman_core::timing::init("shelf");
    let args: Vec<String> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let menu_at = shellman_core::desktop_menu::parse_args(&args);
    let arrange = has("--arrange");
    let preview = has("--gpui-preview");
    if preview {
        log::for_preview();
    }
    // One shelf per session (per `SHELLMAN_INSTANCE` for a test copy). A second start with
    // `--menu` hands the request to the running one. A preview claims nothing.
    let _single = if preview {
        None
    } else {
        let name = match std::env::var("SHELLMAN_INSTANCE").ok().filter(|i| !i.is_empty()) {
            Some(i) => format!("Local\\shellman-shelf-{i}"),
            None => "Local\\shellman-shelf".into(),
        };
        let single = unsafe { CreateMutexW(None, false, &HSTRING::from(name)) };
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            if let Some((x, y)) = menu_at {
                if unsafe { FindWindowW(None, &HSTRING::from(shellman_core::desktop_menu::shelf_title())) }.is_ok() {
                    shellman_core::desktop_menu::request(x, y);
                }
            }
            return;
        }
        Some(single)
    };
    let folders = if preview { sample_folders() } else { Folders::resolve() };
    let fan = (preview && has("--fan")).then_some(Stack::Downloads);
    shellman_gpui::application().with_assets(widgets::icons::Assets).run(move |cx| {
        shellman_gpui::surface::init_later(cx);
        look::current();
        if let Some(at) = menu_at {
            window::ask_menu(at);
        }
        let shelf = cx.new(|cx| {
            let mut shelf = app::Shelf::new(cx, preview, arrange, folders);
            shelf.fan_at_start = fan;
            shelf
        });
        shelf.update(cx, |s, cx| s.start(cx));
    });
}
