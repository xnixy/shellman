//! Firefox (Appearance): Glasshouse look for Firefox (tabs and toolbars tinted through the
//! window, vertical tabs supported, no forced islands). Installs and removes via
//! `shellman_core::firefox`.

use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, px, AnyElement, Context, Entity, IntoElement, ParentElement, Styled};
use shellman_core::firefox::detect::{self, Install, Profiles};
use shellman_core::firefox::look::{self, Status};
use shellman_core::firefox::{actions, Source};
use shellman_core::registry::Real;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};

struct Reading {
    source: Option<Source>,
    installs: Vec<Install>,
    profiles: Profiles,
}

#[derive(Default)]
pub struct FirefoxView {
    reading: Option<Reading>,
    statuses: Vec<Status>,
    install_idx: usize,
    profile_idx: usize,
    scripts: bool,
    busy: bool,
    rx_read: Option<Receiver<Reading>>,
    rx_done: Option<Receiver<Result<String, String>>>,
    note: Option<(bool, String)>,
}

impl FirefoxView {
    fn start(&mut self) {
        if self.reading.is_none() && self.rx_read.is_none() {
            self.refresh();
        }
    }

    fn refresh(&mut self) {
        let (tx, rx) = channel();
        self.rx_read = Some(rx);
        std::thread::spawn(move || {
            let source = Source::find();
            let installs = detect::installs(&Real);
            let profiles = Profiles::read();
            let _ = tx.send(Reading {
                source,
                installs,
                profiles,
            });
        });
    }

    fn recompute_statuses(&mut self) {
        let Some(r) = &self.reading else { return };
        let src = r.source.as_ref();
        self.statuses = r
            .profiles
            .list
            .iter()
            .map(|p| look::status(&p.path, src))
            .collect();
        if !r.installs.is_empty() && self.install_idx >= r.installs.len() {
            self.install_idx = 0;
        }
        if let Some(inst) = r.installs.get(self.install_idx) {
            if let Some(def) = r.profiles.default_for(inst) {
                if let Some(pos) = r.profiles.list.iter().position(|p| p.path == def) {
                    self.profile_idx = pos;
                }
            }
        }
        if let Some(Status::Installed { scripts } | Status::Outdated { scripts }) =
            self.statuses.get(self.profile_idx)
        {
            self.scripts = *scripts;
        }
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(rx) = &self.rx_read {
            if let Ok(r) = rx.try_recv() {
                self.reading = Some(r);
                self.rx_read = None;
                self.recompute_statuses();
                changed = true;
            }
        }
        if let Some(rx) = &self.rx_done {
            if let Ok(res) = rx.try_recv() {
                self.busy = false;
                self.rx_done = None;
                match res {
                    Ok(msg) => self.note = Some((true, msg)),
                    Err(e) => self.note = Some((false, e)),
                }
                self.refresh();
                changed = true;
            }
        }
        changed
    }

    fn run_apply(&mut self, profile: PathBuf, src: Source, scripts_for: Option<Install>) {
        let Some(r) = &self.reading else { return };
        let profiles = r.profiles.clone();
        let installs = r.installs.clone();
        self.busy = true;
        self.note = None;
        let (tx, rx) = channel();
        self.rx_done = Some(rx);
        std::thread::spawn(move || {
            let res = actions::apply(&profile, &src, scripts_for.as_ref(), &profiles, &installs, None);
            let _ = tx.send(res);
        });
    }

    fn run_remove(&mut self, profile: PathBuf) {
        let Some(r) = &self.reading else { return };
        let profiles = r.profiles.clone();
        let installs = r.installs.clone();
        self.busy = true;
        self.note = None;
        let (tx, rx) = channel();
        self.rx_done = Some(rx);
        std::thread::spawn(move || {
            let res = actions::remove(&profile, &profiles, &installs, None);
            let _ = tx.send(res);
        });
    }
}

