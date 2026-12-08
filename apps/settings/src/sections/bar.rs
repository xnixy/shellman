//! Top bar: clock, "Now" pill, tray monitors, notifications, and docks.

use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::settings::bar::{Docks, HourCycle, ToastScreen, TrayMonitors, WeekNumbers};

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = &st.palette;
    let b = st.bar;

    let clock_opts = HourCycle::ALL.map(|c| (c, c.label()));
    let clock_rows = vec![
        page::row(
            "Clock format",
            "",
            page::segmented("bar-hour-cycle", b.clock.hour_cycle, &clock_opts, p, {
                let v = view.clone();
                move |val, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.bar.clock.hour_cycle = val;
                        this.st.save_bar();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
        page::row(
            "Show date",
            "",
            page::toggle("bar-show-date", b.clock.show_date, false, p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.bar.clock.show_date = on;
                        this.st.save_bar();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
        page::row(
            "Show day of the week",
            "",
            page::toggle("bar-show-weekday", b.clock.show_weekday, !b.clock.show_date, p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.bar.clock.show_weekday = on;
                        this.st.save_bar();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
        page::row(
            "Show seconds",
            "Updates the clock every second.",
            page::toggle("bar-show-seconds", b.clock.show_seconds, false, p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.bar.clock.show_seconds = on;
                        this.st.save_bar();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
    ];

    let week_opts = WeekNumbers::ALL.map(|w| (w, w.label()));
    let tray_opts = TrayMonitors::ALL.map(|t| (t, t.label()));
    let dock_opts = Docks::ALL.map(|d| (d, d.label()));
    let toast_opts = ToastScreen::ALL.map(|t| (t, t.label()));

    let bar_rows = vec![
        page::row(
            "Show \"Now\" pill",
            "Live activity, calendar events, playing media and progress in the top bar.",
            page::toggle("bar-now-on", b.now.on, false, p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.bar.now.on = on;
                        this.st.save_bar();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
        page::row(
            "Week numbers in calendar",
            "",
            page::segmented("bar-week-nums", b.week_numbers, &week_opts, p, {
                let v = view.clone();
                move |val, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.bar.week_numbers = val;
                        this.st.save_bar();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
        page::row(
            "System tray on",
            "",
            page::segmented("bar-tray-mons", b.tray, &tray_opts, p, {
                let v = view.clone();
                move |val, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.bar.tray = val;
                        this.st.save_bar();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
        page::row(
            "Dock on",
            "Every monitor keeps its own top bar.",
            page::segmented("bar-docks", b.docks, &dock_opts, p, {
                let v = view.clone();
                move |val, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.bar.docks = val;
                        this.st.save_bar();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
    ];

    let notify_rows = vec![
        page::row(
            "Do not disturb",
            "Notifications stay silent and counted in the bell without popping up.",
            page::toggle("bar-dnd", b.do_not_disturb, false, p, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.bar.do_not_disturb = on;
                        if !on {
                            this.st.bar.dnd_until = None;
                        }
                        this.st.save_bar();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
        page::row(
            "Show notification popups on",
            "",
            page::segmented("bar-toasts-on", b.toasts_on, &toast_opts, p, {
                let v = view.clone();
                move |val, _, cx| {
                    v.update(cx, |this, cx| {
                        this.st.bar.toasts_on = val;
                        this.st.save_bar();
                        cx.notify();
                    });
                }
            }),
            p,
        )
        .into_any_element(),
    ];

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Clock", clock_rows, p))
        .child(page::group("Top bar and monitors", bar_rows, p))
        .child(page::group("Notifications", notify_rows, p))
        .into_any_element()
}
