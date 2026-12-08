//! Date, time & region: time zone and DST switch, 12/24 hour clock, short and long date formats,
//! and first day of the week.

use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, px, AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::system::region::{self, Current, Intl, Refused};
use shellman_core::system::region_logic::{self as logic, Zone};
use shellman_gpui::TextField;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

struct Data {
    zones: Vec<Zone>,
    current: Option<Current>,
    intl: Intl,
    short_dates: Vec<String>,
    long_dates: Vec<String>,
}

fn read() -> Data {
    Data {
        zones: region::zones(),
        current: region::current(),
        intl: region::read_intl(),
        short_dates: region::date_formats(true),
        long_dates: region::date_formats(false),
    }
}

enum Msg {
    Data(Box<Data>),
    Refused(Refused),
}

type Write = Box<dyn FnOnce() -> Result<(), Refused> + Send>;

#[derive(Default)]
pub struct DateTimeView {
    data: Option<Data>,
    chan: Option<(Sender<Msg>, Receiver<Msg>)>,
    notice: Option<String>,
    filter_field: Option<Entity<TextField>>,
    last_refresh: Option<Instant>,
}

impl DateTimeView {
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    fn start(&mut self, cx: &mut Context<SettingsView>, palette: shellman_gpui::theme::Palette) {
        if self.chan.is_none() {
            self.chan = Some(channel());
            self.spawn(None);
        }
        if self.filter_field.is_none() {
            self.filter_field = Some(cx.new(|cx| TextField::new("", "Filter time zones", palette, cx)));
        }
    }

    fn spawn(&mut self, write: Option<Write>) {
        let Some((tx, _)) = &self.chan else { return };
        let tx = tx.clone();
        self.last_refresh = Some(Instant::now());
        std::thread::spawn(move || {
            if let Some(Err(e)) = write.map(|w| w()) {
                let _ = tx.send(Msg::Refused(e));
            }
            let _ = tx.send(Msg::Data(Box::new(read())));
        });
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some((_, rx)) = &self.chan {
            while let Ok(m) = rx.try_recv() {
                changed = true;
                match m {
                    Msg::Data(d) => self.data = Some(*d),
                    Msg::Refused(e) => self.notice = Some(e.line()),
                }
            }
        }
        if self.last_refresh.is_some_and(|t| t.elapsed() >= Duration::from_secs(10)) {
            self.spawn(None);
        }
        changed
    }

    fn write(&mut self, w: Write) {
        self.notice = None;
        self.spawn(Some(w));
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    st.datetime.start(cx, p);
    st.datetime.poll();

    let Some(data) = &st.datetime.data else {
        return page::group("", vec![page::muted_row("Reading the time settings...", &p)], &p)
            .into_any_element();
    };

    let now = &data.intl;
    let sample = format!("{}, {}", region::sample_time(&now.short_time), region::sample_date(&now.long_date));

    let current = data.current.as_ref();
    let shown = current
        .and_then(|c| data.zones.iter().find(|z| z.key == c.key))
        .map(|z| z.display.clone())
        .unwrap_or_else(|| "Unknown time zone".to_owned());

    let filter_entity = st.datetime.filter_field.clone().unwrap();
    let q = filter_entity.read(cx).text().trim().to_lowercase();
    let matching: Vec<Zone> = data
        .zones
        .iter()
        .filter(|z| q.is_empty() || z.display.to_lowercase().contains(&q))
        .cloned()
        .collect();
    let tz_items: Vec<(String, bool)> = matching
        .iter()
        .map(|z| (z.display.clone(), current.is_some_and(|c| c.key == z.key)))
        .collect();
    let tz_keys: Vec<String> = matching.into_iter().map(|z| z.key).collect();

    let v_tz = view.clone();
    let f_tz = filter_entity.clone();
    let tz_dd = page::dropdown(
        "dt-tz-dd",
        "dt-tz",
        st.open_dropdown.as_deref(),
        320.0,
        &shown,
        tz_items,
        &p,
        v_tz.clone(),
        move |idx, _, cx| {
            let Some(key) = tz_keys.get(idx).cloned() else {
                return;
            };
            f_tz.update(cx, |f, cx| f.set_text("", cx));
            v_tz.update(cx, |this, cx| {
                this.st.datetime.write(Box::new(move || region::set_zone(&key)));
                cx.notify();
            });
        },
    );

    let mut tz_rows: Vec<AnyElement> = vec![
        page::row("Now", &sample, div(), &p).into_any_element(),
        page::row(
            "Time zone",
            "",
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().w(px(150.)).child(filter_entity))
                .child(tz_dd),
            &p,
        )
        .into_any_element(),
    ];

