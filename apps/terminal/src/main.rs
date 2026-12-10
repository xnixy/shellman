#![windows_subsystem = "windows"]
//! Terminal: shells in tabs, in a GPUI Guesthouse/Glasshouse window.
//!
//! Command-line options (`-d`, `-p`, `-e`/`--`, `--hold`) live in `cli.rs`; a second start can
//! hand its tab to the open window (`instance.rs`); `-Embedding` is COM starting it to show a
//! console Windows hands over (`defterm`).

mod app;
mod cli;
mod clip;
mod config;
mod conpty;
mod defterm;
mod emoji;
mod geom;
mod instance;
mod keys;
mod local;
mod mouse;
mod osc;
mod palette;
mod profiles;
mod pty;
mod render;
mod select;
mod session;
mod snapshot;
mod splits;
mod stats;
mod tabs;

use shellman_gpui::{init_theme, Palette};

fn main() {
    if shellman_core::warm::asked() {
        return;
    }
    shellman_core::timing::init("terminal");
    let line = command_line().unwrap_or_default();
    let mut launch = match cli::parse(&line) {
        Ok(cli::Mode::Window(l)) => l,
        Ok(cli::Mode::Embedding) => {
            embedding();
            return;
        }
        Ok(cli::Mode::RegisterDefault) => {
            attach_console();
            std::process::exit(defterm::register());
        }
        Ok(cli::Mode::UnregisterDefault) => {
            attach_console();
            std::process::exit(defterm::unregister());
        }
        Err(e) => {
            attach_console();
            eprintln!("shellman-terminal: {e}\n{}", cli::USAGE);
            std::process::exit(2);
        }
    };
    if launch.dir.is_none() {
        launch.dir = app::start_dir();
    }
    if config::Config::load().new_instance == config::NewInstance::Tab
        && instance::hand_over(&launch)
    {
        return;
    }
    run_window(launch, None);
}

/// COM started this for a console handoff: take it, then show it (or, for a console started
/// hidden, run it with no window until its program ends).
fn embedding() {
    let rx = match defterm::server::serve() {
        Ok(rx) => rx,
        Err(e) => {
            eprintln!("shellman-terminal: {e}");
            std::process::exit(1);
        }
    };
    let Ok(arrived) = rx.recv_timeout(std::time::Duration::from_secs(30)) else {
        std::process::exit(0);
    };
    if arrived.hidden() {
        app::run_hidden(arrived);
        std::process::exit(0);
    }
    run_window(cli::Launch::default(), Some(arrived));
}

/// Make `println!` reach the console this was started from.
fn attach_console() {
    use windows::core::w;
    use windows::Win32::Foundation::GENERIC_WRITE;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::Console::{
        AttachConsole, GetStdHandle, SetStdHandle, ATTACH_PARENT_PROCESS, STD_ERROR_HANDLE,
        STD_OUTPUT_HANDLE,
    };
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        let has_out =
            GetStdHandle(STD_OUTPUT_HANDLE).is_ok_and(|h| !h.is_invalid() && !h.0.is_null());
        if !has_out {
            if let Ok(con) = CreateFileW(
                w!("CONOUT$"),
                GENERIC_WRITE.0,
                FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            ) {
                let _ = SetStdHandle(STD_OUTPUT_HANDLE, con);
                let _ = SetStdHandle(STD_ERROR_HANDLE, con);
            }
        }
    }
}

fn run_window(launch: cli::Launch, handoff: Option<defterm::server::Arrived>) {
    let _appearance = init_theme();
    let palette = Palette::current();
    let position = handoff.as_ref().and_then(|a| a.position);
    let mut launch_cell = Some(launch);
    let mut handoff_cell = handoff;

    shellman_gpui::application().run(move |cx| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        let launch = launch_cell.take().unwrap_or_default();
        let handoff = handoff_cell.take();
        shellman_gpui::window::open_window(
            cx,
            960.0,
            600.0,
            Some((420.0, 260.0)),
            true,
            "Terminal",
            &palette,
            move |window, cx| {
                if let (Some((x, y)), Some(hwnd)) =
                    (position, shellman_gpui::window::win32_hwnd(window))
                {
                    use windows::Win32::Foundation::HWND;
                    use windows::Win32::UI::WindowsAndMessaging::{
                        SetWindowPos, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER,
                    };
                    unsafe {
                        let _ = SetWindowPos(
                            HWND(hwnd as _),
                            None,
                            x,
                            y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                    }
                }
                match app::TerminalView::new(launch, handoff, window, cx) {
                    Ok(view) => view,
                    Err(e) => {
                        eprintln!("shellman-terminal: {e}");
                        std::process::exit(1);
                    }
                }
            },
            |opened, _| {
                if let Err(err) = opened {
                    eprintln!("shellman-terminal: {err}");
                    std::process::exit(1);
                }
            },
        );
    });
}

/// Everything after the exe on the command line, as it was typed.
fn command_line() -> Option<String> {
    use windows::Win32::System::Environment::GetCommandLineW;
    use windows::Win32::UI::Shell::PathGetArgsW;
    let rest = unsafe { PathGetArgsW(GetCommandLineW()).to_string().ok()? };
    let rest = rest.trim();
    (!rest.is_empty()).then(|| rest.to_owned())
}
