//! Settings window (`SettingsView`): Guesthouse GPUI chrome with a `44 px` frameless
//! titlebar, the shared collapsible `244 px` sidebar (`shellman_gpui::sidebar`), the search box in the title bar, and scrollable centered
//! section column (`820 px` max width).

use crate::instance::Instance;
use crate::page;
use crate::search::{self, Hit};
use crate::sections::Section;
use crate::state::State;
use gpui::{
    div, px, AnyElement, App, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, ScrollHandle, StatefulInteractiveElement,
    Styled, Window,
};
use shellman_gpui::sidebar::{render_sidebar, SidebarHead, SidebarItem, SidebarSection};
use shellman_gpui::titlebar::{caption_buttons, main_bar, page_title, search_pill};
use shellman_gpui::TextField;
use shellman_ui::appearance::{Appearance, RailApp};
use std::rc::Rc;
use std::time::Duration;

const COLUMN_MAX: f32 = 820.0;
const PAGE_PAD: f32 = 32.0;
const SEARCH_W: f32 = 260.0;
const TICK_INTERVAL: Duration = Duration::from_millis(120);

pub struct SettingsView {
    pub st: State,
    pub section: Section,
    pub search_field: Entity<TextField>,
    watcher: shellman_core::watch::Watcher,
    reload_due: bool,
    scroll: ScrollHandle,
    _instance: Instance,
}

impl SettingsView {
    pub fn new(
        look: Appearance,
        instance: Instance,
        page: Option<Section>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut st = State::new(look);
        st.apply_look();
        let watcher = shellman_core::watch::Watcher::headless_quick();
        if let Some(dir) = shellman_core::config::config_dir() {
            watcher.set_dirs(vec![dir]);
        }
        let palette = st.palette;
        let search_field = cx.new(|cx| {
            let mut f = TextField::new("", "Search settings", palette, cx);
            f.set_bare(true);
            f
        });

        let view = Self {
            st,
            section: page.unwrap_or(Section::Appearance),
            search_field,
            watcher,
            reload_due: false,
            scroll: ScrollHandle::new(),
            _instance: instance,
        };

        let weak = cx.entity().downgrade();
        window
            .spawn(cx, async move |cx| loop {
                cx.background_executor().timer(TICK_INTERVAL).await;
                let mut alive = true;
                let _ = cx.update(|_, app| {
                    if let Some(entity) = weak.upgrade() {
                        entity.update(app, |this, cx| this.tick(cx));
                    } else {
                        alive = false;
                    }
                });
                if !alive {
                    break;
                }
            })
            .detach();

        view
    }

    pub fn navigate(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.section != section {
            self.section = section;
            self.st.open_dropdown = None;
            self.scroll.set_offset(gpui::point(px(0.), px(0.)));
            self.stop_inactive_workers();
            cx.notify();
        }
    }

    fn search_text(&self, cx: &Context<Self>) -> String {
        self.search_field.read(cx).text().to_owned()
    }

    fn go(&mut self, hit: Hit, cx: &mut Context<Self>) {
        self.search_field.update(cx, |f, cx| f.set_text("", cx));
        self.navigate(hit.section, cx);
    }

    fn sync_palette_to_fields(&mut self, cx: &mut Context<Self>) {
        let p = self.st.palette;
        self.search_field.update(cx, |f, _| f.set_palette(p));
        if let Some(fields) = &self.st.custom_hex_fields {
            for field in fields {
                field.update(cx, |f, _| f.set_palette(p));
            }
        }
    }

    fn stop_inactive_workers(&mut self) {
        if self.section != Section::Sound {
            self.st.sound.stop();
        }
        if self.section != Section::Display {
            self.st.display.stop();
        }
        if self.section != Section::Power {
            self.st.power.stop();
        }
        if self.section != Section::DateTime {
            self.st.datetime.stop();
        }
        if self.section != Section::Storage {
            self.st.storage.stop();
        }
        if self.section != Section::Updates {
            self.st.updates.stop();
        }
        if self.section != Section::Accessibility {
            self.st.access.stop();
        }
        if self.section != Section::Privacy {
            self.st.privacy.stop();
        }
        if self.section != Section::DefaultApps {
            self.st.default_apps.stop();
        }
        if self.section != Section::Mouse {
            self.st.mouse.stop();
        }
        if self.section != Section::Startup {
            self.st.startup.stop();
        }
        if self.section != Section::Apps {
            self.st.apps.stop();
        }
        if self.section != Section::Fonts {
            self.st.fonts.stop();
        }
        if self.section != Section::Terminal {
            self.st.terminal.stop();
        }
    }

