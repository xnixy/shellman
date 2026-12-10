#![windows_subsystem = "windows"]
//! Shellman's window switcher: hold Alt and press Tab. Its keyboard hook also turns a lone Win
//! key into the launcher (`winkey`), and Ctrl+Shift+Esc into shellman's Task Manager (`taskkey`).
//!
//! A resident process with one window, out of sight between uses. The keyboard hook (`keys`) runs
//! on its own thread and wakes the UI (GPUI), which runs the switcher (`switcher`) and draws it
//! (`panel`) only while it is open.

mod activate;
mod clipkey;
mod dockkey;
mod keys;
mod notifykey;
mod layout;
mod panel;
mod runkey;
mod searchkey;
mod select;
mod shape;
mod snipkey;
mod switcher;
mod taskkey;
mod taskviewkey;
mod winkey;

use shellman_gpui::surface::{self, Backdrop, Layer, SurfaceOptions};
use std::sync::Arc;
use windows::core::HSTRING;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
use windows::Win32::System::Threading::CreateMutexW;

fn main() {
    // `--gpui-preview`: the panel alone, shown at once over this session's windows, for looking
    // at it. No single-instance claim, no keyboard hook, nothing else changes.
    let preview = std::env::args().skip(1).any(|a| a == "--gpui-preview");
    let instance = std::env::var("SHELLMAN_INSTANCE").ok().filter(|s| !s.is_empty());
    let mut _single = None;
    if !preview {
        shellman_core::timing::init("switcher");
        // One switcher per session: a second would only fight the first for the keys.
        // SHELLMAN_INSTANCE names a test copy, which then has its own mutex (and see `demo`).
        let suffix = instance.as_deref().map(|i| format!("-{i}")).unwrap_or_default();
        let mutex = HSTRING::from(format!("Local\\shellman-switcher{suffix}"));
        _single = unsafe { CreateMutexW(None, false, &mutex) }.ok();
        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            return;
        }
    }
    let mode = if preview {
        switcher::Mode::Preview
    } else if instance.is_some() {
        switcher::Mode::Demo
    } else {
        switcher::Mode::Hooked
    };
    let _ = shellman_gpui::init_theme();
    shellman_core::timing::mark("gpui start");
    shellman_gpui::application().run(move |cx: &mut gpui::App| {
        let opts = SurfaceOptions {
            title: "shellman switcher",
            // Sized and placed on each opening; until then out of sight, one pixel in size.
            rect: [0, 0, 1, 1],
            layer: Layer::Top,
            no_activate: true,
            show: false,
            backdrop: Backdrop::Transparent,
        };
        surface::open_surface(cx, opts, move |window, cx, hwnd| {
            switcher::Switcher::new(window, cx, hwnd, mode)
        }, move |opened, cx| {
            let started = opened.is_ok_and(|handle| {
                handle
                    .update(cx, |view, _, cx| {
                        view.begin(cx, |sink| match mode {
                            // A test copy installs no keyboard hook, which would fight the real
                            // switcher's for Alt+Tab; it opens and closes itself on a timer instead.
                            switcher::Mode::Demo => {
                                demo(sink);
                                true
                            }
                            switcher::Mode::Preview => true,
                            switcher::Mode::Hooked => keys::start(move |key| sink(key)),
                        })
                    })
                    .unwrap_or(false)
            });
            // No window, or Windows refused the keyboard hook.
            if !started {
                cx.quit();
            }
        });
    });
}

/// Stand-in for the keyboard in a test copy: twice, a few seconds apart, as if Alt+Tab were
/// pressed twice and then Esc; after that the process is left idle to be measured.
fn demo(sink: Arc<dyn Fn(keys::Key) + Send + Sync>) {
    // `SHELLMAN_TEST_SUMMON=1`: instead, each signal of the named event
    // `Local\shellman-switcher-summon-<instance>` is Tab pressed twice (the panel shows at once),
    // and Esc a second later; for measuring how fast it opens.
    if std::env::var_os("SHELLMAN_TEST_SUMMON").is_some_and(|v| v == "1") {
        let instance = std::env::var("SHELLMAN_INSTANCE").unwrap_or_default();
        let name = HSTRING::from(format!("Local\\shellman-switcher-summon-{instance}"));
        let Ok(event) = (unsafe { windows::Win32::System::Threading::CreateEventW(None, false, false, &name) }) else {
            return;
        };
        let event = event.0 as isize;
        std::thread::spawn(move || {
            use windows::Win32::System::Threading::{WaitForSingleObject, INFINITE};
            let event = windows::Win32::Foundation::HANDLE(event as *mut _);
            while unsafe { WaitForSingleObject(event, INFINITE) }.0 == 0 {
                shellman_core::timing::mark_mem("summon received");
                sink(keys::Key::Next);
                sink(keys::Key::Next);
                std::thread::sleep(std::time::Duration::from_millis(1000));
                sink(keys::Key::Cancel);
            }
        });
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..2 {
            std::thread::sleep(std::time::Duration::from_secs(4));
            sink(keys::Key::Next);
            std::thread::sleep(std::time::Duration::from_millis(300));
            sink(keys::Key::Next);
            std::thread::sleep(std::time::Duration::from_millis(600));
            sink(keys::Key::Cancel);
        }
    });
}
