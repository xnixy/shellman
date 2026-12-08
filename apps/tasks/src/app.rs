//! The Task Manager GPUI root view: `43 px` frameless titlebar with Windows 11 Snap Layouts,
//! search + interval header bar, collapsible `240 px` Guesthouse sidebar, and live Processes /
//! Performance / Services views.

use crate::actions::Actions;
use crate::histories::Histories;
use crate::instance::Instance;
use crate::model::{Line, List};
use crate::{performance, processes, services};
use gpui::{
    div, px, AnyElement, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, ParentElement, Render, SharedString, StatefulInteractiveElement, Styled, Window,
};
use shellman_core::procs::end::Native;
use shellman_core::procs::native::NativeSource;
use shellman_core::procs::sampler::Sampler;
use shellman_core::procs::{Details, Key, System};
use shellman_core::watch::Watcher;
use shellman_gpui::components::segmented_control;
use shellman_gpui::sidebar::{render_sidebar, SidebarItem};
use shellman_gpui::text_field::TextField;
use shellman_gpui::theme::Palette;
use shellman_gpui::titlebar::{render_titlebar, TitlebarConfig};
use shellman_ui::appearance::{Appearance, RailApp};
use std::collections::HashMap;
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindowVisible};

const INTERVALS: [(u64, &str); 3] = [(500, "0.5 s"), (1000, "1 s"), (2000, "2 s")];
const START_INTERVAL: Duration = Duration::from_millis(1000);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Processes,
    Performance,
    Services,
}

impl Page {
    pub fn label(self) -> &'static str {
        match self {
            Page::Processes => "Processes",
            Page::Performance => "Performance",
            Page::Services => "Services",
        }
    }
}

pub struct State {
    pub list: List,
    pub actions: Actions,
    pub control: Native,
    pub histories: Histories,
    pub system: System,
    pub details: HashMap<Key, Details>,
    pub own_pid: u32,
    pub took: Duration,
    pub go_to: Option<Page>,
    pub clear_search: bool,
    pub services: services::Page,
    pub palette: Palette,
}

fn elevator() -> crate::actions::Elevator {
    std::sync::Arc::new(|keys| shellman_core::procs::end::end_elevated(&keys))
}

pub struct TasksView {
    pub(crate) page: Page,
    interval_ms: u64,
    search_field: Entity<TextField>,
    sampler: Sampler,
    look: Appearance,
    look_watch: Watcher,
    pub(crate) st: State,
    _instance: Instance,
    hwnd: isize,
}