    if let Some(c) = current.filter(|c| c.observes_dst) {
        let on = !c.dst_disabled;
        let v_dst = view.clone();
        tz_rows.push(
            page::row(
                "Adjust for daylight saving time automatically",
                "",
                page::toggle("dt-dst-tog", on, false, &p, move |next_on, _, cx| {
                    v_dst.update(cx, |this, cx| {
                        this.st.datetime.write(Box::new(move || region::set_dst_adjust(next_on)));
                        cx.notify();
                    });
                }),
                &p,
            )
            .into_any_element(),
        );
    }

    // Formats
    let intl = &data.intl;
    let h24 = intl.is_24h();
    let detail_24h = format!("Shown as {}", region::sample_time(&intl.long_time));
    let v_24 = view.clone();
    let mut fmt_rows: Vec<AnyElement> = vec![page::row(
        "Use a 24-hour clock",
        &detail_24h,
        page::toggle("dt-24h-tog", h24, false, &p, move |next_on, _, cx| {
            v_24.update(cx, |this, cx| {
                this.st.datetime.write(Box::new(move || region::set_24h(next_on)));
                cx.notify();
            });
        }),
        &p,
    )
    .into_any_element()];

    fmt_rows.push(pattern_picker_row(
        "dt-short-date",
        "Short date",
        &data.short_dates,
        &intl.short_date,
        st.open_dropdown.as_deref(),
        &p,
        view.clone(),
        |pat| region::set_short_date(&pat),
    ));
    fmt_rows.push(pattern_picker_row(
        "dt-long-date",
        "Long date",
        &data.long_dates,
        &intl.long_date,
        st.open_dropdown.as_deref(),
        &p,
        view.clone(),
        |pat| region::set_long_date(&pat),
    ));

    let cur_day = intl.first_day;
    let day_items: Vec<(String, bool)> = logic::DAYS
        .iter()
        .enumerate()
        .map(|(n, name)| (name.to_string(), n as u32 == cur_day))
        .collect();
    let v_day = view;
    fmt_rows.push(
        page::row(
            "First day of the week",
            "",
            page::dropdown(
                "dt-first-day-dd",
                "dt-first-day",
                st.open_dropdown.as_deref(),
                220.0,
                logic::day_name(cur_day),
                day_items,
                &p,
                v_day.clone(),
                move |n, _, cx| {
                    let day = n as u32;
                    if day == cur_day {
                        return;
                    }
                    v_day.update(cx, |this, cx| {
                        this.st.datetime.write(Box::new(move || region::set_first_day(day)));
                        cx.notify();
                    });
                },
            ),
            &p,
        )
        .into_any_element(),
    );

    let mut col = div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Time zone", tz_rows, &p))
        .child(page::group("Format", fmt_rows, &p));

    if let Some(n) = &st.datetime.notice {
        col = col.child(page::group("", vec![page::note_row(n, Some(false), &p)], &p));
    }

    col.into_any_element()
}

fn pattern_picker_row(
    key: &'static str,
    title: &str,
    offered: &[String],
    current: &str,
    open_dropdown: Option<&str>,
    p: &shellman_gpui::theme::Palette,
    view: Entity<SettingsView>,
    write_fn: fn(String) -> Result<(), Refused>,
) -> AnyElement {
    let mut list: Vec<String> = offered.to_vec();
    if !current.is_empty() && !list.iter().any(|s| s == current) {
        list.insert(0, current.to_owned());
    }
    let text = |pat: &str| format!("{}    ({pat})", region::sample_date(pat));
    let shown = text(current);
    let cur_owned = current.to_owned();
    let items: Vec<(String, bool)> = list.iter().map(|pat| (text(pat), pat == &cur_owned)).collect();
    page::row(
        title,
        "",
        page::dropdown(
            key,
            key,
            open_dropdown,
            300.0,
            &shown,
            items,
            p,
            view.clone(),
            move |idx, _, cx| {
                let picked = list[idx].clone();
                if picked == cur_owned {
                    return;
                }
                view.update(cx, |this, cx| {
                    this.st.datetime.write(Box::new(move || write_fn(picked)));
                    cx.notify();
                });
            },
        ),
        p,
    )
    .into_any_element()
}