    fn tick(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;

        if self.st.thumbs.poll() {
            changed = true;
        }

        if !self.watcher.poll().is_empty() {
            self.reload_due = true;
        }
        if self.reload_due && self.st.saver.idle() {
            self.reload_due = false;
            if self.st.reload() {
                self.sync_palette_to_fields(cx);
                changed = true;
            }
        }

        if let Some(section) = self._instance.requested.lock().ok().and_then(|mut r| r.take()) {
            self.section = section;
            self.st.open_dropdown = None;
            self.stop_inactive_workers();
            changed = true;
        }

        if shellman_gpui::follow_system(&self.st.look) {
            self.st.palette = shellman_gpui::Palette::current();
            self.sync_palette_to_fields(cx);
            changed = true;
        }

        // Poll whichever section or sub-view has active background work.
        if self.section == Section::Appearance && self.st.icons.poll() {
            changed = true;
        }
        if self.section == Section::Desktop {
            if self.st.desktop_pick.is_some()
                || self.st.widgets_view.testing.is_some()
                || self.st.widgets_view.finding.is_some()
            {
                changed = true;
            }
        }
        // The Launcher page's folder picker: frames keep coming to take its answer in.
        if self.section == Section::Launcher && self.st.launcher_pick.is_some() {
            changed = true;
        }
        match self.section {
            Section::Sound => {
                if self.st.sound.poll() {
                    changed = true;
                }
            }
            Section::Display => {
                if self.st.display.poll() || self.st.display.has_pending() {
                    changed = true;
                }
            }
            Section::Storage => {
                if self.st.storage.poll() {
                    changed = true;
                }
            }
            Section::DateTime => {
                if self.st.datetime.poll() {
                    changed = true;
                }
            }
            Section::Power => {
                if self.st.power.poll() {
                    changed = true;
                }
            }
            Section::Accessibility => {
                if self.st.access.poll() {
                    changed = true;
                }
            }
            Section::Privacy => {
                if self.st.privacy.poll() {
                    changed = true;
                }
            }
            Section::Updates => {
                if self.st.updates.poll() {
                    changed = true;
                }
            }
            Section::DefaultApps => {
                if self.st.default_apps.poll() {
                    changed = true;
                }
            }
            Section::Startup => {
                if self.st.startup.poll() {
                    changed = true;
                }
            }
            Section::Apps => {
                if self.st.apps.poll() {
                    changed = true;
                }
            }
            Section::Fonts => {
                if self.st.fonts.poll(cx) {
                    changed = true;
                }
            }
            Section::Terminal => {
                if self.st.terminal.poll() {
                    changed = true;
                }
            }
            _ => {}
        }

        if let Some(target) = self.st.goto.take() {
            self.section = target;
            self.st.open_dropdown = None;
            self.stop_inactive_workers();
            changed = true;
        }

        if changed {
            cx.notify();
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let ks = &event.keystroke;
        if ks.modifiers.control && ks.key.eq_ignore_ascii_case("f") {
            let fh = self.search_field.read(cx).focus_handle(cx);
            fh.focus(window, cx);
            return;
        }
        if ks.key == "escape" {
            if self.st.open_dropdown.is_some() {
                self.st.open_dropdown = None;
                cx.notify();
                return;
            }
            if !self.search_text(cx).is_empty() {
                self.search_field.update(cx, |f, cx| f.set_text("", cx));
                cx.notify();
            }
            return;
        }
        if ks.key == "enter" {
            let q = self.search_text(cx);
            if !q.trim().is_empty() && self.search_field.read(cx).focus_handle(cx).is_focused(window) {
                if let Some(hit) = search::find(&q).first().copied() {
                    self.go(hit, cx);
                }
            }
        }
    }

    fn render_results(&self, query: &str, cx: &mut Context<Self>) -> AnyElement {
        let p = &self.st.palette;
        let hits = search::find(query);
        let view = cx.entity();
        let mut rows: Vec<AnyElement> = Vec::new();
        if hits.is_empty() {
            rows.push(page::muted_row("Nothing in Settings matches that.", p));
        } else {
            for (i, hit) in hits.into_iter().enumerate() {
                let best = i == 0;
                let view_click = view.clone();
                let row_inner = div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .text_size(px(13.5))
                            .text_color(p.text)
                            .child(hit.label()),
                    );
                let row_inner = if best {
                    row_inner.child(div().text_size(px(12.)).text_color(p.muted).child("Enter"))
                } else {
                    row_inner
                };
                rows.push(
                    page::item(("search-hit", i), best, row_inner, p)
                        .on_click(move |_, _, cx| {
                            view_click.update(cx, |this, cx| this.go(hit, cx));
                        })
                        .into_any_element(),
                );
            }
        }
        page::group("Search results", rows, p).into_any_element()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.stop_inactive_workers();
        let p = self.st.palette;
        let is_maximized = window.is_maximized();
        let narrow = f32::from(window.viewport_size().width) < 760.0;
        let user_folded = self.st.look.rail_folded(RailApp::Settings);
        let collapsed = narrow || user_folded;
        let query = self.search_text(cx);
        let searching = !query.trim().is_empty();

        let glyph_strs: Vec<String> = Section::ALL.iter().map(|s| s.glyph().to_string()).collect();
        let item = |i: usize| {
            let s = Section::ALL[i];
            SidebarItem { id: s.slug(), glyph: glyph_strs[i].as_str(), label: s.label(), active: !searching && s == self.section }
        };
        // Section::ALL's order, in groups: the look, the PC, Windows' own, and the shell's parts.
        let groups: [(&str, std::ops::Range<usize>); 4] =
            [("Personalize", 0..2), ("System", 2..8), ("Windows", 8..15), ("Shell", 15..Section::ALL.len())];
        let sections: Vec<SidebarSection<'_>> = groups
            .iter()
            .map(|(title, range)| SidebarSection { title: Some(title), items: range.clone().map(item).collect() })
            .collect();

        let view = cx.entity();
        let view_nav = view.clone();
        let view_fold = view.clone();
        let on_toggle: Option<Rc<dyn Fn(&mut Window, &mut App)>> = (!narrow).then(|| {
            Rc::new(move |_: &mut Window, cx: &mut App| {
                view_fold.update(cx, |this, cx| {
                    let folded = this.st.look.rail_folded(RailApp::Settings);
                    this.st.look.fold_rail(RailApp::Settings, !folded);
                    this.st.save_look();
                    cx.notify();
                });
            }) as Rc<dyn Fn(&mut Window, &mut App)>
        });

        let sidebar = render_sidebar(
            SidebarHead { title: "Settings", on_toggle },
            &sections,
            collapsed,
            &p,
            move |idx, _, cx| {
                let target = Section::ALL[idx];
                view_nav.update(cx, |this, cx| {
                    this.search_field.update(cx, |f, cx| f.set_text("", cx));
                    this.navigate(target, cx);
                });
            },
            None,
        );

        let search_focused = self.search_field.read(cx).is_focused(window);
        let titlebar = main_bar(
            Some(page_title(if searching { "Search" } else { self.section.label() }, &p).into_any_element()),
            Some(search_pill(self.search_field.clone(), SEARCH_W, search_focused, &p).into_any_element()),
            caption_buttons(true, is_maximized, true, &p),
            &p,
        );

        let body_el = if searching {
            self.render_results(&query, cx)
        } else {
            let section = self.section;
            div()
                .w_full()
                .flex()
                .flex_col()
                .child(page::heading(section.label(), "", &p))
                .child(section.show(&mut self.st, view.clone(), window, cx))
                .into_any_element()
        };

        if let Some(target) = self.st.goto.take() {
            self.section = target;
            self.st.open_dropdown = None;
            self.stop_inactive_workers();
            cx.notify();
        }

        let scroll_area = div()
            .id("settings-scroll")
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h(px(0.))
            .w_full()
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .max_w(px(COLUMN_MAX + 2.0 * PAGE_PAD))
                    .mx_auto()
                    .px(px(PAGE_PAD))
                    .pt(px(8.))
                    .pb(px(36.))
                    .child(body_el),
            );

        let right_pane = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(p.bg)
            .flex()
            .flex_col()
            .child(titlebar)
            .child(scroll_area);

        div()
            .size_full()
            .flex()
            .font_family("Segoe UI")
            .text_color(p.text)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(sidebar)
            .child(right_pane)
    }
}
