//! About: version, release updates, release notes, and Windows' modern apps host.

use super::winlink;
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::app_host;
use shellman_update_core::state::{self as update, Outcome};

#[derive(Default)]
pub struct AboutView {
    pub child: Option<std::process::Child>,
    pub error: Option<String>,
    pub seen: Option<Outcome>,
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;

    if let Some(c) = st.about.child.as_mut() {
        if let Ok(Some(_)) = c.try_wait() {
            st.about.child = None;
        }
    }

    let state = update::State::load();
    let outcome = state.outcome;
    if st.about.seen != Some(outcome) && outcome != Outcome::Working {
        st.about.seen = Some(outcome);
        if outcome == Outcome::Failed && !state.detail.is_empty() {
            st.about.error = Some(state.detail.clone());
        }
    }

    let host_running = app_host::modern_apps_reachable();
    let running_line = match app_host::running_since() {
        Some(Some(at)) => {
            let secs = at.elapsed().map(|d| d.as_secs()).unwrap_or(0);
            format!("Running ({} ago).", ago(secs))
        }
        Some(None) => "Running now.".to_owned(),
        None if host_running => "Running.".to_owned(),
        None => "Starts on demand.".to_owned(),
    };

    let info_rows = vec![
        page::row("shellman", shellman_buildinfo::STAMP, div(), &p).into_any_element(),
        page::row("Windows' host for modern apps", &running_line, div(), &p).into_any_element(),
    ];

    let auto = st.shell.auto_update;
    let status_detail = if let Some(err) = &st.about.error {
        err.clone()
    } else if helper_running() || outcome == Outcome::Working {
        if state.phase.is_empty() {
            "Checking for updates...".to_owned()
        } else {
            format!("Updating: {}...", state.phase)
        }
    } else {
        let now = update::now();
        let when = if state.last_check > 0 {
            ago(now.saturating_sub(state.last_check))
        } else {
            "never".to_owned()
        };
        match outcome {
            Outcome::Never => "Not checked yet.".to_owned(),
            Outcome::Working => "Checking...".to_owned(),
            Outcome::UpToDate => format!("Up to date (checked {when})."),
            Outcome::Installed => format!("Installed {} (checked {when}). Restart to apply everywhere.", state.version),
            Outcome::Available => format!("{} is available (checked {when}).", state.version),
            Outcome::Held => format!("{} ready, waiting: {}", state.version, state.detail),
            Outcome::Failed => format!("Last check failed ({when}): {}", state.detail),
            Outcome::NotInstalled => "Not installed by setup; automatic updates do not run.".to_owned(),
        }
    };

    let busy = st.about.child.is_some() || helper_running();
    let notes_url = if state.page.starts_with("https://") {
        state.page.clone()
    } else {
        shellman_update_core::RELEASES_PAGE.to_string()
    };

    let update_rows = vec![
        page::row(
            "Check for updates automatically",
            "Checks silently and installs new releases.",
            page::toggle("about-auto-update", auto, false, &p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.shell.auto_update = on;
                        this.st.save_shell();
                        cx.notify();
                    });
                }
            }),
            &p,
        )
        .into_any_element(),
        page::row(
            "Check now",
            &status_detail,
            page::action_button(
                "about-check-now",
                if busy { "Checking..." } else { "Check now" },
                false,
                false,
                !busy,
                &p,
                {
                    let v = view.clone();
                    move |_, cx| {
                        v.update(cx, |this, cx| {
                            match start_check() {
                                Ok(child) => {
                                    this.st.about.child = Some(child);
                                    this.st.about.error = None;
                                    this.st.about.seen = None;
                                }
                                Err(e) => this.st.about.error = Some(e),
                            }
                            cx.notify();
                        });
                    }
                },
            ),
            &p,
        )
        .into_any_element(),
        page::row(
            "Release notes",
            "What changed in each release.",
            page::action_button(
                "about-release-notes",
                "Open release notes",
                false,
                false,
                true,
                &p,
                move |_, _| open_link(notes_url.clone()),
            ),
            &p,
        )
        .into_any_element(),
        winlink::windows_apps_choice(st, view.clone()),
    ];

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("About", info_rows, &p))
        .child(page::group("Updates", update_rows, &p))
        .into_any_element()
}

fn start_check() -> Result<std::process::Child, String> {
    let helper = std::env::current_exe()
        .map_err(|e| e.to_string())?
        .with_file_name("shellman-update.exe");
    if !helper.is_file() {
        return Err("shellman-update.exe is not next to Settings, so it cannot check.".into());
    }
    std::process::Command::new(&helper)
        .arg("--now")
        .spawn()
        .map_err(|e| format!("Could not start the check: {e}"))
}

fn helper_running() -> bool {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
    match unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(update::mutex_name())) } {
        Ok(h) => {
            unsafe {
                let _ = CloseHandle(h);
            }
            true
        }
        Err(_) => false,
    }
}

fn ago(secs: u64) -> String {
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86_399 => format!("{} h ago", secs / 3600),
        _ => format!("{} days ago", secs / 86_400),
    }
}

fn open_link(link: String) {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(link), None, None, SW_SHOWNORMAL);
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn ages_read_plainly() {
        assert_eq!(super::ago(5), "just now");
        assert_eq!(super::ago(125), "2 min ago");
        assert_eq!(super::ago(7200), "2 h ago");
        assert_eq!(super::ago(3 * 86_400), "3 days ago");
    }
}
