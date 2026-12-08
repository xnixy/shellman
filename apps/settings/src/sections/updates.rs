//! Windows Update: live status card, pending & optional updates, pause control, and update history.

use super::sound_rows::link_row;
use super::updates_rows::{bar, history_row, toggle_row, update_row};
use super::winlink;
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, px, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::system::power;
use shellman_core::system::update_history::Entry;
use shellman_core::system::update_logic::{self as logic, checked_text, date_text, Group, Headline, Primary};
use shellman_core::system::updates::{self as wu, Msg, Snapshot, Watch};
use shellman_gpui::theme::Palette;
use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver};

const SETTINGS_URI: &str = "ms-settings:windowsupdate";

pub struct UpdatesView {
    watch: Option<Watch>,
    rx: Option<Receiver<Msg>>,
    snap: Option<Snapshot>,
    history: Option<Result<Vec<Entry>, String>>,
    history_open: bool,
    confirm_restart: bool,
    restart_refused: bool,
    weeks: u32,
    asked: HashSet<String>,
    settings_opens: bool,
}

impl Default for UpdatesView {
    fn default() -> Self {
        Self {
            watch: None,
            rx: None,
            snap: None,
            history: None,
            history_open: false,
            confirm_restart: false,
            restart_refused: false,
            weeks: 1,
            asked: HashSet::new(),
            settings_opens: false,
        }
    }
}

impl UpdatesView {
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    fn start(&mut self) {
        if self.watch.is_some() {
            return;
        }
        let (tx, rx) = channel();
        self.watch = Some(Watch::start(move |m| {
            let _ = tx.send(m);
        }));
        self.rx = Some(rx);
        self.settings_opens = winlink::host();
    }

    pub fn poll(&mut self) -> bool {
        let Some(rx) = &self.rx else { return false };
        let mut changed = false;
        while let Ok(m) = rx.try_recv() {
            changed = true;
            match m {
                Msg::Snap(s) => self.snap = Some(s),
                Msg::History(h) => self.history = Some(h),
            }
        }
        changed
    }
}

fn date(utc: i64) -> String {
    date_text(wu::local(utc))
}