impl TasksView {
    pub fn new(
        look: Appearance,
        palette: Palette,
        hwnd: isize,
        instance: Instance,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let paused = move || unsafe {
            let h = HWND(hwnd as *mut _);
            hwnd != 0 && (IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool())
        };
        let sampler = Sampler::start(NativeSource::new, START_INTERVAL, paused, || {});
        let start_page = match std::env::args().skip_while(|a| a != "--page").nth(1).as_deref() {
            Some("performance") => Page::Performance,
            Some("services") => Page::Services,
            _ => Page::Processes,
        };
        let look_watch = Watcher::headless_quick();
        if let Some(dir) = shellman_ui::appearance::file().and_then(|f| f.parent().map(|p| p.to_path_buf())) {
            look_watch.set_dirs(vec![dir]);
        }
        let search_field = cx.new(|cx| TextField::new("", "Search processes or services", palette, cx));

        let view = Self {
            page: start_page,
            interval_ms: 1000,
            search_field,
            sampler,
            look,
            look_watch,
            st: State {
                list: List::default(),
                actions: Actions::new(elevator()),
                control: Native,
                histories: Histories::default(),
                system: System::default(),
                details: HashMap::new(),
                own_pid: std::process::id(),
                took: Duration::ZERO,
                go_to: None,
                clear_search: false,
                services: services::Page::default(),
                palette,
            },
            _instance: instance,
            hwnd,
        };

        let weak = cx.entity().downgrade();
        window
            .spawn(cx, async move |cx| loop {
                cx.background_executor().timer(Duration::from_millis(200)).await;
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

    fn tick(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;

        if !self.look_watch.poll().is_empty() {
            let look = Appearance::load_or(self.look);
            if look != self.look {
                self.look = look;
                let _ = shellman_gpui::init_theme();
                self.st.palette = Palette::current();
                let palette = self.st.palette;
                self.search_field.update(cx, |f, cx| {
                    f.set_palette(palette);
                    cx.notify();
                });
                changed = true;
            }
        }

        if std::mem::take(&mut self.st.clear_search) {
            self.search_field.update(cx, |f, cx| f.set_text(String::new(), cx));
            changed = true;
        }
        if let Some(page) = self.st.go_to.take() {
            self.page = page;
            changed = true;
        }

        let query = self.search_field.read(cx).text().to_owned();
        if self.st.list.query != query {
            self.st.list.set_query(&query);
            changed = true;
        }

        if let Some(sample) = self.sampler.take() {
            self.st.histories.push(&sample.system);
            self.st.system = sample.system;
            self.st.took = sample.took;
            self.st.list.set_procs(sample.procs);
            self.st.actions.follow(&self.st.list);
            let alive = &self.st.list;
            self.st.details.retain(|k, _| alive.index(*k).is_some());
            changed = true;
        }

        self.st.actions.poll();

        if self.page == Page::Services {
            let minimised = unsafe {
                let h = HWND(self.hwnd as *mut _);
                self.hwnd != 0 && (IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool())
            };
            if self.st.services.tick(&query, self.sampler.interval(), minimised) {
                changed = true;
            }
        }

        if changed {
            cx.notify();
        }
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.modifiers.control && event.keystroke.key == "f" {
            let focus = self.search_field.read(cx).focus_handle(cx);
            window.focus(&focus);
            return;
        }
        if self.search_field.read(cx).focus_handle(cx).is_focused(window) {
            if event.keystroke.key == "escape" {
                self.search_field.update(cx, |f, cx| f.set_text(String::new(), cx));
                cx.notify();
            }
            return;
        }
        match self.page {
            Page::Processes => {
                let key = event.keystroke.key.as_str();
                let keys: Vec<Key> = self
                    .st
                    .list
                    .lines
                    .iter()
                    .filter_map(|l| match *l {
                        Line::Group { group, .. } => Some(self.st.list.procs[self.st.list.groups[group].root].key),
                        Line::Member { proc, .. } => Some(self.st.list.procs[proc].key),
                        _ => None,
                    })
                    .collect();
                if key == "up" || key == "down" {
                    let down = key == "down";
                    let at = self.st.list.selected.and_then(|s| keys.iter().position(|k| *k == s));
                    let next = match (at, down) {
                        (None, _) => keys.first(),
                        (Some(i), true) => keys.get(i + 1).or(keys.get(i)),
                        (Some(i), false) => keys.get(i.saturating_sub(1)),
                    };
                    self.st.list.select(next.copied());
                    cx.notify();
                    return;
                }
                let Some(sel) = self.st.list.selected else {
                    return;
                };
                let is_closed_group = |open: bool| {
                    self.st.list.groups.iter().any(|g| self.st.list.procs[g.root].key == sel && !g.members.is_empty())
                        && self.st.list.expanded.contains(&sel) == open
                };
                if (key == "right" && is_closed_group(false)) || (key == "left" && is_closed_group(true)) {
                    self.st.list.toggle(sel);
                    cx.notify();
                } else if key == "enter" {
                    self.st.list.toggle_details();
                    cx.notify();
                } else if key == "delete" {
                    self.st.actions.start(&self.st.list, crate::actions::Act::End, &self.st.control, self.st.own_pid);
                    cx.notify();
                }
            }
            Page::Services => {
                let key = event.keystroke.key.as_str();
                if (key == "up" || key == "down") && !self.st.services.rows.is_empty() {
                    let down = key == "down";
                    let page = &mut self.st.services;
                    let at = page.selected.as_deref().and_then(|name| page.rows.iter().position(|&i| page.all[i].name == name));
                    let next = match (at, down) {
                        (None, _) => 0,
                        (Some(i), true) => (i + 1).min(page.rows.len() - 1),
                        (Some(i), false) => i.saturating_sub(1),
                    };
                    page.selected = Some(page.all[page.rows[next]].name.clone());
                    cx.notify();
                }
            }
            Page::Performance => {}
        }
    }
}

impl Render for TasksView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.search_field.read(cx).text().to_owned();
        if self.st.list.query != query {
            self.st.list.set_query(&query);
        }

        let p = self.st.palette;
        let collapsed = self.look.rail_folded(RailApp::Tasks);
        let items = [
            SidebarItem { id: "processes", glyph: "\u{E8FD}", label: "Processes", active: self.page == Page::Processes },
            SidebarItem { id: "performance", glyph: "\u{E9D2}", label: "Performance", active: self.page == Page::Performance },
            SidebarItem { id: "services", glyph: "\u{E713}", label: "Services", active: self.page == Page::Services },
            SidebarItem { id: "startup", glyph: "\u{E7E8}", label: "Startup apps", active: false },
        ];

        let collapse_btn = div()
            .id("rail-collapse")
            .w_full()
            .h(px(32.))
            .rounded(px(7.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .cursor_pointer()
            .text_size(px(12.))
            .text_color(p.subtext)
            .hover(|s| s.bg(p.row_hover).text_color(p.text))
            .on_click(cx.listener(|this, _, _, cx| {
                this.look = Appearance::toggle_rail_saved(RailApp::Tasks, this.look);
                cx.notify();
            }))
            .child(
                div()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(12.))
                    .child(if collapsed { "\u{E76C}" } else { "\u{E76B}" }),
            )
            .child(if collapsed { SharedString::from("") } else { SharedString::from("Collapse") })
            .into_any_element();

        let side_view = cx.entity();
        let sidebar = render_sidebar(
            &items,
            collapsed,
            &p,
            move |idx: usize, _, cx| {
                side_view.update(cx, |this, cx| {
                    match idx {
                        0 => this.page = Page::Processes,
                        1 => this.page = Page::Performance,
                        2 => this.page = Page::Services,
                        3 => {
                            shellman_core::sibling::start_with("settings", &["--page", "startup"]);
                        }
                        _ => {}
                    }
                    cx.notify();
                });
            },
            Some(collapse_btn),
        );

        let mut header_right = div().flex().items_center().gap(px(10.));
        if matches!(self.page, Page::Processes | Page::Services) {
            header_right = header_right.child(div().w(px(260.)).child(self.search_field.clone()));
        }
        let interval_view = cx.entity();
        header_right = header_right.child(segmented_control(
            "tasks-interval",
            self.interval_ms,
            &INTERVALS,
            &p,
            move |ms: u64, _, cx| {
                interval_view.update(cx, |this, cx| {
                    this.interval_ms = ms;
                    this.sampler.set_interval(Duration::from_millis(ms));
                    cx.notify();
                });
            },
        ));

        let page_header = div()
            .w_full()
            .h(px(52.))
            .px(px(20.))
            .flex_shrink_0()
            .border_b_1()
            .border_color(p.border)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .text_size(px(18.))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_color(p.text)
                    .child(self.page.label()),
            )
            .child(header_right);

        let content: AnyElement = match self.page {
            Page::Processes => processes::render(&mut self.st, cx),
            Page::Performance => performance::render(&self.st),
            Page::Services => services::render(&mut self.st, cx),
        };

        let main_pane = div()
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .flex()
            .flex_col()
            .child(page_header)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .p(px(16.))
                    .flex()
                    .flex_col()
                    .child(content),
            );

        let titlebar = render_titlebar(
            TitlebarConfig {
                title: "Task Manager",
                subtitle: Some(self.page.label()),
                allow_maximize: true,
                close_enabled: true,
            },
            window.is_maximized(),
            &p,
        );

        div()
            .id("tasks-root")
            .on_key_down(cx.listener(Self::on_key_down))
            .w_full()
            .h_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .font_family("Segoe UI")
            .text_color(p.text)
            .child(titlebar)
            .child(
                div()
                    .flex_1()
                    .min_h(px(0.))
                    .w_full()
                    .flex()
                    .child(sidebar)
                    .child(main_pane),
            )
    }
}
