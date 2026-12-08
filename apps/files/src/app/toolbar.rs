//! The header bar across the pane: back and forward, the path as chips (the current folder lit
//! with the accent) in a field, the search field, the details switch, the view switch (or the
//! bin's buttons), the sort button, and Windows caption buttons flush in the corner.

use super::actions::Action;
use super::dnd::{self, Dest};
use super::geom::{pos2, vec2, Rect};
use super::plan::{self, Plan};
use super::popup::Anchor;
use super::tab::Loc;
use crate::settings::ViewMode;
use gpui::{
    canvas, div, px, rgb, AnyElement, Context, Focusable, InteractiveElement, IntoElement,
    MouseButton, ParentElement, SharedString, StatefulInteractiveElement, Styled, Window,
    WindowControlArea,
};
use shellman_core::fsops::Drive;
use shellman_gpui::Palette;
use shellman_ui::theme::{glyph, shape};
use std::path::{Path, PathBuf};

const TOGGLE_W: f32 = 76.0;
const TYPE_ZONE: f32 = 56.0;
const SEP_W: f32 = 16.0;
const CAPTION_W: f32 = 36.0;

fn round_btn(
    id: impl Into<SharedString>,
    g: char,
    enabled: bool,
    active: bool,
    p: &Palette,
) -> gpui::Stateful<gpui::Div> {
    let bg = if active { p.surface1 } else { p.surface0 };
    let fg = if !enabled {
        p.muted
    } else if active {
        p.text
    } else {
        p.subtext
    };
    let mut el = div()
        .id(id.into())
        .w(px(32.0))
        .h(px(32.0))
        .rounded(px(16.0))
        .bg(bg)
        .border_1()
        .border_color(if active { p.border_strong } else { p.border })
        .opacity(if enabled { 1.0 } else { 0.45 })
        .flex()
        .items_center()
        .justify_center()
        .font_family("Segoe Fluent Icons")
        .text_size(px(13.0))
        .text_color(fg)
        .child(g.to_string());
    if enabled {
        el = el.cursor_pointer().hover(|s| s.bg(p.surface1));
    }
    el
}