fn head_glyph(head: Headline) -> char {
    match head {
        Headline::UpToDate => '\u{E930}',
        Headline::RestartNeeded => '\u{E777}',
        Headline::Paused(_) => '\u{E769}',
        Headline::Downloading => '\u{E896}',
        Headline::Unavailable => '\u{E7BA}',
        _ => '\u{E895}',
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    st.updates.start();
    st.updates.poll();

    let Some(snap) = st.updates.snap.clone() else {
        return page::group("", vec![page::muted_row("Asking Windows Update...", &p)], &p)
            .into_any_element();
    };

    let now = wu::now();
    let head = logic::headline(&snap.overview(now));

    let mut col = div().w_full().flex().flex_col();
    col = col.child(status_card(&st.updates, &snap, head, now, &p, view.clone()));

    if snap.unavailable.is_none() {
        let (optional, pending): (Vec<_>, Vec<_>) =
            snap.updates.iter().partition(|u| u.facts.optional());

        if !pending.is_empty() {
            let rows: Vec<AnyElement> = pending
                .iter()
                .enumerate()
                .map(|(i, u)| update_row(i, u, None, &p, |_, _| {}))
                .collect();
            col = col.child(page::group("Updates", rows, &p));
        }

        if !optional.is_empty() {
            let mut rows: Vec<AnyElement> = vec![page::muted_row(
                "Windows installs these only if you ask.",
                &p,
            )];
            for (i, u) in optional.iter().enumerate() {
                let asked = st.updates.asked.contains(&u.id);
                let label = if asked {
                    "Asked"
                } else {
                    "Download and install"
                };
                let uid = u.id.clone();
                let v_ask = view.clone();
                rows.push(update_row(
                    1000 + i,
                    u,
                    Some((label, snap.v2 && !asked)),
                    &p,
                    move |_, cx| {
                        let id = uid.clone();
                        v_ask.update(cx, |this, cx| {
                            this.st.updates.asked.insert(id.clone());
                            if let Some(w) = &this.st.updates.watch {
                                w.approve(&id);
                            }
                            cx.notify();
                        });
                    },
                ));
            }
            if !snap.v2 {
                rows.push(page::muted_row(
                    "This version of Windows installs optional updates only from its own Settings.",
                    &p,
                ));
            }
            col = col.child(page::group("Optional updates", rows, &p));
        }

        col = col.child(pause_group(&mut st.updates, &snap, now, &p, view.clone()));
    }

    col = col.child(history_group(&st.updates, &p, view));
    col.into_any_element()
}

fn status_card(
    v: &UpdatesView,
    snap: &Snapshot,
    head: Headline,
    now: i64,
    p: &Palette,
    view: Entity<SettingsView>,
) -> gpui::Div {
    let (disc_bg, disc_ink) = match head {
        Headline::RestartNeeded => (p.accent, p.on_accent),
        Headline::Unavailable => (p.surface0, p.muted),
        _ => (p.surface0, p.accent_text),
    };
    let sub = match (&snap.unavailable, snap.last_check) {
        (Some(why), _) => why.clone(),
        (None, Some(t)) => checked_text(wu::local(t), wu::local(now)),
        (None, None) => "Not checked yet".to_owned(),
    };

    let primary_btn = match head.primary() {
        Primary::None => div().into_any_element(),
        Primary::Check => page::action_button("wu-check", "Check for updates", true, false, true, p, {
            let vw = view.clone();
            move |_, cx| {
                vw.update(cx, |this, _| {
                    if let Some(w) = &this.st.updates.watch {
                        w.check();
                    }
                });
            }
        }),
        Primary::Checking => {
            page::action_button("wu-checking", "Check for updates", true, false, false, p, |_, _| {})
        }
        Primary::Restart => page::action_button(
            "wu-restart-ask",
            "Update and restart",
            true,
            false,
            !v.confirm_restart,
            p,
            {
                let vw = view.clone();
                move |_, cx| {
                    vw.update(cx, |this, cx| {
                        this.st.updates.confirm_restart = true;
                        this.st.updates.restart_refused = false;
                        cx.notify();
                    });
                }
            },
        ),
        Primary::Resume => page::action_button("wu-resume-top", "Resume updates", true, false, true, p, {
            let vw = view.clone();
            move |_, cx| {
                vw.update(cx, |this, _| {
                    if let Some(w) = &this.st.updates.watch {
                        w.resume();
                    }
                });
            }
        }),
    };

    let header_row = page::row_with(
        div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(14.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .w(px(44.))
                            .h(px(44.))
                            .rounded(px(22.))
                            .bg(disc_bg)
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(page::icon_glyph(head_glyph(head), 20.0, disc_ink)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(gpui::FontWeight::BOLD)
                                    .text_color(p.text)
                                    .child(head.text(date)),
                            )
                            .child(div().text_size(px(12.5)).text_color(p.muted).child(sub)),
                    ),
            )
            .child(div().flex_shrink_0().child(primary_btn)),
    )
    .into_any_element();

    let mut rows = vec![header_row];

    let active: Vec<f32> = snap.updates.iter().filter_map(|u| u.facts.progress).collect();
    if !active.is_empty() {
        let avg = active.iter().sum::<f32>() / active.len() as f32;
        rows.push(page::row_with(bar(avg, p)).into_any_element());
    }

    if v.confirm_restart {
        let v_c = view.clone();
        let v_r = view;
        rows.push(
            page::row(
                "Restart now?",
                "Your PC restarts right away to finish installing. Save your work first; an app with unsaved work can still stop the restart and ask you.",
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(page::action_button("wu-cancel-rst", "Cancel", false, false, true, p, move |_, cx| {
                        v_c.update(cx, |this, cx| {
                            this.st.updates.confirm_restart = false;
                            cx.notify();
                        });
                    }))
                    .child(page::action_button("wu-do-rst", "Restart now", true, false, true, p, move |_, cx| {
                        v_r.update(cx, |this, cx| {
                            this.st.updates.restart_refused = !power::update_and_restart();
                            cx.notify();
                        });
                    })),
                p,
            )
            .into_any_element(),
        );
        if v.restart_refused {
            rows.push(page::muted_row("Windows refused to restart.", p));
        }
    }

    if let Some(n) = &snap.notice {
        rows.push(page::muted_row(n, p));
    }
    if snap.pause.until.is_some() && !snap.pause.windows_agrees {
        rows.push(page::muted_row(
            "Windows takes in the pause at its next check, in a moment.",
            p,
        ));
    }

    page::group("", rows, p)
}

