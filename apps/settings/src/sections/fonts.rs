//! Fonts: the font Windows uses everywhere, with status, live tabs, and command bar.

use super::fonts_logic::{self, Offer, Tab};
use super::fonts_view::{Confirm, FontsView};
use super::{fonts_list, fonts_tabs, Section};
use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, px, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_gpui::components::pill_badge;
use shellman_gpui::theme::{Palette, Tone};
use shellman_sysfont::{settings, system};

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    st.fonts.start(cx, p);
    st.fonts.poll(cx);

    if let Some(sf) = &st.fonts.search_field {
        let q = sf.read(cx).text().to_owned();
        if q != st.fonts.query {
            st.fonts.query = q;
        }
    }

    let open_dropdown = st.open_dropdown.clone();
    let v = &mut st.fonts;

    let status_el = status_group(v, &p, view.clone(), &mut st.goto);

    let tab_opts = Tab::ALL.map(|t| (t, t.label()));
    let v_tab = view.clone();
    let tab_bar = div().pb(px(12.)).child(page::segmented(
        "fonts-tabs-seg",
        v.tab,
        &tab_opts,
        &p,
        move |tab, _, cx| {
            v_tab.update(cx, |this, cx| {
                this.st.fonts.tab = tab;
                this.st.open_dropdown = None;
                cx.notify();
            });
        },
    ));

    let body = match v.tab {
        Tab::Fonts => fonts_list::show(v, &p, view.clone(), cx),
        Tab::Preview => fonts_tabs::preview(v, &p, view.clone(), cx),
        Tab::Weights => fonts_tabs::weights(v, open_dropdown.as_deref(), &p, view.clone(), cx),
        Tab::Tune => fonts_tabs::tune(v, &p, view.clone(), cx),
        Tab::Coverage => fonts_tabs::coverage(v, &p, view.clone(), cx),
        Tab::Backups => fonts_tabs::backups(v, &p, view.clone(), cx),
    };

    let cmd = command_group(v, &p, view);

    div()
        .w_full()
        .flex()
        .flex_col()
        .child(status_el)
        .child(tab_bar)
        .child(body)
        .child(cmd)
        .into_any_element()
}

fn status_group(
    v: &mut FontsView,
    p: &Palette,
    view: Entity<SettingsView>,
    _goto: &mut Option<Section>,
) -> gpui::Div {
    let s = v.page.status.clone();
    let mut lines = Vec::new();
    if let Some(current) = &s.current {
        lines.push(format!("Since {}.", system::local_stamp(current.applied_at)));
    }
    if let Some(text) = &v.page.window_text {
        lines.push(format!("Window text uses {}.", text.faces().join(", ")));
    }

    let mut badges = div().flex().items_center().gap(px(6.));
    if s.restart_pending {
        badges = badges.child(pill_badge("Restart needed", Tone::Warn, p));
    }
    if settings::dry_run() {
        badges = badges.child(pill_badge("Dry run", Tone::Accent, p));
    }

    let mut rows: Vec<AnyElement> = vec![page::row(
        &fonts_logic::status_title(&s),
        &lines.join("  "),
        badges,
        p,
    )
    .into_any_element()];

    if s.restart_pending {
        rows.push(page::muted_row(
            "Restart later: Windows shows the change everywhere after its next restart. Until then some parts keep the font they had.",
            p,
        ));
    }
    if s.drift {
        rows.push(page::note_row(
            "Windows put Segoe UI back since the font was last changed, probably during an update.",
            Some(false),
            p,
        ));
    }

    let can_restore = s.current.is_some() || v.page.window_text_ours;
    if can_restore || s.drift || s.current.is_some() {
        if v.confirm == Some(Confirm::Restore) {
            let needs = if settings::dry_run() {
                "In this dry run only the stand-ins change."
            } else {
                "Windows asks for administrator rights; restart to finish."
            };
            let v_c = view.clone();
            let v_r = view;
            rows.push(
                page::row(
                    "Put Segoe UI back everywhere?",
                    needs,
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(page::action_button("fonts-rst-ca", "Cancel", false, false, true, p, move |_, cx| {
                            v_c.update(cx, |this, cx| {
                                this.st.fonts.confirm = None;
                                cx.notify();
                            });
                        }))
                        .child(page::action_button("fonts-rst-go", "Restore", false, true, true, p, move |_, cx| {
                            v_r.update(cx, |this, cx| {
                                this.st.fonts.run(Confirm::Restore);
                                cx.notify();
                            });
                        })),
                    p,
                )
                .into_any_element(),
            );
        } else {
            let busy = v.busy();
            let mut btns = div().flex().flex_wrap().items_center().gap(px(8.));
            if can_restore {
                let v_rs = view.clone();
                btns = btns.child(page::action_button(
                    "fonts-stat-rst",
                    "Restore Segoe UI",
                    true,
                    false,
                    !busy,
                    p,
                    move |_, cx| {
                        v_rs.update(cx, |this, cx| {
                            this.st.fonts.confirm = Some(Confirm::Restore);
                            cx.notify();
                        });
                    },
                ));
            }
            if s.drift {
                let v_ag = view.clone();
                btns = btns.child(page::action_button(
                    "fonts-stat-again",
                    "Apply again",
                    false,
                    false,
                    !busy,
                    p,
                    move |_, cx| {
                        v_ag.update(cx, |this, cx| {
                            this.st.fonts.apply_again();
                            cx.notify();
                        });
                    },
                ));
            }
            if s.current.is_some() {
                let v_app = view;
                btns = btns.child(page::action_button(
                    "fonts-stat-shellman",
                    "Use this font for shellman too",
                    false,
                    false,
                    true,
                    p,
                    move |_, cx| {
                        v_app.update(cx, |this, cx| {
                            this.st.goto = Some(Section::Appearance);
                            cx.notify();
                        });
                    },
                ));
            }
            rows.push(page::row_with(btns).into_any_element());
        }
    }

    page::group("", rows, p)
}

