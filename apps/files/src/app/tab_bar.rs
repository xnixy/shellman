//! The tabs, in their row under the header with horizontal scroll and the + button.

use super::actions::Action;
use super::dnd::{self, Dest};
use super::geom::Rect;
use super::menu::item;
use super::popup::{Anchor, Entry};
use super::tab::Loc;
use gpui::{
    canvas, div, point, px, AnyElement, Context, InteractiveElement, IntoElement, MouseButton,
    ParentElement, ScrollWheelEvent, SharedString, StatefulInteractiveElement, Styled, Window,
    WindowControlArea,
};
use shellman_gpui::Palette;
use shellman_ui::theme::{glyph, shape};

/// A tab's right-click menu: a copy of it, and closing it while there are others.
fn tab_entries(loc: &Loc, i: usize, n: usize) -> Vec<Entry<Action>> {
    let mut e = vec![item(Action::NewTab(loc.clone()), glyph::ADD, "Duplicate tab")];
    if n > 1 {
        e.push(item(Action::CloseTab(i), glyph::CLOSE, "Close tab").hint("Ctrl+W"));
    }
    e
}

impl super::FilesView {
    /// Render the tab strip and the + button inside `plan.tabs`.
    pub(super) fn render_tab_strip(
        &mut self,
        row_w: f32,
        p: &Palette,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let n = self.app.tabs.len();
        let active = self.app.active;
        let max_tabs_w = (row_w - 40.0).max(160.0);
        let tab_w = (max_tabs_w / n.max(1) as f32).clamp(112.0, 210.0);
        if self.app.tab_seen != (active, n) {
            self.app.tab_seen = (active, n);
            let want_x = active as f32 * (tab_w + 4.0);
            let current_x = -f32::from(self.tab_scroll.offset().x);
            if want_x < current_x {
                self.tab_scroll.set_offset(point(px(-want_x), px(0.0)));
            } else if want_x + tab_w > current_x + max_tabs_w {
                self.tab_scroll
                    .set_offset(point(px(-(want_x + tab_w - max_tabs_w).max(0.0)), px(0.0)));
            }
        }

        let mut strip = div()
            .id("tab-strip-scroll")
            .max_w(px(max_tabs_w))
            .h(px(32.0))
            .overflow_x_scroll()
            .track_scroll(&self.tab_scroll)
            .flex()
            .items_center()
            .gap(px(4.0))
            .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, _, _| {
                let d = ev.delta.pixel_delta(px(20.0));
                let step = if f32::from(d.x).abs() > f32::from(d.y).abs() {
                    f32::from(d.x)
                } else {
                    f32::from(d.y)
                };
                let cur = f32::from(this.tab_scroll.offset().x);
                this.tab_scroll.set_offset(point(px((cur + step).min(0.0)), px(0.0)));
            }));

        for i in 0..n {
            let is_active = i == active;
            let loc = self.app.tabs[i].loc.clone();
            let title = loc.title();
            let icon_el = match loc {
                Loc::Tag(tag) => div()
                    .w(px(12.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .w(px(8.0))
                            .h(px(8.0))
                            .rounded(px(4.0))
                            .bg(super::tag_ui::colour(tag as usize)),
                    )
                    .into_any_element(),
                Loc::Pc => div()
                    .font_family("Segoe Fluent Icons")
                    .text_size(px(12.0))
                    .text_color(if is_active { p.accent_text } else { p.muted })
                    .child(glyph::PC.to_string())
                    .into_any_element(),
                Loc::Bin => div()
                    .font_family("Segoe Fluent Icons")
                    .text_size(px(12.0))
                    .text_color(if is_active { p.accent_text } else { p.muted })
                    .child(glyph::DELETE.to_string())
                    .into_any_element(),
                Loc::Dir(_) => div()
                    .font_family("Segoe Fluent Icons")
                    .text_size(px(12.0))
                    .text_color(if is_active { p.accent_text } else { p.muted })
                    .child(glyph::FOLDER.to_string())
                    .into_any_element(),
            };

            let bg = if is_active { p.card } else { p.surface0 };
            let mut tab = div()
                .id(SharedString::from(format!("tab-{}", self.app.tabs[i].id)))
                .w(px(tab_w))
                .h(px(30.0))
                .flex_shrink_0()
                .rounded(px(shape::TAB))
                .px(px(10.0))
                .bg(bg)
                .border_1()
                .border_color(if is_active { p.border_strong } else { p.border })
                .hover(|s| s.bg(if is_active { p.card } else { p.surface1 }))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(
                    canvas(
                        move |bounds, _, _| {
                            dnd::zone(
                                Rect::from_min_size(
                                    super::geom::pos2(f32::from(bounds.origin.x), f32::from(bounds.origin.y)),
                                    super::geom::vec2(f32::from(bounds.size.width), f32::from(bounds.size.height)),
                                ),
                                Dest::Tab(i),
                                shape::TAB,
                            );
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .inset_0(),
                )
                .child(icon_el)
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.5))
                        .font_weight(if is_active { gpui::FontWeight::SEMIBOLD } else { gpui::FontWeight::NORMAL })
                        .text_color(if is_active { p.text } else { p.subtext })
                        .child(title),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.queue_action(Action::SwitchTab(i));
                }))
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.queue_action(Action::CloseTab(i));
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |_this, ev: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        let pos = super::geom::pos2(f32::from(ev.position.x), f32::from(ev.position.y));
                        super::menu::request(Anchor::in_window(pos), "tab", tab_entries(&loc, i, n));
                    }),
                );

            if n > 1 {
                tab = tab.child(
                    div()
                        .id(SharedString::from(format!("tab-close-{}", self.app.tabs[i].id)))
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded(px(4.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|s| s.bg(p.row_hover))
                        .font_family("Segoe Fluent Icons")
                        .text_size(px(9.0))
                        .text_color(p.muted)
                        .child(glyph::CLOSE.to_string())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.queue_action(Action::CloseTab(i));
                        })),
                );
            }
            strip = strip.child(tab);
        }

        let new_btn = div()
            .id("new-tab-btn")
            .w(px(28.0))
            .h(px(28.0))
            .rounded(px(14.0))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(|s| s.bg(p.row_hover))
            .font_family("Segoe Fluent Icons")
            .text_size(px(12.0))
            .text_color(p.subtext)
            .child(glyph::ADD.to_string())
            .on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                let loc = this.app.tabs[this.app.active].loc.clone();
                this.queue_action(Action::NewTab(loc));
            }));

        div()
            .h(px(super::plan::TABS_H))
            .w_full()
            .px(px(super::plan::INSET))
            .flex()
            .items_center()
            .gap(px(4.0))
            .child(strip)
            .child(new_btn)
            .child(
                div()
                    .flex_1()
                    .h_full()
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
                    }),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tabs_menu() {
        let loc = Loc::Dir(std::path::PathBuf::from(r"C:\x"));
        let e = tab_entries(&loc, 2, 3);
        let ids: Vec<String> = e
            .iter()
            .map(|e| match e {
                Entry::Item(i) => format!("{:?} {} {}", i.id, i.label, i.hint),
                _ => "-".into(),
            })
            .collect();
        assert!(ids[0].starts_with("NewTab") && ids[0].ends_with("Duplicate tab "));
        assert_eq!(ids[1], "CloseTab(2) Close tab Ctrl+W");
        assert_eq!(tab_entries(&loc, 0, 1).len(), 1);
    }
}