fn pause_group(
    v: &mut UpdatesView,
    snap: &Snapshot,
    now: i64,
    p: &Palette,
    view: Entity<SettingsView>,
) -> gpui::Div {
    let mut rows: Vec<AnyElement> = Vec::new();
    match snap.pause.until.filter(|t| *t > now) {
        Some(until) => {
            let vw = view.clone();
            rows.push(
                page::row(
                    &format!("Paused until {}.", date(until)),
                    "",
                    page::action_button("wu-resume-pause", "Resume updates", false, false, true, p, move |_, cx| {
                        vw.update(cx, |this, _| {
                            if let Some(w) = &this.st.updates.watch {
                                w.resume();
                            }
                        });
                    }),
                    p,
                )
                .into_any_element(),
            );
        }
        None => {
            let choices: Vec<(u32, String)> = logic::pause_weeks(snap.pause.max_days)
                .into_iter()
                .map(|w| (w, if w == 1 { "1 week".to_owned() } else { format!("{w} weeks") }))
                .collect();
            if !choices.iter().any(|(w, _)| *w == v.weeks) {
                v.weeks = 1;
            }
            let opts: Vec<(u32, &str)> = choices.iter().map(|(w, s)| (*w, s.as_str())).collect();
            let cur_w = v.weeks;
            let v_seg = view.clone();
            let v_go = view.clone();
            rows.push(
                page::stacked(
                    "Pause for",
                    "While paused, Windows does not download or install updates.",
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(10.))
                        .child(page::segmented("wu-pause-weeks", cur_w, &opts, p, move |w, _, cx| {
                            v_seg.update(cx, |this, cx| {
                                this.st.updates.weeks = w;
                                cx.notify();
                            });
                        }))
                        .child(page::action_button("wu-pause-btn", "Pause", false, false, true, p, move |_, cx| {
                            v_go.update(cx, |this, _| {
                                if let Some(w) = &this.st.updates.watch {
                                    w.pause(this.st.updates.weeks);
                                }
                            });
                        })),
                    p,
                )
                .into_any_element(),
            );
        }
    }

    if v.settings_opens {
        rows.push(link_row(
            "wu-more-win",
            "More options in Windows Settings",
            p,
            |_, _| winlink::open_link(SETTINGS_URI.to_owned()),
        ));
    }

    page::group("Pause updates", rows, p)
}

fn history_group(v: &UpdatesView, p: &Palette, view: Entity<SettingsView>) -> gpui::Div {
    let text = if v.history_open {
        "Hide update history"
    } else {
        "Show update history"
    };
    let mut rows: Vec<AnyElement> = vec![toggle_row("wu-hist-tog", text, v.history_open, p, move |_, cx| {
        view.update(cx, |this, cx| {
            this.st.updates.history_open = !this.st.updates.history_open;
            if this.st.updates.history_open && this.st.updates.history.is_none() {
                if let Some(w) = &this.st.updates.watch {
                    w.history();
                }
            }
            cx.notify();
        });
    })];

    if v.history_open {
        match &v.history {
            None => rows.push(page::muted_row("Reading the history...", p)),
            Some(Err(e)) => rows.push(page::muted_row(e, p)),
            Some(Ok(list)) if list.is_empty() => {
                rows.push(page::muted_row("Nothing has been installed yet.", p))
            }
            Some(Ok(list)) => {
                let mut idx = 0usize;
                for g in Group::ALL {
                    let entries: Vec<&Entry> = list.iter().filter(|e| e.group == g).collect();
                    if entries.is_empty() {
                        continue;
                    }
                    rows.push(page::muted_row(&format!("{} ({})", g.label(), entries.len()), p));
                    for e in entries {
                        rows.push(history_row(idx, e, &date(e.when), p));
                        idx += 1;
                    }
                }
            }
        }
    }

    page::group("Update history", rows, p)
}
