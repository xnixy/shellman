//! Mouse & keyboard: pointer speed and precision, primary button, wheel, double-click time,
//! and keyboard repeat delay and rate.

use super::slider_row;
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::system::pointer::{self as p, Change, Pointer};

const LINES_SHOWN: (u32, u32) = (1, 20);

#[derive(Default)]
pub struct MouseView {
    shown: Option<Pointer>,
    applied: Option<Pointer>,
}

impl MouseView {
    pub fn stop(&mut self) {
        *self = Self::default();
    }

    fn ensure_loaded(&mut self) {
        if self.shown.is_none() {
            let now = p::read();
            self.shown = Some(now);
            self.applied = Some(now);
        }
    }

    fn commit(&mut self, next: Pointer) {
        if let Some(applied) = self.applied {
            for c in changes(&applied, &next) {
                p::apply_async(c);
            }
        }
        self.shown = Some(next);
        self.applied = Some(next);
    }
}

fn changes(from: &Pointer, to: &Pointer) -> Vec<Change> {
    let mut out = Vec::new();
    if from.speed != to.speed {
        out.push(Change::Speed(to.speed));
    }
    if from.precision != to.precision {
        out.push(Change::Precision(to.precision));
    }
    if from.swapped != to.swapped {
        out.push(Change::Swapped(to.swapped));
    }
    if from.wheel_lines != to.wheel_lines {
        out.push(Change::WheelLines(to.wheel_lines));
    }
    if from.wheel_chars != to.wheel_chars {
        out.push(Change::WheelChars(to.wheel_chars));
    }
    if from.double_click_ms != to.double_click_ms {
        out.push(Change::DoubleClick(to.double_click_ms));
    }
    if from.repeat_delay != to.repeat_delay {
        out.push(Change::RepeatDelay(to.repeat_delay));
    }
    if from.repeat_rate != to.repeat_rate {
        out.push(Change::RepeatRate(to.repeat_rate));
    }
    out
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p_theme = st.palette;
    st.mouse.ensure_loaded();
    let Some(s) = st.mouse.shown else {
        return div().into_any_element();
    };

    let mut pointer_rows: Vec<AnyElement> = Vec::new();
    pointer_rows.push(slider_row::show(
        "mouse-speed-sl",
        1,
        "Pointer speed",
        p::fraction(s.speed, p::SPEED_RANGE),
        &format!("{} of 20", s.speed),
        &p_theme,
        {
            let v = view.clone();
            move |f, _, cx| {
                v.update(cx, |this, cx| {
                    if let Some(mut cur) = this.st.mouse.shown {
                        cur.speed = p::value_at(f, p::SPEED_RANGE);
                        this.st.mouse.commit(cur);
                        cx.notify();
                    }
                });
            }
        },
    ));
    pointer_rows.push(
        page::row(
            "Enhance pointer precision",
            "",
            page::toggle("mouse-prec-tog", s.precision, false, &p_theme, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        if let Some(mut cur) = this.st.mouse.shown {
                            cur.precision = on;
                            this.st.mouse.commit(cur);
                            cx.notify();
                        }
                    });
                }
            }),
            &p_theme,
        )
        .into_any_element(),
    );

    let buttons_rows: Vec<AnyElement> = vec![
        page::row(
            "Primary button",
            "",
            page::segmented(
                "mouse-primary-btn",
                s.swapped,
                &[(false, "Left"), (true, "Right")],
                &p_theme,
                {
                    let v = view.clone();
                    move |right, _, cx| {
                        v.update(cx, |this, cx| {
                            if let Some(mut cur) = this.st.mouse.shown {
                                cur.swapped = right;
                                this.st.mouse.commit(cur);
                                cx.notify();
                            }
                        });
                    }
                },
            ),
            &p_theme,
        )
        .into_any_element(),
        slider_row::show(
            "mouse-dbl-sl",
            2,
            "Double-click speed",
            p::fraction(s.double_click_ms, p::DOUBLE_CLICK_RANGE),
            &format!("{} ms", s.double_click_ms),
            &p_theme,
            {
                let v = view.clone();
                move |f, _, cx| {
                    v.update(cx, |this, cx| {
                        if let Some(mut cur) = this.st.mouse.shown {
                            cur.double_click_ms = (p::value_at(f, p::DOUBLE_CLICK_RANGE) + 5) / 10 * 10;
                            this.st.mouse.commit(cur);
                            cx.notify();
                        }
                    });
                }
            },
        ),
    ];

    let page_scroll = s.wheel_lines == p::WHEEL_PAGE;
    let wheel_at = if page_scroll {
        0.15
    } else {
        p::fraction(s.wheel_lines, LINES_SHOWN)
    };
    let wheel_rows: Vec<AnyElement> = vec![
        slider_row::show(
            "mouse-lines-sl",
            3,
            "Lines to scroll at a time",
            wheel_at,
            &p::wheel_label(s.wheel_lines),
            &p_theme,
            {
                let v = view.clone();
                move |f, _, cx| {
                    v.update(cx, |this, cx| {
                        if let Some(mut cur) = this.st.mouse.shown {
                            cur.wheel_lines = p::value_at(f, LINES_SHOWN);
                            this.st.mouse.commit(cur);
                            cx.notify();
                        }
                    });
                }
            },
        ),
        page::row(
            "Scroll one screen at a time",
            "",
            page::toggle("mouse-page-scroll", page_scroll, false, &p_theme, {
                let v = view.clone();
                move |on, _, cx| {
                    v.update(cx, |this, cx| {
                        if let Some(mut cur) = this.st.mouse.shown {
                            cur.wheel_lines = if on { p::WHEEL_PAGE } else { 3 };
                            this.st.mouse.commit(cur);
                            cx.notify();
                        }
                    });
                }
            }),
            &p_theme,
        )
        .into_any_element(),
        slider_row::show(
            "mouse-chars-sl",
            4,
            "Characters to scroll sideways",
            p::fraction(s.wheel_chars, LINES_SHOWN),
            &format!("{} characters", s.wheel_chars),
            &p_theme,
            {
                let v = view.clone();
                move |f, _, cx| {
                    v.update(cx, |this, cx| {
                        if let Some(mut cur) = this.st.mouse.shown {
                            cur.wheel_chars = p::value_at(f, LINES_SHOWN);
                            this.st.mouse.commit(cur);
                            cx.notify();
                        }
                    });
                }
            },
        ),
    ];

    let kb_rows: Vec<AnyElement> = vec![
        slider_row::show(
            "kb-delay-sl",
            5,
            "Repeat delay",
            p::fraction(s.repeat_delay, (0, p::DELAY_STEPS - 1)),
            &format!("{} ms", p::delay_ms(s.repeat_delay)),
            &p_theme,
            {
                let v = view.clone();
                move |f, _, cx| {
                    v.update(cx, |this, cx| {
                        if let Some(mut cur) = this.st.mouse.shown {
                            cur.repeat_delay = p::value_at(f, (0, p::DELAY_STEPS - 1));
                            this.st.mouse.commit(cur);
                            cx.notify();
                        }
                    });
                }
            },
        ),
        slider_row::show(
            "kb-rate-sl",
            6,
            "Repeat rate",
            p::fraction(s.repeat_rate, (0, p::RATE_STEPS - 1)),
            &p::rate_label(s.repeat_rate),
            &p_theme,
            move |f, _, cx| {
                view.update(cx, |this, cx| {
                    if let Some(mut cur) = this.st.mouse.shown {
                        cur.repeat_rate = p::value_at(f, (0, p::RATE_STEPS - 1));
                        this.st.mouse.commit(cur);
                        cx.notify();
                    }
                });
            },
        ),
    ];

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(page::group("Pointer", pointer_rows, &p_theme))
        .child(page::group("Buttons", buttons_rows, &p_theme))
        .child(page::group("Wheel", wheel_rows, &p_theme))
        .child(page::group("Keyboard", kb_rows, &p_theme))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> Pointer {
        Pointer {
            speed: 10,
            precision: true,
            swapped: false,
            wheel_lines: 3,
            wheel_chars: 3,
            double_click_ms: 500,
            repeat_delay: 1,
            repeat_rate: 31,
        }
    }

    #[test]
    fn nothing_moved_means_no_calls() {
        assert!(changes(&base(), &base()).is_empty());
    }

    #[test]
    fn only_what_moved_is_written() {
        let to = Pointer {
            speed: 12,
            swapped: true,
            ..base()
        };
        assert_eq!(changes(&base(), &to), vec![Change::Speed(12), Change::Swapped(true)]);
    }
}
