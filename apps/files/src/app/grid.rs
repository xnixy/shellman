//! The cards view: each item its own rounded card, with its preview filling the upper part and
//! its name and a muted detail below, laid out in as many columns as fit (virtualized per visible
//! line).

use super::actions::Action;
use super::dnd::{self, Dest};
use super::geom::{pos2, vec2, Rect, Vec2};
use super::interact;
use super::rows::file_icon;
use super::select;
use super::tab::Loc;
use super::text;
use gpui::{
    canvas, div, img, point, px, AnyElement, Context, Image, InteractiveElement, IntoElement,
    MouseButton, ParentElement, Rgba, SharedString, StatefulInteractiveElement, Styled, Window,
};
use shellman_core::fsops::Entry;
use shellman_core::thumbs;
use shellman_gpui::Palette;
use shellman_ui::theme::{glyph, shape};
use std::sync::Arc;

const CARD_MIN_W: f32 = 150.0;
const GAP: f32 = 14.0;
const INSET: f32 = 8.0;
const TEXT_H: f32 = 48.0;
const CARD_RADIUS: f32 = shape::TILE;
const PREVIEW_RADIUS: f32 = CARD_RADIUS - INSET;

/// Columns, card width and card height for a line `width` wide.
pub(super) fn fit(width: f32) -> (usize, f32, f32) {
    let cols = (((width + GAP) / (CARD_MIN_W + GAP)) as usize).max(1);
    let card_w = ((width + GAP) / cols as f32 - GAP).max(1.0);
    let preview_h = ((card_w - INSET * 2.0) * 0.7).round();
    (cols, card_w, INSET + preview_h + TEXT_H)
}

/// A card's fill, border width, and border colour by its state.
pub(super) fn card_look(p: &Palette, selected: bool) -> (Rgba, f32, Rgba) {
    if p.high_contrast {
        return if selected {
            (p.bg, 2.0, p.accent)
        } else {
            (p.bg, 1.0, p.text)
        };
    }
    if selected {
        return (p.accent_bg, 2.0, p.accent);
    }
    (p.card, 1.0, p.border)
}

/// The part of an image of `image` size that covers a box of `target` size, centred, in texture
/// coordinates.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn cover_uv(image: Vec2, target: Vec2) -> Rect {
    if image.x <= 0.0 || image.y <= 0.0 || target.x <= 0.0 || target.y <= 0.0 {
        return Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    }
    let (ia, ta) = (image.x / image.y, target.x / target.y);
    if ia > ta {
        let w = ta / ia;
        Rect::from_min_max(pos2((1.0 - w) / 2.0, 0.0), pos2((1.0 + w) / 2.0, 1.0))
    } else {
        let h = ia / ta;
        Rect::from_min_max(pos2(0.0, (1.0 - h) / 2.0), pos2(1.0, (1.0 + h) / 2.0))
    }
}

fn render_preview(
    preview_h: f32,
    e: &Entry,
    thumb: Option<Arc<Image>>,
    p: &Palette,
    opacity: f32,
) -> AnyElement {
    let radius = PREVIEW_RADIUS.round();
    if e.is_dir {
        return div()
            .w_full()
            .h(px(preview_h))
            .rounded(px(radius))
            .bg(p.surface0)
            .opacity(opacity)
            .flex()
            .items_center()
            .justify_center()
            .font_family("Segoe Fluent Icons")
            .text_size(px((preview_h * 0.42).clamp(24.0, 44.0)))
            .text_color(p.accent_text)
            .child(glyph::FOLDER_FILL.to_string())
            .into_any_element();
    }
    if let Some(image) = thumb {
        if thumbs::is_program(&e.name) {
            let max_s = 56.0_f32.min(preview_h * 0.6);
            return div()
                .w_full()
                .h(px(preview_h))
                .rounded(px(radius))
                .bg(p.surface0)
                .opacity(opacity)
                .flex()
                .items_center()
                .justify_center()
                .child(img(image).w(px(max_s)).h(px(max_s)))
                .into_any_element();
        }
        return div()
            .w_full()
            .h(px(preview_h))
            .rounded(px(radius))
            .overflow_hidden()
            .opacity(opacity)
            .child(img(image).size_full())
            .into_any_element();
    }
    let (g, mut gcol) = file_icon(e, p);
    let mut well = gcol;
    well.a = if p.is_light { 34.0 / 255.0 } else { 40.0 / 255.0 };
    well.a *= opacity;
    gcol.a *= opacity;
    let icon_size = (preview_h * 0.36).clamp(20.0, 40.0);
    div()
        .w_full()
        .h(px(preview_h))
        .rounded(px(radius))
        .bg(well)
        .flex()
        .items_center()
        .justify_center()
        .font_family("Segoe Fluent Icons")
        .text_size(px(icon_size))
        .text_color(gcol)
        .child(g.to_string())
        .into_any_element()
}

