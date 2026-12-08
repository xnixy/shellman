//! "Open in Windows Settings": for what Windows only changes in its own Settings, a row shows the
//! value and a button opens Windows' Settings on that page (an `ms-settings:` link). Windows'
//! Settings needs the host for modern apps; when it is not running, the first click asks for it
//! (`app_host::want_now`, for the rest of this sign-in) and opens the page once it is up.

use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{AnyElement, Context, Entity, IntoElement, Window};
use shellman_gpui::theme::Palette;

/// Open a link (`ms-settings:`, `windowsdefender:`) from a thread of its own (ShellExecute may
/// take a moment). Windows' Settings needs the host for modern apps: when it is not running, it is
/// asked for first (for the rest of this sign-in) and the link opens once it is up.
pub fn open_link(link: String) {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    std::thread::spawn(move || {
        if !shellman_core::app_host::want_now(std::time::Duration::from_secs(20)) {
            return;
        }
        // SAFETY: COM initialised on this thread first; the strings outlive the call.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            ShellExecuteW(None, &HSTRING::from("open"), &HSTRING::from(link), None, None, SW_SHOWNORMAL);
        }
    });
}

/// Whether Windows' Settings can be opened: it can now, or its host can be started on demand.
/// `SHELLMAN_PRETEND_HOST=on|off` shows the page as it is with or without it, without changing
/// anything (for screenshots).
pub fn host() -> bool {
    match std::env::var("SHELLMAN_PRETEND_HOST").as_deref() {
        Ok("on") => true,
        Ok("off") => false,
        _ => shellman_core::app_host::modern_apps_reachable(),
    }
}

/// Button that opens `uri` when clicked (starts Windows' Settings host on demand if needed).
pub fn button(
    id: impl Into<gpui::ElementId>,
    uri: &str,
    _host: bool,
    label: &str,
    p: &Palette,
) -> AnyElement {
    let uri = uri.to_owned();
    page::action_button(id, label, false, false, true, p, move |_, _| {
        open_link(uri.clone());
    })
}

/// A read-only setting: title + Windows' current value on the left, button on the right.
pub fn row(
    id: impl Into<gpui::ElementId>,
    title: &str,
    value: &str,
    uri: &str,
    host: bool,
    p: &Palette,
) -> AnyElement {
    page::row(
        title,
        value,
        button(id, uri, host, "Open in Windows Settings", p),
        p,
    )
    .into_any_element()
}

/// Without the host (only when "Never" is chosen): group saying why buttons wait, with the choice.
pub fn host_group(
    st: &State,
    view: Entity<SettingsView>,
    host: bool,
) -> Option<AnyElement> {
    if host {
        return None;
    }
    let p = &st.palette;
    let rows = vec![
        page::muted_row(
            "Some of these settings change only in Windows' own Settings, which needs its host to open.",
            p,
        ),
        windows_apps_choice(st, view),
    ];
    Some(page::group("Windows Settings", rows, p).into_any_element())
}

/// When Windows' host for Settings, Calculator and the Store runs: three choices and live status.
pub fn windows_apps_choice(st: &State, view: Entity<SettingsView>) -> AnyElement {
    use shellman_core::settings::shell::WindowsApps;
    let p = &st.palette;
    let options = [
        (WindowsApps::WhenNeeded, "When needed"),
        (WindowsApps::Always, "Always"),
        (WindowsApps::Never, "Never"),
    ];
    let choice = st.shell.windows_apps();
    let what = match choice {
        WindowsApps::WhenNeeded => "Starts the first time you open one of them, until you sign out.",
        WindowsApps::Always => "Starts at every sign-in, so they open at once.",
        WindowsApps::Never => "Does not start: those apps and Windows Settings links do not open.",
    };
    let now = match shellman_core::app_host::running_since() {
        Some(Some(at)) => format!("Running since {} (started when one of them was opened).", local_hm(at)),
        Some(None) => "Running now.".to_owned(),
        None if choice == WindowsApps::Never => "Not running.".to_owned(),
        None => "Not running now.".to_owned(),
    };
    page::row(
        "Windows' host for these apps",
        &format!("{what} {now}"),
        page::segmented("win-apps-host", choice, &options, p, move |val, _, cx| {
            view.update(cx, |this, cx| {
                this.st.shell.set_windows_apps(val);
                this.st.save_shell();
                cx.notify();
            });
        }),
        p,
    )
    .into_any_element()
}

/// A time today as "22:31", in the local time zone.
fn local_hm(t: std::time::SystemTime) -> String {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let Ok(d) = t.duration_since(std::time::SystemTime::UNIX_EPOCH) else {
        return "?".into();
    };
    let ticks = (d.as_secs() + 11_644_473_600) * 10_000_000;
    let ft = FILETIME {
        dwLowDateTime: ticks as u32,
        dwHighDateTime: (ticks >> 32) as u32,
    };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: plain conversions between stack structs.
    let ok = unsafe {
        FileTimeToSystemTime(&ft, &mut utc).is_ok()
            && SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_ok()
    };
    if ok {
        format!("{:02}:{:02}", local.wHour, local.wMinute)
    } else {
        "?".into()
    }
}

/// A switch row that may be locked (policy or Windows decision): dimmed when locked.
pub fn setting(
    id: impl Into<gpui::ElementId>,
    title: &str,
    detail: &str,
    on: bool,
    locked: Option<&str>,
    p: &Palette,
    on_toggle: impl Fn(bool, &mut Window, &mut gpui::App) + 'static,
) -> AnyElement {
    let detail = locked.unwrap_or(detail);
    page::row(
        title,
        detail,
        page::toggle(id, on, locked.is_some(), p, on_toggle),
        p,
    )
    .into_any_element()
}

#[allow(dead_code)]
pub fn _keep_cx_import(_: &mut Context<SettingsView>) {}
