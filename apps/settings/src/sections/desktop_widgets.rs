//! The desktop's widget rows: Today (calendar and weather) and Now playing, drawn under Shelf
//! on the Desktop page (`desktop.rs`).

use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, px, rgb, AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, StatefulInteractiveElement, Styled};
use shellman_core::settings::desktop::ShelfOn;
use shellman_core::weather::{self, Place, Units};
use shellman_core::{calendar, credentials};
use shellman_gpui::TextField;
use std::sync::mpsc::{channel, Receiver};

#[derive(Default)]
pub struct WidgetsView {
    pub started: bool,
    pub server: String,
    pub username: String,
    pub password: String,
    pub has_password: bool,
    pub testing: Option<Receiver<Result<Vec<shellman_core::calendar::CalendarRef>, calendar::client::CalError>>>,
    pub test_line: Option<(bool, String)>,
    pub city: String,
    pub finding: Option<Receiver<Result<Vec<Place>, String>>>,
    pub found: Vec<Place>,
    pub find_line: Option<String>,
    pub fields: Option<[Entity<TextField>; 4]>,
}

impl WidgetsView {
    pub fn ensure_started(
        st: &mut State,
        cx: &mut Context<SettingsView>,
    ) {
        let cal = &st.desktop.widgets.calendar;
        let weather_place = st.desktop.widgets.weather.place.clone();
        let v = &mut st.widgets_view;
        if !v.started {
            v.started = true;
            v.server = cal.server.clone();
            v.username = cal.username.clone();
            v.has_password = credentials::read(calendar::CREDENTIAL).is_some();
            v.city = weather_place;
        }
        if v.fields.is_none() {
            let p = st.palette;
            let srv = v.server.clone();
            let usr = v.username.clone();
            let pwd = v.password.clone();
            let cty = v.city.clone();
            let pass_hint = if v.has_password {
                "Saved (type a new one to replace it)"
            } else {
                "App password"
            };
            let f_srv = cx.new(|cx| TextField::new(srv, calendar::client::FASTMAIL, p, cx));
            let f_usr = cx.new(|cx| TextField::new(usr, "you@fastmail.com", p, cx));
            let f_pwd = cx.new(|cx| TextField::new(pwd, pass_hint, p, cx));
            let f_cty = cx.new(|cx| TextField::new(cty, "London", p, cx));
            v.fields = Some([f_srv, f_usr, f_pwd, f_cty]);
        }
    }
}

fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn parse_hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim().strip_prefix('#')?.get(..6)?, 16).ok()
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    clean: bool,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    WidgetsView::ensure_started(st, cx);

    // Poll testing & geocoding workers
    {
        let mut cal_dirty = false;
        let v = &mut st.widgets_view;
        if let Some(rx) = &v.testing {
            if let Ok(res) = rx.try_recv() {
                v.testing = None;
                match res {
                    Ok(list) => {
                        v.test_line = Some((
                            true,
                            format!("Connected · {} calendar{}", list.len(), if list.len() == 1 { "" } else { "s" }),
                        ));
                        st.desktop.widgets.calendar.calendars = list;
                        cal_dirty = true;
                    }
                    Err(e) => v.test_line = Some((false, e.line())),
                }
            }
        }
        if let Some(rx) = &v.finding {
            if let Ok(res) = rx.try_recv() {
                v.finding = None;
                match res {
                    Ok(list) if list.is_empty() => {
                        v.find_line = Some("No place of that name found".into())
                    }
                    Ok(list) => v.found = list,
                    Err(e) => v.find_line = Some(format!("Can't reach the weather service: {e}")),
                }
            }
        }
        if cal_dirty {
            st.save_desktop();
        }
    }

    // Sync typed fields back into WidgetsView
    if let Some([f_srv, f_usr, f_pwd, f_cty]) = &st.widgets_view.fields {
        st.widgets_view.server = f_srv.read(cx).text().to_owned();
        st.widgets_view.username = f_usr.read(cx).text().to_owned();
        st.widgets_view.password = f_pwd.read(cx).text().to_owned();
        st.widgets_view.city = f_cty.read(cx).text().to_owned();
    }

    let w = st.desktop.widgets.clone();
    let on_opts = ShelfOn::ALL.map(|o| (o, o.label()));

    let mut w_rows: Vec<AnyElement> = Vec::new();
    if clean {
        w_rows.push(page::muted_row(
            "Clean shows no widgets. Pick Shelf + widgets to use them.",
            &p,
        ));
    }
    w_rows.push(
        page::row(
            "Show widgets",
            "",
            page::toggle("widgets-show", w.show, clean, &p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.desktop.widgets.show = on;
                        this.st.save_desktop();
                        cx.notify();
                    });
                }
            }),
            &p,
        )
        .into_any_element(),
    );
    w_rows.push(
        page::row(
            "Show widgets on",
            "",
            page::segmented("widgets-on", w.on, &on_opts, &p, {
                let v = view.clone();
                move |val, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.desktop.widgets.on = val;
                        this.st.save_desktop();
                        cx.notify();
                    });
                }
            }),
            &p,
        )
        .into_any_element(),
    );
    w_rows.push(
        page::row(
            "Today",
            "Date, weather and next events",
            page::toggle("widgets-today", w.today, clean || !w.show, &p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.desktop.widgets.today = on;
                        this.st.save_desktop();
                        cx.notify();
                    });
                }
            }),
            &p,
        )
        .into_any_element(),
    );
    w_rows.push(
        page::row(
            "Now playing",
            "Media from any app",
            page::toggle("widgets-np", w.now_playing, clean || !w.show, &p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.desktop.widgets.now_playing = on;
                        this.st.save_desktop();
                        cx.notify();
                    });
                }
            }),
            &p,
        )
        .into_any_element(),
    );

    // Calendar group
    let [f_srv, f_usr, f_pwd, f_cty] = st.widgets_view.fields.clone().unwrap();
    let v_state = &st.widgets_view;
    let cal_off = clean || !w.show || !w.today;
    let ready_test = !cal_off
        && v_state.testing.is_none()
        && !v_state.username.trim().is_empty()
        && (v_state.has_password || !v_state.password.is_empty());

    let mut cal_btns = div().flex().items_center().gap(px(8.));
    if v_state.has_password {
        let v_forget = view.clone();
        cal_btns = cal_btns.child(page::action_button(
            "cal-forget",
            "Forget password",
            false,
            false,
            !cal_off && v_state.testing.is_none(),
            &p,
            move |_, cx| {
                v_forget.update(cx, |this, cx| {
                    credentials::delete(calendar::CREDENTIAL);
                    calendar::clear_cache();
                    this.st.widgets_view.has_password = false;
                    this.st.widgets_view.test_line =
                        Some((false, "Password removed from Credential Manager".into()));
                    this.st.desktop.widgets.calendar.saved = now_secs();
                    this.st.save_desktop();
                    cx.notify();
                });
            },
        ));
    }
    let v_test = view.clone();
    cal_btns = cal_btns.child(page::action_button(
        "cal-test",
        if v_state.testing.is_some() {
            "Testing…"
        } else {
            "Test connection"
        },
        false,
        false,
        ready_test,
        &p,
        move |_, cx| {
            v_test.update(cx, |this, cx| {
                let wv = &mut this.st.widgets_view;
                let cal = &mut this.st.desktop.widgets.calendar;
                cal.server = if wv.server.trim().is_empty() {
                    calendar::client::FASTMAIL.to_owned()
                } else {
                    wv.server.trim().to_owned()
                };
                cal.username = wv.username.trim().to_owned();
                let mut ok = true;
                if !wv.password.is_empty() {
                    match credentials::write(calendar::CREDENTIAL, &cal.username, &wv.password) {
                        Ok(()) => {
                            wv.has_password = true;
                            cal.saved = now_secs();
                        }
                        Err(e) => {
                            wv.test_line = Some((false, e));
                            ok = false;
                        }
                    }
                    wv.password.clear();
                    if let Some([_, _, f_pwd, _]) = &wv.fields {
                        f_pwd.update(cx, |f, cx| f.set_text("", cx));
                    }
                }
                if ok {
                    if let Some(account) = calendar::account(&cal.server, &cal.username) {
                        let (tx, rx) = channel();
                        std::thread::spawn(move || {
                            let _ = tx.send(account.discover());
                        });
                        wv.testing = Some(rx);
                        wv.test_line = None;
                    }
                }
                this.st.save_desktop();
                cx.notify();
            });
        },
    ));

    let mut cal_rows: Vec<AnyElement> = vec![
        page::row("Server", "", div().w(px(260.)).child(f_srv), &p).into_any_element(),
        page::row("User name", "", div().w(px(260.)).child(f_usr), &p).into_any_element(),
        page::row("App password", "", div().w(px(260.)).child(f_pwd), &p).into_any_element(),
        page::row("Connection", "", cal_btns, &p).into_any_element(),
    ];

    match &v_state.test_line {
        Some((good, line)) => cal_rows.push(page::note_row(line, Some(*good), &p)),
        None if v_state.testing.is_none() && w.calendar.calendars.is_empty() => {
            cal_rows.push(page::muted_row(
                "For Fastmail, make an app password in Fastmail › Settings › Privacy & Security › App passwords (access: Calendars, CalDAV), and use your Fastmail address as the user name.",
                &p,
            ));
        }
        None => {}
    }

    if !w.calendar.calendars.is_empty() {
        cal_rows.push(page::muted_row("Calendars to show", &p));
        for (idx, c_ref) in w.calendar.calendars.iter().enumerate() {
            let on = w.calendar.shows(&c_ref.href);
            let dot_color = c_ref.color.as_deref().and_then(parse_hex);
            let href = c_ref.href.clone();
            let mut left = div().flex().items_center().gap(px(8.));
            if let Some(col) = dot_color {
                left = left.child(div().w(px(10.)).h(px(10.)).rounded(px(5.)).bg(rgb(col)));
            }
            left = left.child(div().text_size(px(13.5)).text_color(p.text).child(c_ref.name.clone()));
            let v_cal = view.clone();
            cal_rows.push(
                page::row_with(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.))
                        .child(left)
                        .child(page::toggle(("cal-tog", idx), on, cal_off, &p, move |next_on, _, cx| {
                            v_cal.update(cx, |this, cx| {
                                let cal = &mut this.st.desktop.widgets.calendar;
                                cal.hidden.retain(|h| h != &href);
                                if !next_on {
                                    cal.hidden.push(href.clone());
                                }
                                this.st.save_desktop();
                                cx.notify();
                            });
                        })),
                )
                .into_any_element(),
            );
        }
    }

    // Weather group
    let find_ready = !cal_off && v_state.finding.is_none() && !v_state.city.trim().is_empty();
    let v_find = view.clone();
    let city_right = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(div().w(px(210.)).child(f_cty))
        .child(page::action_button(
            "weather-find",
            if v_state.finding.is_some() {
                "Finding…"
            } else {
                "Find"
            },
            false,
            false,
            find_ready,
            &p,
            move |_, cx| {
                v_find.update(cx, |this, cx| {
                    let name = this.st.widgets_view.city.trim().to_owned();
                    let (tx, rx) = channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(weather::geocode(&name));
                    });
                    this.st.widgets_view.finding = Some(rx);
                    this.st.widgets_view.find_line = None;
                    this.st.widgets_view.found.clear();
                    cx.notify();
                });
            },
        ));

    let mut weather_rows: Vec<AnyElement> = vec![page::row("City", "", city_right, &p).into_any_element()];

    for (i, place) in v_state.found.iter().enumerate() {
        let label = if place.area.is_empty() {
            place.name.clone()
        } else {
            format!("{} · {}", place.name, place.area)
        };
        let place_cloned = place.clone();
        let v_pick = view.clone();
        weather_rows.push(
            page::item(
                ("weather-hit", i),
                false,
                div().text_size(px(13.5)).text_color(p.text).child(label),
                &p,
            )
            .on_click(move |_, _, cx| {
                let p_picked = place_cloned.clone();
                v_pick.update(cx, |this, cx| {
                    let weather = &mut this.st.desktop.widgets.weather;
                    weather.place = p_picked.name.clone();
                    weather.lat = p_picked.lat;
                    weather.lon = p_picked.lon;
                    this.st.widgets_view.city = p_picked.name.clone();
                    if let Some([_, _, _, f_cty]) = &this.st.widgets_view.fields {
                        let nm = p_picked.name;
                        f_cty.update(cx, |f, cx| f.set_text(nm, cx));
                    }
                    this.st.widgets_view.found.clear();
                    this.st.save_desktop();
                    cx.notify();
                });
            })
            .into_any_element(),
        );
    }

    let unit_opts = Units::ALL.map(|u| (u, u.label()));
    let v_unit = view;
    weather_rows.push(
        page::row(
            "Units",
            "",
            page::segmented("weather-units", w.weather.units, &unit_opts, &p, move |u, _, cx| {
                v_unit.update(cx, |this, cx| {
                    this.st.desktop.widgets.weather.units = u;
                    this.st.save_desktop();
                    cx.notify();
                });
            }),
            &p,
        )
        .into_any_element(),
    );

    match (&v_state.find_line, w.weather.is_set()) {
        (Some(line), _) => weather_rows.push(page::note_row(line, Some(false), &p)),
        (None, true) => weather_rows.push(page::muted_row(
            &format!(
                "Showing the weather for {} ({:.2}, {:.2}), from Open-Meteo.",
                w.weather.place, w.weather.lat, w.weather.lon
            ),
            &p,
        )),
        (None, false) => weather_rows.push(page::muted_row(
            "Type a city and press Find. Only the place's coordinates are sent to Open-Meteo.",
            &p,
        )),
    }

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Widgets", w_rows, &p))
        .child(page::group("Calendar", cal_rows, &p))
        .child(page::group("Weather", weather_rows, &p))
        .into_any_element()
}
