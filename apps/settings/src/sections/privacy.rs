//! Privacy & security: Windows Security, privacy switches, search permissions, and per-app
//! permissions disclosure.

use super::live::Live;
use super::winlink;
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, px, AnyElement, Context, Entity, IntoElement, ParentElement, StatefulInteractiveElement, Styled, Window};
use shellman_core::registry::Real;
use shellman_core::system::privacy::{self as p, Consent, Permission, SafeSearch, Snapshot};
use shellman_gpui::theme::Palette;
use shellman_ui::theme::glyph;
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

#[derive(Clone, Default)]
pub struct Data {
    snap: Snapshot,
    names: HashMap<String, String>,
}

pub enum Job {
    Toggle(&'static str, bool),
    SafeSearch(SafeSearch),
}

#[derive(Default)]
pub struct PrivacyView {
    live: Live<Data, Job>,
    open: Option<&'static str>,
}

impl PrivacyView {
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    pub fn poll(&mut self) -> bool {
        let changed = self.live.poll();
        self.live.refresh_every(Duration::from_secs(5));
        changed
    }
}

fn reader() -> Box<dyn FnMut() -> Data + Send> {
    let mut names: HashMap<String, String> = HashMap::new();
    Box::new(move || {
        let snap = p::read(&Real);
        let missing: Vec<String> = snap
            .permissions
            .iter()
            .flat_map(|perm| perm.apps.iter().map(|a| a.family.clone()))
            .filter(|f| !names.contains_key(f))
            .collect();
        if !missing.is_empty() {
            let found = p::package_names(&missing);
            for f in missing {
                let name = found.get(&f).cloned().unwrap_or_else(|| p::family_label(&f));
                names.insert(f, name);
            }
        }
        Data {
            snap,
            names: names.clone(),
        }
    })
}

fn run(job: Job) -> Result<(), String> {
    match job {
        Job::Toggle(id, on) => p::write_toggle(&Real, p::find_toggle(id).ok_or("unknown switch")?, on),
        Job::SafeSearch(s) => p::write_safe_search(&Real, s),
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let pal = st.palette;
    st.privacy.live.start(reader(), Box::new(run));
    st.privacy.poll();

    let Some(d) = st.privacy.live.shown.clone() else {
        return page::group(
            "",
            vec![page::muted_row("Reading Windows' privacy settings...", &pal)],
            &pal,
        )
        .into_any_element();
    };

    let host = winlink::host();
    let mut col = div().w_full().flex().flex_col();
    if let Some(hg) = winlink::host_group(st, view.clone(), host) {
        col = col.child(hg);
    }
    if let Some(n) = &st.privacy.live.notice {
        col = col.child(page::group("", vec![page::muted_row(n, &pal)], &pal));
    }

    let sec_rows = vec![
        page::row(
            "Windows Security",
            "Virus and threat protection, the firewall and device security are kept by the Windows Security app.",
            winlink::button("priv-defender", "windowsdefender:", host, "Open Windows Security", &pal),
            &pal,
        )
        .into_any_element(),
        winlink::row("priv-find-device", "Find my device", "", "ms-settings:findmydevice", host, &pal),
        winlink::row("priv-devs", "For developers", "", "ms-settings:developers", host, &pal),
    ];

    let mut gen_rows = toggle_rows("gen", &d.snap, p::GENERAL, &pal, view.clone());
    gen_rows.push(winlink::row(
        "priv-gen-link",
        "More general settings",
        "",
        "ms-settings:privacy-general",
        host,
        &pal,
    ));

    let speech = if d.snap.managed.online_speech { "On" } else { "Off" };
    let speech_rows = vec![
        winlink::row(
            "priv-speech",
            "Online speech recognition",
            speech,
            "ms-settings:privacy-speech",
            host,
            &pal,
        ),
        winlink::row(
            "priv-typing",
            "Inking and typing personalisation",
            "",
            "ms-settings:privacy-speechtyping",
            host,
            &pal,
        ),
    ];

    let m = &d.snap.managed;
    let diag = match &m.diagnostics {
        Some((v, true)) => format!("{v}, set by your organisation"),
        Some((v, false)) => v.clone(),
        None => "Windows did not say".to_owned(),
    };
    let fb = if m.feedback.1 {
        format!("{}, set by your organisation", m.feedback.0)
    } else {
        m.feedback.0.clone()
    };
    let diag_rows = vec![
        winlink::row("priv-diag", "Diagnostic data", &diag, "ms-settings:privacy-feedback", host, &pal),
        winlink::row("priv-fb", "Feedback frequency", &fb, "ms-settings:privacy-feedback", host, &pal),
    ];

    let act_val = match d.snap.managed.activity_policy {
        Some(false) => "Off, set by your organisation",
        _ => "Kept as Windows' Settings says",
    };
    let act_rows = vec![winlink::row(
        "priv-activity",
        "Store my activity history on this device",
        act_val,
        "ms-settings:privacy-activityhistory",
        host,
        &pal,
    )];

    let mut search_rows: Vec<AnyElement> = Vec::new();
    if let Some(ss) = d.snap.safe_search {
        let opts = SafeSearch::ALL.map(|s| (s, s.label()));
        let v_ss = view.clone();
        search_rows.push(
            page::row(
                "SafeSearch for web results",
                "",
                page::segmented("priv-safesearch", ss, &opts, &pal, move |next, _, cx| {
                    v_ss.update(cx, |this, cx| {
                        this.st.privacy.live.change(Job::SafeSearch(next), move |mut d| {
                            d.snap.safe_search = Some(next);
                            d
                        });
                        cx.notify();
                    });
                }),
                &pal,
            )
            .into_any_element(),
        );
    }
    search_rows.extend(toggle_rows("search", &d.snap, p::SEARCH_TOGGLES, &pal, view.clone()));
    search_rows.push(winlink::row(
        "priv-search-hist",
        "Clear this device's search history",
        "",
        "ms-settings:search-permissions",
        host,
        &pal,
    ));

    let mut perm_rows: Vec<AnyElement> = vec![page::muted_row(
        "Windows keeps these itself and takes changes only in its own Settings. Open one to see which apps have it.",
        &pal,
    )];
    let open_key = st.privacy.open;
    for (idx, perm) in d.snap.permissions.iter().enumerate() {
        let is_open = open_key == Some(perm.cap.key);
        let key = perm.cap.key;
        let chevron = if is_open { '\u{E70E}' } else { '\u{E70D}' };
        let v_tog = view.clone();
        let line = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(div().text_size(px(13.5)).text_color(pal.text).child(perm.cap.name))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().text_size(px(12.5)).text_color(pal.muted).child(perm.summary()))
                    .child(page::icon_glyph(chevron, 11.0, pal.muted)),
            );

        perm_rows.push(
            page::item(("priv-perm", idx), is_open, line, &pal)
                .on_click(move |_, _, cx| {
                    v_tog.update(cx, |this, cx| {
                        this.st.privacy.open = if is_open { None } else { Some(key) };
                        cx.notify();
                    });
                })
                .into_any_element(),
        );

        if is_open {
            perm_rows.push(permission_details(perm, &d.names, host, idx, &pal));
        }
    }

