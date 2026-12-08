//! Apps: installed programs, search, sort, Uninstall/Modify actions, and custom icon choices.

use crate::app::SettingsView;
use crate::page;
use crate::pick::{self, Pick};
use crate::state::State;
use gpui::{div, img, px, AnyElement, AppContext, Context, Entity, IntoElement, ParentElement, Styled, Window};
use shellman_core::icon_pack::{self, IconSettings};
use shellman_core::installed::app::{App, Kind};
use shellman_core::installed::list::{self, Sort};
use shellman_core::installed::worker::{AppsPage, Do, Page};
use shellman_gpui::theme::Palette;
use shellman_gpui::TextField;
use shellman_ui::theme::glyph;
use std::sync::Arc;

const ICON: f32 = 28.0;

pub struct AppsView {
    handle: Option<AppsPage>,
    page: Page,
    loaded: bool,
    query: String,
    sort: Sort,
    confirm: Option<String>,
    shown: Vec<usize>,
    shown_for: Option<(Arc<Vec<App>>, String, Sort)>,
    icon_menu: Option<String>,
    icon_pick: Option<(String, Pick)>,
    icons: IconSettings,
    icons_generation: u64,
    note: Option<String>,
    search_field: Option<Entity<TextField>>,
}

impl Default for AppsView {
    fn default() -> Self {
        Self {
            handle: None,
            page: Page::default(),
            loaded: false,
            query: String::new(),
            sort: Sort::Name,
            confirm: None,
            shown: Vec::new(),
            shown_for: None,
            icon_menu: None,
            icon_pick: None,
            icons: IconSettings::default(),
            icons_generation: 0,
            note: None,
            search_field: None,
        }
    }
}

fn icon_keys(app: &App) -> Vec<String> {
    let mut keys = vec![app.id.clone()];
    if let Kind::Packaged { full_name, .. } = &app.kind {
        let parts: Vec<&str> = full_name.split('_').collect();
        if let (Some(name), Some(publisher)) = (parts.first(), parts.last()) {
            keys.push(format!("{name}_{publisher}"));
        }
    }
    if let Some(exe) = app
        .icon
        .as_ref()
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
    {
        keys.push(exe.to_string_lossy().to_string());
    }
    keys
}

#[derive(Clone, Copy)]
enum IconChoice {
    Original,
    Pack,
}

impl AppsView {
    pub fn stop(&mut self) {
        if self.handle.take().is_some() {
            *self = Self {
                query: std::mem::take(&mut self.query),
                sort: self.sort,
                search_field: self.search_field.take(),
                ..Self::default()
            };
        }
    }

    fn start(&mut self, cx: &mut Context<SettingsView>, palette: Palette) {
        if self.handle.is_none() {
            self.handle = Some(AppsPage::start(Arc::new(|| {})));
        }
        if self.search_field.is_none() {
            let init = self.query.clone();
            self.search_field = Some(cx.new(|cx| TextField::new(init, "Search apps", palette, cx)));
        }
    }

    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        if let Some(page) = self.handle.as_ref().and_then(AppsPage::take) {
            self.page = page;
            self.loaded = true;
            changed = true;
        }
        let generation = icon_pack::generation();
        if generation != self.icons_generation {
            self.icons_generation = generation;
            self.icons = icon_pack::current_settings();
            changed = true;
        }
        let answer = self
            .icon_pick
            .as_mut()
            .and_then(|(id, pick)| pick.poll().map(|choice| (id.clone(), choice)));
        if let Some((id, choice)) = answer {
            self.icon_pick = None;
            changed = true;
            if let (Some(image), Some(app)) = (choice, self.page.apps.iter().find(|a| a.id == id)) {
                for key in icon_keys(app) {
                    self.icons.set_override(&key, &image.to_string_lossy());
                }
                self.icons.save();
            }
        }
        changed
    }

    fn set_icon(&mut self, app: &App, choice: IconChoice) {
        for key in icon_keys(app) {
            match choice {
                IconChoice::Original => self.icons.use_original(&key),
                IconChoice::Pack => self.icons.use_pack(&key),
            }
        }
        self.icons.save();
    }

    fn customised(&self, app: &App) -> bool {
        let keys: Vec<String> = icon_keys(app)
            .iter()
            .map(|k| icon_pack::settings::key(k))
            .collect();
        self.icons.override_for(&keys).is_some() || self.icons.is_skipped(&keys)
    }

    fn refresh_shown(&mut self) {
        let same = self
            .shown_for
            .as_ref()
            .is_some_and(|(a, q, s)| Arc::ptr_eq(a, &self.page.apps) && *q == self.query && *s == self.sort);
        if !same {
            self.shown = list::view(&self.page.apps, &self.query, self.sort);
            self.shown_for = Some((self.page.apps.clone(), self.query.clone(), self.sort));
        }
    }
}