impl super::FilesView {
    pub(super) fn render_toolbar(
        &mut self,
        plan: &Plan,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let bin = self.app.tabs[self.app.active].loc == Loc::Bin;
        let t = if bin {
            plan::tools(plan.tools, super::bin::BUTTONS_W, super::bin::BUTTONS_LEAST_W)
        } else {
            plan::tools(plan.tools, TOGGLE_W, TOGGLE_W)
        };
        let tab = &self.app.tabs[self.app.active];
        let can_back = !tab.back.is_empty();
        let can_fwd = !tab.fwd.is_empty();

        let mut back = round_btn("nav-back", glyph::BACK, can_back, false, p);
        if can_back {
            back = back.on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.queue_action(Action::Back);
            }));
        }
        let mut fwd = round_btn("nav-fwd", glyph::FORWARD, can_fwd, false, p);
        if can_fwd {
            fwd = fwd.on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.queue_action(Action::Forward);
            }));
        }

        let path_el = self.render_path_bar(t.path.width(), p, window, cx);
        let search_el = self.render_search_box(t.search.width(), p, window, cx);

        let details_on = self.app.details_on() && (!self.app.narrow || self.app.details_alone);
        let info_btn = round_btn("details-toggle", glyph::INFO, true, details_on, p).on_click(
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.queue_action(Action::ToggleDetails);
            }),
        );

        let view_el = t.view.map(|r| {
            if bin {
                self.render_bin_buttons(r.width(), p, cx)
            } else {
                self.render_view_toggle(p, cx)
            }
        });

        let sort_btn = t.sort.map(|r| {
            round_btn("sort-menu-btn", glyph::SORT_DOWN, true, false, p).on_click(cx.listener(
                move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.app.open_sort_menu(Anchor::under(r));
                },
            ))
        });

        let is_maximized = window.is_maximized();
        let max_glyph = if is_maximized { "\u{E923}" } else { "\u{E922}" };
        let captions = div()
            .h_full()
            .flex()
            .items_center()
            .flex_shrink_0()
            .child(
                div()
                    .id("cap-min")
                    .w(px(CAPTION_W))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(10.0))
                    .text_color(p.subtext)
                    .window_control_area(WindowControlArea::Min)
                    .hover(|s| s.bg(p.row_hover).text_color(p.text))
                    .child("\u{E921}"),
            )
            .child(
                div()
                    .id("cap-max")
                    .w(px(CAPTION_W))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(10.0))
                    .text_color(p.subtext)
                    .window_control_area(WindowControlArea::Max)
                    .hover(|s| s.bg(p.row_hover).text_color(p.text))
                    .child(max_glyph),
            )
            .child(
                div()
                    .id("cap-close")
                    .w(px(CAPTION_W))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family("Segoe MDL2 Assets")
                    .text_size(px(10.0))
                    .text_color(p.subtext)
                    .window_control_area(WindowControlArea::Close)
                    .hover(|s| s.bg(rgb(0xC42B1C)).text_color(gpui::white()))
                    .child("\u{E8BB}"),
            );

        let mut tools = div()
            .flex_1()
            .h_full()
            .pl(px(super::plan::INSET))
            .pr(px(8.0))
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(div().flex().items_center().gap(px(6.0)).child(back).child(fwd))
            .child(path_el)
            .child(search_el)
            .child(info_btn);
        if let Some(v) = view_el {
            tools = tools.child(v);
        }
        if let Some(s) = sort_btn {
            tools = tools.child(s);
        }

        let drag_spacer = div()
            .w(px(20.0))
            .h_full()
            .flex_shrink_0()
            .window_control_area(WindowControlArea::Drag)
            .on_mouse_down(MouseButton::Left, |ev, window, cx| {
                cx.stop_propagation();
                if let Some(hwnd) = shellman_gpui::window::win32_hwnd(window) {
                    if ev.click_count == 2 {
                        shellman_gpui::window::toggle_maximize(hwnd);
                    } else {
                        shellman_gpui::window::begin_window_drag(hwnd);
                    }
                }
            });

        div()
            .h(px(shellman_ui::sheet::HEADER_H))
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .child(tools)
            .child(drag_spacer)
            .child(captions)
            .into_any_element()
    }

    fn render_view_toggle(&self, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let current = self.app.settings.view;
        let half = |id: &'static str, mode: ViewMode, g: char| {
            let active = current == mode;
            let fg = match (active, p.high_contrast) {
                (true, true) => p.on_accent,
                (true, false) => p.text,
                (false, _) => p.muted,
            };
            div()
                .id(id)
                .w(px(33.0))
                .h(px(26.0))
                .rounded(px(13.0))
                .bg(if active {
                    if p.high_contrast { p.accent } else { p.card }
                } else {
                    gpui::rgba(0x00000000)
                })
                .hover(|s| {
                    if active { s } else { s.bg(p.row_hover) }
                })
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .font_family("Segoe Fluent Icons")
                .text_size(px(13.0))
                .text_color(fg)
                .child(g.to_string())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.app.settings.view != mode {
                        this.queue_action(Action::SetView(mode));
                    }
                }))
        };
        div()
            .h(px(32.0))
            .w(px(TOGGLE_W))
            .px(px(3.0))
            .rounded(px(16.0))
            .bg(p.surface0)
            .border_1()
            .border_color(if p.high_contrast { p.text } else { p.border })
            .flex()
            .items_center()
            .justify_between()
            .child(half("view-list", ViewMode::List, glyph::VIEW_LIST))
            .child(half("view-grid", ViewMode::Grid, glyph::VIEW_GRID))
            .into_any_element()
    }

    fn render_search_box(
        &mut self,
        width: f32,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let title = self.app.tabs[self.app.active].loc.title();
        let search_entity = self.search_input.clone();
        search_entity.update(cx, |tf, _| {
            tf.set_palette(*p);
            tf.set_placeholder(format!("Search {title}"));
        });
        if std::mem::take(&mut self.app.focus_search) {
            let handle = search_entity.read(cx).focus_handle(cx);
            window.focus(&handle);
        }
        let focused = search_entity.read(cx).focus_handle(cx).is_focused(window);
        div()
            .id("search-box-wrap")
            .w(px(width))
            .h(px(32.0))
            .rounded(px(shape::FIELD))
            .bg(p.surface0)
            .border_1()
            .border_color(if focused { p.accent } else { p.border })
            .px(px(10.0))
            .flex()
            .items_center()
            .gap(px(6.0))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                div()
                    .font_family("Segoe Fluent Icons")
                    .text_size(px(12.0))
                    .text_color(p.muted)
                    .child(glyph::SEARCH.to_string()),
            )
            .child(div().flex_1().child(search_entity))
            .into_any_element()
    }

    fn render_path_bar(
        &mut self,
        width: f32,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let loc = self.app.tabs[self.app.active].loc.clone();
        if std::mem::take(&mut self.app.focus_path) && self.app.editing_path.is_none() {
            let initial = loc
                .dir()
                .map(|d| d.display().to_string())
                .unwrap_or_default();
            self.app.editing_path = Some(initial.clone());
            self.path_input.update(cx, |tf, cx| {
                tf.set_palette(*p);
                tf.set_text(initial, cx);
                tf.select_all(cx);
            });
            let handle = self.path_input.read(cx).focus_handle(cx);
            window.focus(&handle);
            self.path_was_focused = true;
        }

        if self.app.editing_path.is_some() {
            let path_entity = self.path_input.clone();
            path_entity.update(cx, |tf, _| tf.set_palette(*p));
            let is_focused = path_entity.read(cx).focus_handle(cx).is_focused(window);
            if self.path_was_focused && !is_focused {
                self.app.editing_path = None;
                self.path_was_focused = false;
            } else {
                if is_focused {
                    self.path_was_focused = true;
                }
                return div()
                    .id("path-edit-wrap")
                    .flex_1()
                    .min_w(px(width.min(80.0)))
                    .h(px(32.0))
                    .rounded(px(shape::FIELD))
                    .bg(p.surface0)
                    .border_1()
                    .border_color(p.accent)
                    .px(px(10.0))
                    .flex()
                    .items_center()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(div().flex_1().child(path_entity))
                    .into_any_element();
            }
        }

        let crumbs = self.app.crumbs(&loc);
        let last = crumbs.len().saturating_sub(1);
        let widths: Vec<f32> = crumbs
            .iter()
            .map(|(name, _)| (22.0 + name.chars().count() as f32 * 7.2).min(220.0))
            .collect();
        let budget = (width - TYPE_ZONE).max(60.0);
        let ellipsis_w = 28.0 + SEP_W;
        let mut used = 0.0;
        let mut first = crumbs.len();
        while first > 0 {
            let w = widths[first - 1] + if first - 1 < last { SEP_W } else { 0.0 };
            let more = if first > 1 { ellipsis_w } else { 0.0 };
            if used + w + more > budget && first < crumbs.len() {
                break;
            }
            used += w;
            first -= 1;
        }

        let mut bar = div()
            .id("path-crumbs-bar")
            .flex_1()
            .h(px(32.0))
            .rounded(px(shape::FIELD))
            .bg(p.surface0)
            .border_1()
            .border_color(if p.high_contrast { p.text } else { p.border })
            .hover(|s| s.bg(p.surface1))
            .px(px(6.0))
            .flex()
            .items_center()
            .gap(px(4.0))
            .overflow_hidden()
            .cursor_text()
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.app.focus_path = true;
                cx.notify();
            }));

        if first > 0 {
            bar = bar
                .child(
                    div()
                        .h(px(24.0))
                        .px(px(8.0))
                        .rounded(px(12.0))
                        .bg(p.surface1)
                        .flex()
                        .items_center()
                        .text_size(px(12.5))
                        .text_color(p.subtext)
                        .child("…"),
                )
                .child(div().text_size(px(12.0)).text_color(p.muted).child("/"));
        }

        for (i, (name, target)) in crumbs.into_iter().enumerate().skip(first) {
            let is_last = i == last;
            let t_click = target.clone();
            let t_mid = target.clone();
            let mut chip = div()
                .id(SharedString::from(format!("crumb-{i}")))
                .h(px(24.0))
                .max_w(px(220.0))
                .px(px(10.0))
                .rounded(px(12.0))
                .bg(if is_last { p.accent_bg } else { p.card })
                .border_1()
                .border_color(if is_last { p.accent_border } else { p.border })
                .hover(|s| s.bg(if is_last { p.accent_bg } else { p.surface1 }))
                .cursor_pointer()
                .flex()
                .items_center()
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.5))
                        .font_weight(if is_last { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL })
                        .text_color(if is_last { p.accent_text } else { p.text })
                        .child(name),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.queue_action(Action::Navigate(t_click.clone()));
                }))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.queue_action(Action::NewTab(t_mid.clone()));
                    }),
                );

            if let Loc::Dir(dir_path) = target {
                chip = chip.child(
                    canvas(
                        move |bounds, _, _| {
                            dnd::zone(
                                Rect::from_min_size(
                                    pos2(f32::from(bounds.origin.x), f32::from(bounds.origin.y)),
                                    vec2(f32::from(bounds.size.width), f32::from(bounds.size.height)),
                                ),
                                Dest::Dir(dir_path.clone()),
                                12.0,
                            );
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                );
            }
            bar = bar.child(chip);
            if !is_last {
                bar = bar.child(div().text_size(px(12.0)).text_color(p.muted).child("/"));
            }
        }
        bar.into_any_element()
    }
}

