#![windows_subsystem = "windows"]
//! Files: a GPUI file manager in the Guesthouse/Glasshouse style. With `--pick <request>` it is
//! instead the file dialog another app asked for (see `pick`).

mod app;
mod args;
mod net;
mod pick;
mod placement;
mod settings;
mod tags;

use gpui::App;
use shellman_gpui::Palette;
use shellman_pick::exit;
use shellman_ui::theme;
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::Arc;

fn main() {
    if shellman_core::warm::asked() {
        return;
    }
    shellman_core::timing::init("files");
    let start = args::parse(std::env::args_os().skip(1));
    let session = match &start {
        args::Start::Pick(path) => match shellman_pick::read_request(path) {
            Ok(req) => Some(pick::Session {
                req,
                path: path.clone(),
                exit: Arc::new(AtomicI32::new(exit::CANCELLED)),
            }),
            Err(_) => std::process::exit(exit::FAILED),
        },
        _ => None,
    };
    let code = session.as_ref().map(|s| s.exit.clone());

    unsafe {
        let _ = windows::Win32::System::Ole::OleInitialize(None);
    }
    let settings = settings::load_settings();
    shellman_core::timing::mark("settings loaded");
    let picking = session.is_some();
    let owner = session.as_ref().map_or(0, |s| s.req.owner);
    let size = if picking { placement::PICK_SIZE } else { placement::DEFAULT_SIZE };
    let z = theme::env::text_scale();
    let (scaled_size, scaled_min) = theme::env::scaled_window(
        [size.0, size.1],
        [placement::MIN_SIZE.0, placement::MIN_SIZE.1],
        z,
        theme::env::work_area_points(),
    );
    let at = if picking { pick_rect(owner) } else { browse_rect(&settings, z) };
    let look = shellman_gpui::init_theme();
    let palette = Palette::current();

    let mut start_slot = Some(start);
    let mut session_slot = session;
    let mut settings_slot = Some(settings);

    shellman_gpui::application().run(move |cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let start = start_slot.take().expect("start args taken");
        let session = session_slot.take();
        let settings = settings_slot.take().expect("settings taken");

        let (win_w, win_h) = match at {
            Some(r) => {
                let s = placement::scale_at(r.left, r.top).max(1.0);
                (r.width() as f32 / s, r.height() as f32 / s)
            }
            None => (scaled_size[0], scaled_size[1]),
        };

        shellman_gpui::window::open_window(
            cx,
            win_w.max(scaled_min[0]),
            win_h.max(scaled_min[1]),
            Some((scaled_min[0], scaled_min[1])),
            true,
            "Files",
            &palette,
            move |window, cx| {
                let view = app::FilesView::new(settings, look, start, session, window, cx);
                let hwnd = shellman_gpui::window::win32_hwnd(window).unwrap_or(0);
                if let Some(r) = at {
                    if hwnd != 0 {
                        placement::move_to(hwnd, r);
                    }
                }
                let entity = cx.entity().clone();
                window.on_window_should_close(cx, move |_, cx| {
                    entity.update(cx, |this, _| this.app.on_close());
                    true
                });
                view
            },
            |opened, cx| {
                opened.expect("open files window");
                cx.activate(true);
            },
        );
    });

    if let Some(code) = code {
        std::process::exit(code.load(Ordering::SeqCst));
    }
}

/// Where a browsing window opens: where it was left, or else centred on the monitor under the
/// pointer.
fn browse_rect(settings: &settings::Settings, text_scale: f32) -> Option<placement::Rect> {
    let (work, scale) = placement::pointer_monitor()?;
    Some(placement::place(
        work,
        scale * text_scale,
        settings.window,
        &placement::work_areas(),
    ))
}

/// Where a picker opens: centred over the asking app's window, on its monitor, or else in the
/// middle of the monitor under the pointer.
fn pick_rect(owner: i64) -> Option<placement::Rect> {
    placement::aware();
    let owner_rect = pick::host::owner_rect(owner);
    let (work, scale) = match owner_rect {
        Some(r) => placement::monitor_of(r)?,
        None => placement::pointer_monitor()?,
    };
    let size = (
        (placement::PICK_SIZE.0 * scale) as i32,
        (placement::PICK_SIZE.1 * scale) as i32,
    );
    Some(placement::centre_over(owner_rect, work, size))
}
