//! The window's layout: sidebar rail on the left (`p.mantle`), header bar, tab strip (or picker
//! title), folder body (`pc_page`, `file_list`, or `file_grid`), optional details box on the
//! right, and the command band (or picker band) at the bottom.

use super::actions::Action;
use super::dnd::{self, Dest};
use super::geom::{pos2, vec2, Rect};
use super::interact;
use super::plan::{Plan, INSET};
use super::select;
use super::tab::Loc;
use crate::settings::ViewMode;
use gpui::{
    canvas, div, px, AnyElement, Context, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Styled, Window,
};
use shellman_gpui::Palette;
use shellman_ui::theme::shape;

impl super::FileMan {
    /// Whether the folder shows as rows rather than cards.
    pub(super) fn listed(&self) -> bool {
        let loc = &self.tabs[self.active].loc;
        *loc == Loc::Bin || (*loc != Loc::Pc && self.settings.view == ViewMode::List)
    }
}

impl super::FilesView {
    pub(super) fn render_layout(
        &mut self,
        p: &Palette,
        now: f64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let vw = self.viewport_w();
        let vh = self.viewport_h();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(vw, vh));
        self.app.viewport_rect = screen;

        let rows = self.app.rail_rows(now, self.app.scale);
        let folded = self.app.rail_folded(vw);
        let side_w = self.app.sidebar_width(vw);
        let plan = Plan::new(screen, self.app.details_on(), self.app.details_alone, side_w);
        self.app.narrow = plan.one_pane;
        if !plan.one_pane {
            self.app.details_alone = false;
        }
        self.app.folder_rect = plan.content;
        self.app.tabs[self.app.active].view_rect = plan.content;

        let rail_el = self.render_rail(&rows, folded, side_w, p, window, cx);
        let header_el = self.render_toolbar(&plan, p, window, cx);
        let toast = self.active_toast(now);
        let tabs_el = if self.app.pick.is_some() {
            self.render_pick_title(p, toast.clone(), cx)
        } else {
            self.render_tab_strip(plan.tabs_row.width(), p, window, cx)
        };

        let mut body = div()
            .flex_1()
            .w_full()
            .min_h_0()
            .px(px(INSET))
            .pt(px(4.0))
            .flex()
            .gap(px(INSET));

        if !plan.alone {
            let folder_w = plan.folder.width().max(120.0);
            let folder_el = if self.app.tabs[self.app.active].loc == Loc::Pc {
                self.pc_page(folder_w, p, window, cx)
            } else if self.app.listed() {
                self.render_list(folder_w, p, window, cx)
            } else {
                self.render_grid(folder_w, p, window, cx)
            };
            body = body.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(folder_el),
            );
        }

        if let Some(d_rect) = plan.details {
            body = body.child(self.render_details_pane(d_rect.width(), plan.alone, p, cx));
        }

        let band_el = if self.app.pick.is_some() {
            self.render_pick_band(plan.band, p, window, cx)
        } else {
            self.render_band(plan.band, p, toast, cx)
        };

        let right_pane = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .bg(p.bg)
            .flex()
            .flex_col()
            .child(header_el)
            .child(tabs_el)
            .child(body)
            .child(band_el);

        div()
            .size_full()
            .flex()
            .child(rail_el)
            .child(right_pane)
            .into_any_element()
    }

    /// Wraps the scrollable folder view with backdrop click/right-click, OLE drop zone, and
    /// rubber-band box painting.
    pub(super) fn wrap_folder_backdrop(
        &mut self,
        inner: AnyElement,
        layout: Option<select::Layout>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        self.active_layout = layout;
        let loc = self.app.tabs[self.app.active].loc.clone();
        let empty_bin = self.app.tabs[self.app.active].view.is_empty();
        let band_rect = self.active_band_rect;

        let p = shellman_gpui::Palette::current();
        // The backdrop takes what is left of its column, never the column's whole height: under
        // the list's column header, a full height ran past the bottom bar and the last rows
        // could not be scrolled out from under it.
        let mut wrap = div()
            .id("folder-backdrop")
            .relative()
            .flex_1()
            .w_full()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                canvas(
                    move |bounds, _, _| {
                        let r = Rect::from_min_size(
                            pos2(f32::from(bounds.origin.x), f32::from(bounds.origin.y)),
                            vec2(f32::from(bounds.size.width), f32::from(bounds.size.height)),
                        );
                        match &loc {
                            Loc::Dir(dir) => dnd::zone(r, Dest::Dir(dir.clone()), shape::TILE),
                            Loc::Bin => dnd::zone(r, Dest::Bin, shape::TILE),
                            _ => {}
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(inner)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &gpui::MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    window.focus(&this.focus_handle, cx);
                    if this.app.rename.is_some() {
                        this.app.commit_rename();
                    }
                    let pt = pos2(f32::from(ev.position.x), f32::from(ev.position.y));
                    if !interact::click_mods(ev.modifiers).ctrl {
                        this.app.tabs[this.app.active].selected.clear();
                        this.app.tabs[this.app.active].cursor = None;
                    }
                    interact::begin_band(&mut this.app.tabs[this.app.active], pt, ev.modifiers);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let pt = pos2(f32::from(ev.position.x), f32::from(ev.position.y));
                    if this.app.tabs[this.app.active].loc == Loc::Bin {
                        super::menu::request(
                            super::popup::Anchor::in_window(pt),
                            "bin-background",
                            super::bin::backdrop_entries(empty_bin),
                        );
                    } else {
                        this.queue_action(Action::MenuPress(None));
                        this.queue_action(Action::MenuOpen(None, pt, ev.modifiers.shift));
                    }
                }),
            );

        if let Some(r) = band_rect {
            let mut fill = p.accent_bg;
            fill.a = 40.0 / 255.0;
            let mut edge = p.accent;
            edge.a = 220.0 / 255.0;
            let view = self.app.tabs[self.app.active].view_rect;
            let rel_x = (r.left() - view.left()).max(0.0);
            let rel_y = (r.top() - view.top()).max(0.0);
            wrap = wrap.child(
                div()
                    .absolute()
                    .left(px(rel_x))
                    .top(px(rel_y))
                    .w(px(r.width().max(1.0)))
                    .h(px(r.height().max(1.0)))
                    .rounded(px(4.0))
                    .bg(fill)
                    .border_1()
                    .border_color(edge),
            );
        }

        wrap.into_any_element()
    }
}