impl super::FileMan {
    /// The steps of the path to `loc`, each with where it leads.
    pub(super) fn crumbs(&self, loc: &Loc) -> Vec<(String, Loc)> {
        let mut crumbs: Vec<(String, Loc)> = match loc {
            Loc::Bin => vec![(loc.title(), Loc::Bin)],
            _ => vec![("This PC".into(), Loc::Pc)],
        };
        if let Some(dir) = loc.dir() {
            let mut parts: Vec<&Path> = dir.ancestors().collect();
            parts.reverse();
            for p in parts {
                let name = match p.file_name() {
                    Some(n) => n.to_string_lossy().into_owned(),
                    None => self
                        .drives
                        .iter()
                        .find(|d| d.root.as_path() == p)
                        .map(Drive::title)
                        .or_else(|| shellman_core::wsl::distro_of(p).map(|name| format!("{name} (Linux)")))
                        .unwrap_or_else(|| p.display().to_string()),
                };
                crumbs.push((name, Loc::Dir(p.to_path_buf())));
            }
        }
        crumbs
    }

    /// Go where a typed path leads: a folder, a file (opened), or This PC.
    pub(super) fn go_to_typed(&mut self, typed: &str, actions: &mut Vec<Action>) {
        let p = PathBuf::from(expand_env(typed));
        if typed.eq_ignore_ascii_case("this pc") || typed.is_empty() {
            actions.push(Action::Navigate(Loc::Pc));
        } else {
            self.probe(super::Probed::Typed(typed.to_owned(), p));
        }
    }
}

/// Expands %VARS% in a typed path, like Explorer's address bar.
pub(super) fn expand_env(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}