pub fn show(
    st: &mut State,
    view: Entity<SettingsView>,
    _window: &mut Window,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let p = st.palette;
    let accent = st.accent_rgb();
    st.apps.start(cx, p);
    st.apps.poll();

    if !st.apps.loaded {
        return page::group("", vec![page::muted_row("Reading the installed apps...", &p)], &p)
            .into_any_element();
    }

    if let Some(sf) = &st.apps.search_field {
        let q = sf.read(cx).text().to_owned();
        if q != st.apps.query {
            st.apps.query = q;
        }
    }
    st.apps.refresh_shown();

    let sf = st.apps.search_field.clone().unwrap();
    let search_bar = div()
        .w_full()
        .h(px(36.))
        .px(px(10.))
        .rounded(px(8.))
        .bg(p.surface0)
        .border_1()
        .border_color(p.border)
        .flex()
        .items_center()
        .gap(px(8.))
        .child(page::icon_glyph(glyph::SEARCH, 14.0, p.muted))
        .child(div().flex_1().min_w_0().child(sf));

    let shown_count = st.apps.shown.len();
    let total_count = st.apps.page.apps.len();
    let mut count = if shown_count == total_count {
        format!("{shown_count} apps")
    } else {
        format!("{shown_count} of {total_count} apps")
    };
    if st.apps.page.reading_packaged {
        count.push_str("  \u{b7}  looking for Store apps...");
    }

    let v_sort = view.clone();
    let mut rows: Vec<AnyElement> = vec![
        page::row_with(search_bar).into_any_element(),
        page::row(
            "Sort by",
            &count,
            page::segmented(
                "apps-sort",
                st.apps.sort,
                &[(Sort::Name, "Name"), (Sort::Size, "Size"), (Sort::Date, "Install date")],
                &p,
                move |s, _, cx| {
                    v_sort.update(cx, |this, cx| {
                        this.st.apps.sort = s;
                        cx.notify();
                    });
                },
            ),
            &p,
        )
        .into_any_element(),
    ];

    for note in [&st.apps.page.notice, &st.apps.note].into_iter().flatten() {
        rows.push(page::muted_row(note, &p));
    }

    if st.apps.shown.is_empty() {
        rows.push(page::muted_row(
            if st.apps.query.trim().is_empty() {
                "No apps found."
            } else {
                "No app matches the search."
            },
            &p,
        ));
        return page::group("", rows, &p).into_any_element();
    }

    let apps_arc = st.apps.page.apps.clone();
    let shown_idx = st.apps.shown.clone();
    for (row_i, &app_idx) in shown_idx.iter().enumerate() {
        let app = &apps_arc[app_idx];
        let asking = st.apps.confirm.as_deref() == Some(app.id.as_str());
        let busy = st.apps.page.busy.contains(&app.id);
        let progress = st
            .apps
            .handle
            .as_ref()
            .and_then(|h| h.progress(&app.id));
        let icon_menu = st.apps.icon_menu.as_deref() == Some(app.id.as_str());
        let customised = st.apps.customised(app);

        let icon_img = st
            .thumbs
            .get_app(app.icon.as_deref(), &app.id, &app.name, false, accent);
        let icon_el = match icon_img {
            Some(image) => img(image).w(px(ICON)).h(px(ICON)).into_any_element(),
            None => page::icon_glyph(glyph::APP, 16.0, p.muted)
                .w(px(ICON))
                .h(px(ICON))
                .into_any_element(),
        };

        let (title, sub) = if asking {
            (
                format!("Uninstall {}?", app.name),
                "This starts the program's own uninstaller.".to_owned(),
            )
        } else if icon_menu {
            (
                format!("Icon for {}", app.name),
                "Choose an image, or show the app's own icon.".to_owned(),
            )
        } else if busy {
            let what = match progress {
                Some(pct) => format!("Removing... {pct}%"),
                None => "Waiting for the program to finish...".to_owned(),
            };
            (app.name.clone(), what)
        } else {
            (app.name.clone(), app.detail())
        };

        let mut actions = div().flex_shrink_0().flex().items_center().gap(px(8.));
        if asking {
            let app_c = app.clone();
            let v_un = view.clone();
            let v_ca = view.clone();
            actions = actions
                .child(page::action_button(
                    ("app-uninst-go", row_i),
                    "Uninstall",
                    false,
                    true,
                    true,
                    &p,
                    move |_, cx| {
                        let a = app_c.clone();
                        v_un.update(cx, |this, cx| {
                            this.st.apps.confirm = None;
                            if let Some(h) = &this.st.apps.handle {
                                h.act(&a, Do::Uninstall);
                            }
                            cx.notify();
                        });
                    },
                ))
                .child(page::action_button(
                    ("app-uninst-ca", row_i),
                    "Cancel",
                    false,
                    false,
                    true,
                    &p,
                    move |_, cx| {
                        v_ca.update(cx, |this, cx| {
                            this.st.apps.confirm = None;
                            cx.notify();
                        });
                    },
                ));
        } else if icon_menu {
            let app_id = app.id.clone();
            let app_orig = app.clone();
            let app_pack = app.clone();
            let v_ch = view.clone();
            let v_or = view.clone();
            let v_pk = view.clone();
            let v_cl = view.clone();
            actions = actions.child(page::action_button(
                ("app-icon-chg", row_i),
                "Change icon...",
                false,
                false,
                true,
                &p,
                move |_, cx| {
                    let id = app_id.clone();
                    v_ch.update(cx, |this, cx| {
                        match Pick::start(shellman_pick::Mode::Open, "Choose an icon", pick::image_types()) {
                            Ok(pick) => {
                                this.st.apps.icon_menu = None;
                                this.st.apps.icon_pick = Some((id, pick));
                            }
                            Err(e) => this.st.apps.note = Some(e),
                        }
                        cx.notify();
                    });
                },
            ));
            if customised {
                actions = actions.child(page::action_button(
                    ("app-icon-pk", row_i),
                    "Use pack",
                    false,
                    false,
                    true,
                    &p,
                    move |_, cx| {
                        let a = app_pack.clone();
                        v_pk.update(cx, |this, cx| {
                            this.st.apps.icon_menu = None;
                            this.st.apps.set_icon(&a, IconChoice::Pack);
                            cx.notify();
                        });
                    },
                ));
            }
            actions = actions
                .child(page::action_button(
                    ("app-icon-or", row_i),
                    "Use original",
                    false,
                    false,
                    true,
                    &p,
                    move |_, cx| {
                        let a = app_orig.clone();
                        v_or.update(cx, |this, cx| {
                            this.st.apps.icon_menu = None;
                            this.st.apps.set_icon(&a, IconChoice::Original);
                            cx.notify();
                        });
                    },
                ))
                .child(page::action_button(
                    ("app-icon-cl", row_i),
                    "Cancel",
                    false,
                    false,
                    true,
                    &p,
                    move |_, cx| {
                        v_cl.update(cx, |this, cx| {
                            this.st.apps.icon_menu = None;
                            cx.notify();
                        });
                    },
                ));
        } else if !busy {
            let id_ic = app.id.clone();
            let v_ic = view.clone();
            actions = actions.child(page::action_button(
                ("app-ic-open", row_i),
                "Icon",
                false,
                false,
                true,
                &p,
                move |_, cx| {
                    let id = id_ic.clone();
                    v_ic.update(cx, |this, cx| {
                        this.st.apps.confirm = None;
                        this.st.apps.note = None;
                        this.st.apps.icon_menu = Some(id);
                        cx.notify();
                    });
                },
            ));
            if app.modify().is_some() {
                let app_m = app.clone();
                let v_m = view.clone();
                actions = actions.child(page::action_button(
                    ("app-mod", row_i),
                    "Modify",
                    false,
                    false,
                    true,
                    &p,
                    move |_, cx| {
                        let a = app_m.clone();
                        v_m.update(cx, |this, _| {
                            if let Some(h) = &this.st.apps.handle {
                                h.act(&a, Do::Modify);
                            }
                        });
                    },
                ));
            }
            if app.uninstall().is_some() {
                let id_u = app.id.clone();
                let v_u = view.clone();
                actions = actions.child(page::action_button(
                    ("app-un", row_i),
                    "Uninstall",
                    false,
                    false,
                    true,
                    &p,
                    move |_, cx| {
                        let id = id_u.clone();
                        v_u.update(cx, |this, cx| {
                            this.st.apps.confirm = Some(id);
                            cx.notify();
                        });
                    },
                ));
            }
        }

        let content = div()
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
                                    .text_color(p.text)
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
                                    .child(sub),
                            ),
                    ),
            )
            .child(actions);

        rows.push(page::item(("apps-row", row_i), false, content, &p).into_any_element());
    }

    page::group("", rows, &p).into_any_element()
}

#[allow(dead_code)]
fn visible_range(clip_top: f32, clip_bottom: f32, top: f32, stride: f32, n: usize) -> std::ops::Range<usize> {
    let first = (((clip_top - top) / stride).floor().max(0.0) as usize).min(n);
    let last = ((((clip_bottom - top) / stride).ceil().max(0.0) as usize) + 1).min(n);
    first..last.max(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_rows_in_view_are_drawn() {
        let r = visible_range(400.0, 900.0, 100.0, 60.0, 100);
        assert_eq!(r, 5..15);
        assert!(r.len() <= 12);
    }

    #[test]
    fn the_range_is_kept_inside_the_list() {
        assert_eq!(visible_range(0.0, 5000.0, 100.0, 60.0, 10), 0..10);
        assert_eq!(visible_range(10_000.0, 10_500.0, 0.0, 60.0, 10), 10..10);
        assert_eq!(visible_range(0.0, 50.0, 200.0, 60.0, 10), 0..1);
        assert_eq!(visible_range(0.0, 100.0, 0.0, 60.0, 0), 0..0);
    }
}