    col.child(page::group("Security", sec_rows, &pal))
        .child(page::group("General", gen_rows, &pal))
        .child(page::group("Speech, inking and typing", speech_rows, &pal))
        .child(page::group("Diagnostics and feedback", diag_rows, &pal))
        .child(page::group("Activity history", act_rows, &pal))
        .child(page::group("Search permissions", search_rows, &pal))
        .child(page::group("App permissions", perm_rows, &pal))
        .into_any_element()
}

fn toggle_rows(
    tag: &'static str,
    snap: &Snapshot,
    list: &'static [p::Toggle],
    pal: &Palette,
    view: Entity<SettingsView>,
) -> Vec<AnyElement> {
    let mut out = Vec::with_capacity(list.len());
    for (idx, t) in list.iter().enumerate() {
        let (on, locked) = snap.toggle(t.id).unwrap_or((t.default_on, false));
        let lock = locked.then_some("Set by your organisation.");
        let id = t.id;
        let v = view.clone();
        out.push(winlink::setting(
            gpui::SharedString::from(format!("priv-tog-{tag}-{idx}")),
            t.title,
            t.detail,
            on,
            lock,
            pal,
            move |next_on, _, cx| {
                v.update(cx, |this, cx| {
                    this.st.privacy.live.change(Job::Toggle(id, next_on), move |mut d| {
                        if let Some(e) = d.snap.toggles.iter_mut().find(|e| e.0 == id) {
                            e.1 = next_on;
                        }
                        d
                    });
                    cx.notify();
                });
            },
        ));
    }
    out
}

fn consent_label(perm: &Permission, a: &p::AppConsent) -> &'static str {
    if perm.app_allowed(a) {
        "Allowed"
    } else if a.consent == Consent::Prompt && perm.apps_allowed() {
        "Asks first"
    } else {
        "Not allowed"
    }
}

fn permission_details(
    perm: &Permission,
    names: &HashMap<String, String>,
    host: bool,
    idx: usize,
    pal: &Palette,
) -> AnyElement {
    let state_str = |on: bool| if on { "On" } else { "Off" };
    let kv = |k: String, v: String| {
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(div().text_size(px(12.5)).text_color(pal.text).child(k))
            .child(div().text_size(px(12.5)).text_color(pal.muted).child(v))
    };

    let mut inner = div()
        .ml(px(14.))
        .my(px(4.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(pal.surface0)
        .border_1()
        .border_color(pal.border)
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(kv("On this device".to_owned(), state_str(perm.device).to_owned()))
        .child(kv(
            format!("Let apps use your {}", perm.cap.name.to_lowercase()),
            state_str(perm.user).to_owned(),
        ));

    if let Some(desk) = perm.desktop {
        inner = inner.child(kv("Let desktop apps use it".to_owned(), state_str(desk).to_owned()));
    }

    if !perm.apps.is_empty() {
        inner = inner.child(
            div()
                .pt(px(4.))
                .text_size(px(12.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(pal.subtext)
                .child("Store apps"),
        );
        for a in &perm.apps {
            let name = names
                .get(&a.family)
                .cloned()
                .unwrap_or_else(|| p::family_label(&a.family));
            inner = inner.child(kv(name, consent_label(perm, a).to_owned()));
        }
    }

    if !perm.desktop_apps.is_empty() {
        inner = inner.child(
            div()
                .pt(px(4.))
                .text_size(px(12.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(pal.subtext)
                .child("Desktop apps that used it"),
        );
        for d in &perm.desktop_apps {
            let file = Path::new(&d.path)
                .file_name()
                .map_or(d.path.clone(), |f| f.to_string_lossy().into_owned());
            let when = d
                .last_used
                .and_then(p::filetime_date)
                .map_or_else(String::new, |w| format!("Last used {w}"));
            inner = inner.child(kv(file, when));
        }
    }

    inner = inner.child(
        div().pt(px(4.)).flex().child(winlink::button(
            ("priv-perm-open", idx),
            perm.cap.uri,
            host,
            "Open in Windows Settings",
            pal,
        )),
    );

    let _ = glyph::CHECK;
    inner.into_any_element()
}