impl super::FilesView {
    pub(super) fn render_grid(
        &mut self,
        width: f32,
        p: &Palette,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let days = text::today();
        let tab = &self.app.tabs[self.app.active];
        if let Some(err) = interact::error_state(tab, p) {
            return err;
        }
        if let Some(el) = interact::loading_state(tab, p).or_else(|| interact::empty_state(tab, p)) {
            return self.wrap_folder_backdrop(el, None, cx);
        }

        let bin = tab.loc == Loc::Bin;
        let (cols, card_w, card_h) = fit(width);
        let line_h = card_h + GAP;
        let preview_h = (card_h - INSET - TEXT_H).max(40.0);
        self.app.grid_cols = cols;
        self.app.grid_line_h = line_h;

        let view_h = f32::from(self.list_scroll.bounds().size.height).max(240.0);
        if let Some(off) = interact::next_scroll_offset(&mut self.app.tabs[self.app.active], line_h, cols) {
            self.list_scroll.set_offset(point(px(0.0), px(-off)));
        }
        let scroll_y = (-f32::from(self.list_scroll.offset().y)).max(0.0);
        let tab = &mut self.app.tabs[self.app.active];
        tab.list_offset = scroll_y;
        tab.list_height = view_h;

        let n = tab.view.len();
        let lines = n.div_ceil(cols);
        let first_line = (scroll_y / line_h).floor().max(0.0) as usize;
        let vis_lines = (view_h / line_h).ceil() as usize + 2;
        let last_line = (first_line + vis_lines).min(lines);

        let renaming_path = self.app.rename.as_ref().map(|r| r.path.clone());
        let selected_set = tab.selected.clone();
        self.app.row_rects.clear();

        let mut grid_col = div().w_full().flex().flex_col();
        if first_line > 0 {
            grid_col = grid_col.child(div().h(px(first_line as f32 * line_h)));
        }

        for line in first_line..last_line {
            let mut row_div = div().w_full().h(px(line_h)).pb(px(GAP)).flex().gap(px(GAP));
            for col in 0..cols {
                let r = line * cols + col;
                if r >= n {
                    break;
                }
                let e = self.app.tabs[self.app.active].entry(r).clone();
                let cut = self.app.clip.is_cut(&e.path);
                let opacity = interact::fade_opacity(e.hidden, cut);
                let selected = selected_set.contains(&e.path);
                let (fill, bw, bcol) = card_look(p, selected);
                let items = if e.is_dir && !bin { self.app.counts.get(&e.path) } else { None };
                let thumb = (!e.is_dir && thumbs::wants_thumb(&e.name))
                    .then(|| self.app.thumbs.get(&e.path, true))
                    .flatten();
                let preview = render_preview(preview_h, &e, thumb, p, opacity);
                let mask = self.app.tags.mask(&e.path);
                let dots_el = super::tag_ui::render_dots(mask);

                let name_row = if renaming_path.as_ref() == Some(&e.path) {
                    self.sync_rename_focus(window, cx);
                    div()
                        .w_full()
                        .h(px(24.0))
                        .rounded(px(6.0))
                        .bg(p.surface0)
                        .border_1()
                        .border_color(p.accent)
                        .px(px(6.0))
                        .flex()
                        .items_center()
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .child(self.rename_input.clone())
                        .into_any_element()
                } else {
                    let mut nr = div()
                        .w_full()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(4.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(13.0))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(p.text)
                                .child(e.name.clone()),
                        );
                    if let Some(dots) = dots_el {
                        nr = nr.child(dots);
                    }
                    nr.into_any_element()
                };

                let detail_str = text::card_detail(&e, self.app.tabs[self.app.active].sort, items, &days);
                let card_path = e.path.clone();
                let is_dir = e.is_dir;

                let mut card = div()
                    .id(SharedString::from(format!("card-{r}")))
                    .w(px(card_w))
                    .h(px(card_h))
                    .p(px(INSET))
                    .rounded(px(CARD_RADIUS))
                    .bg(fill)
                    .border(px(bw))
                    .border_color(bcol)
                    .hover(|s| if selected || p.high_contrast { s } else { s.bg(p.row_hover) })
                    .flex()
                    .flex_col()
                    .child({
                        let ent = cx.entity().clone();
                        canvas(
                            move |bounds, _, cx| {
                                let r_box = Rect::from_min_size(
                                    pos2(f32::from(bounds.origin.x), f32::from(bounds.origin.y)),
                                    vec2(f32::from(bounds.size.width), f32::from(bounds.size.height)),
                                );
                                if !bin && is_dir {
                                    dnd::zone(r_box, Dest::Dir(card_path.clone()), CARD_RADIUS);
                                }
                                ent.update(cx, |this, _| {
                                    this.app.row_rects.insert(r, r_box);
                                });
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .inset_0()
                    })
                    .child(preview)
                    .child(
                        div()
                            .flex_1()
                            .px(px(6.0))
                            .pt(px(6.0))
                            .opacity(opacity)
                            .flex()
                            .flex_col()
                            .justify_center()
                            .gap(px(2.0))
                            .child(name_row)
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .text_size(px(11.5))
                                    .text_color(p.muted)
                                    .child(detail_str),
                            ),
                    )
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                            cx.stop_propagation();
                            window.focus(&this.focus_handle, cx);
                            let pt = pos2(f32::from(ev.position.x), f32::from(ev.position.y));
                            this.press_item = Some((r, pt));
                            if ev.click_count >= 2 {
                                this.queue_action(Action::OpenRow(r));
                            } else {
                                let mods = interact::click_mods(ev.modifiers);
                                if r < this.app.tabs[this.app.active].view.len() {
                                    let tab = &mut this.app.tabs[this.app.active];
                                    let sel = select::click(&tab.sel(), r, mods);
                                    tab.set_sel(sel);
                                    this.app.want_tag_check();
                                }
                            }
                            cx.notify();
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                            cx.stop_propagation();
                            if r < this.app.tabs[this.app.active].view.len() {
                                let tab = &mut this.app.tabs[this.app.active];
                                if !tab.selected.contains(&tab.entry(r).path) {
                                    tab.select_only(r);
                                }
                            }
                            let pt = pos2(f32::from(ev.position.x), f32::from(ev.position.y));
                            if bin {
                                super::menu::request(super::popup::Anchor::in_window(pt), "bin-item", super::bin::item_entries());
                            } else {
                                this.queue_action(Action::MenuPress(Some(r)));
                                this.queue_action(Action::MenuOpen(Some(r), pt, ev.modifiers.shift));
                            }
                        }),
                    );
                if bw < 1.5 && p.high_contrast {
                    card = card.border_color(p.text);
                }
                row_div = row_div.child(card);
            }
            grid_col = grid_col.child(row_div);
        }

        if last_line < lines {
            grid_col = grid_col.child(div().h(px((lines - last_line) as f32 * line_h)));
        }

        let layout = select::Layout {
            count: n,
            cols,
            item: vec2(card_w, card_h),
            step: vec2(card_w + GAP, line_h),
        };
        let scroll_box = div()
            .id("file-grid-scroll")
            .flex_1()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .child(grid_col);

        self.wrap_folder_backdrop(scroll_box.into_any_element(), Some(layout), cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shellman_ui::theme::{window_style::WindowStyle, Color32, Colors};

    #[test]
    fn cards_fill_the_line_exactly() {
        for width in [150.0, 400.0, 777.0, 1600.0] {
            let (cols, w, h) = fit(width);
            assert!(w >= CARD_MIN_W || cols == 1);
            assert!((cols as f32 * w + (cols - 1) as f32 * GAP - width).abs() < 0.01);
            assert!(h > w * 0.6, "a card is taller than a strip");
        }
        assert_eq!(fit(100.0).0, 1);
    }

    #[test]
    fn a_photo_is_cropped_to_cover_its_well() {
        let uv = cover_uv(vec2(400.0, 100.0), vec2(200.0, 100.0));
        assert!((uv.width() - 0.5).abs() < 1e-5 && uv.height() == 1.0);
        assert!((uv.center().x - 0.5).abs() < 1e-5);
        let uv = cover_uv(vec2(100.0, 400.0), vec2(100.0, 100.0));
        assert!((uv.height() - 0.25).abs() < 1e-5 && uv.width() == 1.0);
        assert_eq!(cover_uv(Vec2::ZERO, Vec2::splat(10.0)).width(), 1.0);
    }

    #[test]
    fn selected_cards_are_ringed_and_tinted() {
        let p = Palette::from_colors(
            &Colors::new(false, Color32::from_rgb(59, 130, 246)),
            WindowStyle::NoTransparency,
        );
        let (fill, bw, edge) = card_look(&p, true);
        assert_eq!((bw, edge), (2.0, p.accent));
        assert_eq!(fill, p.accent_bg, "the selection's own wash");
        assert!(fill.a > 0.0 && fill.a < 0.35);
        let (fill, plain_bw, _) = card_look(&p, false);
        assert_eq!(plain_bw, 1.0);
        assert_eq!(fill, p.card);
    }

    #[test]
    fn high_contrast_cards_are_outlined_not_tinted() {
        let p = Palette::from_colors(&Colors::high_contrast(), WindowStyle::NoTransparency);
        let (fill, bw, ring) = card_look(&p, true);
        assert_eq!((fill, ring, bw), (p.bg, p.accent, 2.0));
        let (fill, _, line) = card_look(&p, false);
        assert_eq!((fill, line), (p.bg, p.text));
    }
}