fn command_group(v: &FontsView, p: &Palette, view: Entity<SettingsView>) -> gpui::Div {
    let differs = v
        .family()
        .is_some_and(|f| v.settings.differs_from_applied(&f.name));
    let offer = fonts_logic::offer(v.family().map(|f| f.name.as_str()), &v.page.status, differs);

    let (msg_text, msg_color) = if let Some(job) = &v.page.job {
        let mut line = format!("{}: {}", job.what, job.stage);
        if let Some((done, total)) = job.progress {
            line.push_str(&format!(" {done} of {total}"));
        }
        (line, p.text)
    } else if v.confirm == Some(Confirm::Apply) {
        let needs = if settings::dry_run() {
            "Dry run: builds and checks every face, then changes only the stand-ins."
        } else if v.settings.layers.machine() {
            "Builds and checks every face, then Windows asks for administrator rights. Restart to finish."
        } else {
            "Window text changes at once."
        };
        (needs.to_owned(), p.text)
    } else if let Some(message) = &v.message {
        match message {
            Ok(t) => (t.clone(), p.text),
            Err(t) => (t.clone(), p.danger_text),
        }
    } else if let Some(err) = &v.page.catalog_error {
        (err.clone(), p.danger_text)
    } else if v.page.catalog.is_none() {
        ("Reading the installed fonts...".to_owned(), p.muted)
    } else {
        let what = match v.family() {
            Some(f) => format!(
                "{} for {}.",
                f.name,
                shellman_sysfont::plan::layers_summary(&v.settings.layers)
            ),
            None => "Choose a font on the Fonts tab.".to_owned(),
        };
        (what, p.muted)
    };

    let right_controls = if v.confirm == Some(Confirm::Apply) {
        let v_c = view.clone();
        let v_a = view;
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(page::action_button("fonts-cmd-cancel", "Cancel", false, false, true, p, move |_, cx| {
                v_c.update(cx, |this, cx| {
                    this.st.fonts.confirm = None;
                    cx.notify();
                });
            }))
            .child(page::action_button("fonts-cmd-apply", "Apply now", true, false, true, p, move |_, cx| {
                v_a.update(cx, |this, cx| {
                    this.st.fonts.run(Confirm::Apply);
                    cx.notify();
                });
            }))
    } else {
        let enabled = offer.enabled() && !v.busy() && v.page.catalog.is_some();
        let is_again = matches!(offer, Offer::Again(_));
        let v_go = view;
        div().child(page::action_button(
            "fonts-cmd-offer",
            &offer.label(),
            true,
            false,
            enabled,
            p,
            move |_, cx| {
                v_go.update(cx, |this, cx| {
                    if is_again {
                        this.st.fonts.apply_again();
                    } else {
                        this.st.fonts.confirm = Some(Confirm::Apply);
                    }
                    cx.notify();
                });
            },
        ))
    };

    page::group(
        "",
        vec![page::row_with(
            div()
                .w_full()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.5))
                        .text_color(msg_color)
                        .child(msg_text),
                )
                .child(div().flex_shrink_0().child(right_controls)),
        )
        .into_any_element()],
        p,
    )
}