pub fn group(
    st: &mut State,
    view: Entity<SettingsView>,
    _cx: &mut Context<SettingsView>,
) -> gpui::Div {
    let p = st.palette;
    st.firefox.start();
    st.firefox.poll();

    let Some(r) = &st.firefox.reading else {
        return page::group(
            "Firefox",
            vec![page::muted_row("Looking for Firefox...", &p)],
            &p,
        );
    };

    if r.profiles.list.is_empty() {
        return page::group(
            "Firefox",
            vec![page::muted_row(
                "No Firefox profile found. Start Firefox once to create one.",
                &p,
            )],
            &p,
        );
    }

    let prof = &r.profiles.list[st.firefox.profile_idx.min(r.profiles.list.len() - 1)];
    let status = st
        .firefox
        .statuses
        .get(st.firefox.profile_idx)
        .copied()
        .unwrap_or(Status::NotInstalled);

    let mut rows: Vec<AnyElement> = Vec::new();
    rows.push(page::muted_row(
        "Glasshouse styling for Firefox tabs, toolbars, vertical tabs, and popups without forced islands.",
        &p,
    ));

    if r.profiles.list.len() > 1 {
        let items: Vec<(String, bool)> = r
            .profiles
            .list
            .iter()
            .enumerate()
            .map(|(i, pr)| (pr.name.clone(), i == st.firefox.profile_idx))
            .collect();
        let v_pr = view.clone();
        rows.push(
            page::row(
                "Profile",
                &prof.path.display().to_string(),
                page::dropdown(
                    "ff-profile-dd",
                    "ff-profile",
                    st.open_dropdown.as_deref(),
                    240.0,
                    &prof.name,
                    items,
                    &p,
                    v_pr.clone(),
                    move |k, _, cx| {
                        v_pr.update(cx, |this, cx| {
                            this.st.firefox.profile_idx = k;
                            this.st.firefox.recompute_statuses();
                            cx.notify();
                        });
                    },
                ),
                &p,
            )
            .into_any_element(),
        );
    }

    let can_scripts = r.installs.get(st.firefox.install_idx).cloned();
    let v_sc = view.clone();
    rows.push(
        page::row(
            "Window backdrop scripts",
            "Optional autoconfig integration so Firefox follows Windows acrylic backdrop settings.",
            page::toggle(
                "ff-scripts-tog",
                st.firefox.scripts,
                can_scripts.is_none() || st.firefox.busy,
                &p,
                move |on, _, cx| {
                    v_sc.update(cx, |this, cx| {
                        this.st.firefox.scripts = on;
                        cx.notify();
                    });
                },
            ),
            &p,
        )
        .into_any_element(),
    );

    let action_label = match status {
        Status::NotInstalled => "Install",
        Status::Outdated { .. } => "Update",
        Status::Installed { .. } => "Reinstall",
    };
    let status_text = match status {
        Status::NotInstalled => "Not installed in this profile.",
        Status::Outdated { .. } => "Installed, update available.",
        Status::Installed { .. } => "Installed and up to date.",
    };

    let src_opt = r.source.clone();
    let prof_path = prof.path.clone();
    let prof_rm = prof.path.clone();
    let inst_for = if st.firefox.scripts { can_scripts } else { None };
    let busy = st.firefox.busy;

    let mut btns = div().flex().items_center().gap(px(8.));
    if status.installed() {
        let v_rm = view.clone();
        btns = btns.child(page::action_button(
            "ff-remove",
            "Remove",
            false,
            true,
            !busy,
            &p,
            move |_, cx| {
                let p_path = prof_rm.clone();
                v_rm.update(cx, |this, cx| {
                    this.st.firefox.run_remove(p_path);
                    cx.notify();
                });
            },
        ));
    }
    if let Some(src) = src_opt {
        let v_ap = view;
        btns = btns.child(page::action_button(
            "ff-apply",
            action_label,
            true,
            false,
            !busy,
            &p,
            move |_, cx| {
                let s = src.clone();
                let p_path = prof_path.clone();
                let inst = inst_for.clone();
                v_ap.update(cx, |this, cx| {
                    this.st.firefox.run_apply(p_path, s, inst);
                    cx.notify();
                });
            },
        ));
    } else {
        rows.push(page::note_row(
            "Firefox integration files were not found next to shellman.",
            Some(false),
            &p,
        ));
    }

    rows.push(page::row(&format!("Profile: {}", prof.name), status_text, btns, &p).into_any_element());
    if let Some((good, msg)) = &st.firefox.note {
        rows.push(page::note_row(msg, Some(*good), &p));
    }

    page::group("Firefox", rows, &p)
}
