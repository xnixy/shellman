//! Startup apps: programs that start at sign-in, with their icons and enable switches.

use crate::app::SettingsView;
use crate::page;
use crate::state::State;
use gpui::{div, img, px, AnyElement, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::startup::rows::Row;
use shellman_core::startup::worker::{Page, StartupPage};
use shellman_ui::theme::glyph;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Default)]
pub struct StartupView {
    handle: Option<StartupPage>,
    page: Page,
    loaded: bool,
    /// Optimistic switch states keyed by `Row::key()`.
    optimistic: HashMap<String, bool>,
}

impl StartupView {
    pub fn stop(&mut self) {
        if self.handle.take().is_some() {
            *self = Self::default();
        }
    }

    fn start(&mut self) {
        if self.handle.is_none() {
            self.handle = Some(StartupPage::start(Arc::new(|| {})));
        }
    }

    pub fn poll(&mut self) -> bool {
        let Some(page) = self.handle.as_ref().and_then(StartupPage::take) else {
            return false;
        };
        self.page = page;
        self.loaded = true;
        self.optimistic.clear();
        true
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    _cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    let accent = st.accent_rgb();
    st.startup.start();
    st.startup.poll();

    if !st.startup.loaded {
        return page::group(
            "Startup apps",
            vec![page::muted_row("Reading startup programs...", &p)],
            &p,
        )
        .into_any_element();
    }

    let mut rows: Vec<AnyElement> = Vec::new();
    if let Some(notice) = &st.startup.page.notice {
        rows.push(page::note_row(notice, Some(false), &p));
    }

    if st.startup.page.rows.is_empty() {
        rows.push(page::muted_row("No startup programs found.", &p));
    } else {
        let list: Vec<Row> = st.startup.page.rows.clone();
        for (i, r) in list.iter().enumerate() {
            let key = r.key();
            let on = st
                .startup
                .optimistic
                .get(&key)
                .copied()
                .unwrap_or(r.item.enabled);
            let icon_img = r
                .exe
                .as_ref()
                .filter(|_| !r.missing)
                .and_then(|path| st.thumbs.get_exe(path, false, accent));
            let icon_el = match icon_img {
                Some(image) => img(image).w(px(26.)).h(px(26.)).into_any_element(),
                None => page::icon_glyph(glyph::APP, 16.0, p.muted)
                    .w(px(26.))
                    .h(px(26.))
                    .into_any_element(),
            };
            let title = if r.missing {
                format!("{}  (Missing)", r.title)
            } else {
                r.title.clone()
            };
            let title_color = if r.missing || !on { p.muted } else { p.text };

            let item = r.item.clone();
            let key_clone = key.clone();
            let v = view.clone();
            let sw = page::toggle(("startup-tog", i), on, r.item.area().is_none(), &p, move |next_on, _, cx| {
                v.update(cx, |this, cx| {
                    this.st.startup.optimistic.insert(key_clone.clone(), next_on);
                    if let Some(h) = &this.st.startup.handle {
                        h.set_enabled(&item, next_on);
                    }
                    cx.notify();
                });
            });

            let line = div()
                .w_full()
                .py(px(4.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .child(icon_el)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(13.5))
                                        .text_color(title_color)
                                        .overflow_x_hidden()
                                        .whitespace_nowrap()
                                        .child(title),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(p.muted)
                                        .overflow_x_hidden()
                                        .whitespace_nowrap()
                                        .child(r.detail()),
                                ),
                        ),
                )
                .child(div().flex_shrink_0().child(sw));

            rows.push(page::item(("startup-row", i), false, line, &p).into_any_element());
        }
    }

    page::group("Startup apps", rows, &p).into_any_element()
}
