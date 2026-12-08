//! Power: active power plan, power mode, screen & sleep timeouts, lid & power button actions,
//! and live battery status.

use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::system::power_logic::{self as logic, Key};
use shellman_core::system::power_settings::{self as pw, Plan, Snapshot, Source};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

enum Msg {
    Snap(Box<Snapshot>),
    Notice(String),
}

type Write = Box<dyn FnOnce() -> Result<(), String> + Send>;

#[derive(Default)]
pub struct PowerView {
    snap: Option<Snapshot>,
    chan: Option<(Sender<Msg>, Receiver<Msg>)>,
    notice: Option<String>,
    last_refresh: Option<Instant>,
}

impl PowerView {
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    fn start(&mut self) {
        if self.chan.is_none() {
            self.chan = Some(channel());
            self.spawn(None);
        }
    }

    fn spawn(&mut self, write: Option<Write>) {
        let Some((tx, _)) = &self.chan else { return };
        let tx = tx.clone();
        self.last_refresh = Some(Instant::now());
        std::thread::spawn(move || {
            if let Some(Err(e)) = write.map(|w| w()) {
                let _ = tx.send(Msg::Notice(e));
            }
            let _ = tx.send(Msg::Snap(Box::new(pw::read())));
        });
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some((_, rx)) = &self.chan {
            while let Ok(m) = rx.try_recv() {
                changed = true;
                match m {
                    Msg::Snap(s) => self.snap = Some(*s),
                    Msg::Notice(n) => self.notice = Some(n),
                }
            }
        }
        if self.last_refresh.is_some_and(|t| t.elapsed() >= Duration::from_secs(5)) {
            self.spawn(None);
        }
        changed
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    st.power.start();
    st.power.poll();

    let Some(snap) = st.power.snap.clone() else {
        return page::group("", vec![page::muted_row("Reading power settings...", &p)], &p)
            .into_any_element();
    };

    let caps = snap.caps;
    let status = pw::status();
    let battery = status.as_ref().is_some_and(|s| pw::has_battery(s, &caps));

    let mut groups: Vec<AnyElement> = Vec::new();

    if snap.plans.len() > 1 || snap.mode.is_some() {
        let mut plan_rows: Vec<AnyElement> = Vec::new();
        if snap.plans.len() > 1 {
            let shown = snap
                .active
                .and_then(|g| snap.plans.iter().find(|pl| pl.guid == g))
                .map(|pl| pl.name.as_str())
                .unwrap_or("Unknown");
            let items: Vec<(String, bool)> = snap
                .plans
                .iter()
                .map(|pl| (pl.name.clone(), Some(pl.guid) == snap.active))
                .collect();
            let plans: Vec<Plan> = snap.plans.clone();
            let open_key = st.open_dropdown.as_deref().map(str::to_owned);
            let v_plan = view.clone();
            plan_rows.push(
                page::row(
                    "Power plan",
                    "",
                    page::dropdown(
                        "power-plan-dd",
                        "power-plan",
                        open_key.as_deref(),
                        220.0,
                        shown,
                        items,
                        &p,
                        v_plan.clone(),
                        move |k, _, cx| {
                            let guid = plans[k].guid;
                            v_plan.update(cx, |this, cx| {
                                if let Some(s) = this.st.power.snap.as_mut() {
                                    s.active = Some(guid);
                                }
                                this.st.power.notice = None;
                                this.st.power.spawn(Some(Box::new(move || pw::set_plan(&guid).map_err(|e| e.line()))));
                                cx.notify();
                            });
                        },
                    ),
                    &p,
                )
                .into_any_element(),
            );
        }
        if let Some(mode) = snap.mode {
            let opts = pw::Mode::ALL.map(|m| (m, m.label()));
            let v_mode = view.clone();
            plan_rows.push(
                page::row(
                    "Power mode",
                    "",
                    page::segmented("power-mode-seg", mode, &opts, &p, move |val, _, cx| {
                        v_mode.update(cx, |this, cx| {
                            if let Some(s) = this.st.power.snap.as_mut() {
                                s.mode = Some(val);
                            }
                            this.st.power.notice = None;
                            this.st.power.spawn(Some(Box::new(move || pw::set_mode(val).map_err(|e| e.line()))));
                            cx.notify();
                        });
                    }),
                    &p,
                )
                .into_any_element(),
            );
        }
        groups.push(page::group("Power plan", plan_rows, &p).into_any_element());
    }

    let mut sleep_rows: Vec<AnyElement> = Vec::new();
    for key in [Key::ScreenOff, Key::Sleep] {
        if logic::applies(key, &caps) {
            push_key_rows(&mut sleep_rows, st, &snap, key, battery, view.clone());
        }
    }
    if let Some(n) = &st.power.notice {
        sleep_rows.push(page::muted_row(n, &p));
    }
    if !sleep_rows.is_empty() {
        groups.push(page::group("Screen and sleep", sleep_rows, &p).into_any_element());
    }

    let mut button_rows: Vec<AnyElement> = Vec::new();
    for key in [Key::LidClose, Key::PowerButton] {
        if logic::applies(key, &caps) {
            push_key_rows(&mut button_rows, st, &snap, key, battery, view.clone());
        }
    }
    if !button_rows.is_empty() {
        groups.push(page::group("Buttons and lid", button_rows, &p).into_any_element());
    }

    if let Some(s) = status.filter(|_| battery) {
        groups.push(
            page::group("Battery", vec![page::muted_row(&logic::battery_text(&s), &p)], &p)
                .into_any_element(),
        );
    }

    let mut col = div().w_full().flex().flex_col();
    for g in groups {
        col = col.child(g);
    }
    col.into_any_element()
}

fn push_key_rows(
    out: &mut Vec<AnyElement>,
    st: &State,
    snap: &Snapshot,
    key: Key,
    battery: bool,
    view: Entity<SettingsView>,
) {
    let p = &st.palette;
    let pair = snap.pair(key);
    out.push(
        page::row(
            key.label(),
            if battery { "Plugged in" } else { "" },
            picker(st, snap, key, Source::Ac, pair.ac, view.clone()),
            p,
        )
        .into_any_element(),
    );
    if battery {
        out.push(
            page::row(
                key.label(),
                "On battery",
                picker(st, snap, key, Source::Dc, pair.dc, view),
                p,
            )
            .into_any_element(),
        );
    }
}

fn picker(
    st: &State,
    snap: &Snapshot,
    key: Key,
    source: Source,
    value: Option<u32>,
    view: Entity<SettingsView>,
) -> AnyElement {
    let p = &st.palette;
    let menu_key = format!("power-{:?}-{:?}", key, source);
    let Some(now) = value else {
        return page::action_button(
            gpui::SharedString::from(menu_key),
            "Not available",
            false,
            false,
            false,
            p,
            |_, _| {},
        );
    };
    let choices: Vec<(u32, String)> = if key.is_timeout() {
        logic::timeout_choices(Some(now))
            .into_iter()
            .map(|s| (s, logic::timeout_label(s)))
            .collect()
    } else {
        logic::action_choices(&snap.caps, Some(now))
            .into_iter()
            .map(|(n, t)| (n, t.to_owned()))
            .collect()
    };
    let shown = choices
        .iter()
        .find(|(n, _)| *n == now)
        .map(|(_, t)| t.clone())
        .unwrap_or_default();
    let rows: Vec<(String, bool)> = choices.iter().map(|(n, text)| (text.clone(), *n == now)).collect();
    let id = gpui::SharedString::from(format!("dd-{menu_key}"));
    page::dropdown(
        id,
        &menu_key,
        st.open_dropdown.as_deref(),
        180.0,
        &shown,
        rows,
        p,
        view.clone(),
        move |k, _, cx| {
            let n = choices[k].0;
            if n == now {
                return;
            }
            view.update(cx, |this, cx| {
                this.st.power.notice = None;
                if let Some(s) = this.st.power.snap.as_mut() {
                    let pair = match key {
                        Key::ScreenOff => &mut s.screen_off,
                        Key::Sleep => &mut s.sleep,
                        Key::LidClose => &mut s.lid,
                        Key::PowerButton => &mut s.power_button,
                    };
                    match source {
                        Source::Ac => pair.ac = Some(n),
                        Source::Dc => pair.dc = Some(n),
                    }
                }
                this.st.power.spawn(Some(Box::new(move || pw::write(key, source, n).map_err(|e| e.line()))));
                cx.notify();
            });
        },
    )
}
