//! The details view, straight on the pane: sortable column header over a hairline, and one
//! virtualized row per item with inline rename, tag dots, selection highlight, and OLE drop zones.

use super::actions::Action;
use super::dnd::{self, Dest};
use super::geom::{pos2, vec2, Rect};
use super::interact;
use super::rows::list_icon;
use super::select;
use super::tab::{Loc, SortKey};
use super::text;
use super::ROW_H;
use gpui::{
    canvas, div, px, AnyElement, Context, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Rgba, SharedString, StatefulInteractiveElement, Styled, Window,
};
use shellman_core::fsops;
use shellman_core::thumbs;
use shellman_gpui::Palette;
use shellman_ui::theme::{glyph, shape};

const HEADER_H: f32 = 26.0;
const HEADER_GAP: f32 = 4.0;

/// Where each column starts and how wide it is.
pub(super) struct Columns {
    pub(super) name: f32,
    pub(super) modified: f32,
    pub(super) kind: f32,
    pub(super) size: f32,
    bin: bool,
}

impl Columns {
    pub(super) fn fit(width: f32, bin: bool) -> Self {
        if bin {
            let (size, deleted) = (90.0, 150.0);
            let origin = if width > 560.0 { (width * 0.36).clamp(180.0, 360.0) } else { 0.0 };
            return Self {
                name: (width - size - deleted - origin).max(160.0),
                modified: deleted,
                kind: origin,
                size,
                bin,
            };
        }
        let (size, modified) = (90.0, 150.0);
        let kind = if width > 620.0 { 130.0 } else { 0.0 };
        Self {
            name: (width - size - modified - kind).max(160.0),
            modified,
            kind,
            size,
            bin,
        }
    }

    fn x_modified(&self) -> f32 {
        if self.bin { self.name + self.kind } else { self.name }
    }

    fn x_kind(&self) -> f32 {
        if self.bin { self.name } else { self.name + self.modified }
    }

    fn each(&self) -> [(SortKey, &'static str, f32, f32); 4] {
        let (modified, kind) = if self.bin {
            ("Date deleted", "Original location")
        } else {
            ("Date modified", "Type")
        };
        [
            (SortKey::Name, "Name", 0.0, self.name),
            (SortKey::Modified, modified, self.x_modified(), self.modified),
            (SortKey::Kind, kind, self.x_kind(), self.kind),
            (SortKey::Size, "Size", self.name + self.modified + self.kind, self.size),
        ]
    }
}

/// A row's fill, by its state.
pub(super) fn row_fill(p: &Palette, selected: bool, hovered: bool) -> Option<Rgba> {
    if p.high_contrast {
        return None;
    }
    if selected {
        return Some(p.accent_bg);
    }
    hovered.then_some(p.row_hover)
}

/// What a click on a column title does to the sort.
pub(super) fn click_sort(sort: SortKey, ascending: bool, clicked: SortKey) -> (SortKey, bool) {
    if sort == clicked {
        (sort, !ascending)
    } else {
        (clicked, matches!(clicked, SortKey::Name | SortKey::Kind))
    }
}

impl super::FilesView {
    /// A left press on item `r` (in the list or the grid). A plain or Ctrl press on an item that
    /// is already selected waits for the release to change the selection, so dragging it drags
    /// everything selected; a release after a drag has begun changes nothing.
    pub(super) fn press_row(
        &mut self,
        r: usize,
        ev: &gpui::MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
        window.focus(&self.focus_handle, cx);
        let pt = pos2(f32::from(ev.position.x), f32::from(ev.position.y));
        let mods = interact::click_mods(ev.modifiers);
        let tab = &mut self.app.tabs[self.app.active];
        let there = r < tab.view.len();
        let picked = there && tab.selected.contains(&tab.entry(r).path);
        let later = select::waits_for_release(picked, mods) && ev.click_count < 2;
        self.press_item = Some((r, pt, later.then_some(mods)));
        if ev.click_count >= 2 {
            self.queue_action(Action::OpenRow(r));
        } else if there && !later {
            let sel = select::click(&tab.sel(), r, mods);
            tab.set_sel(sel);
            self.app.want_tag_check();
        }
        cx.notify();
    }

    /// The left button let go: a click held back by [`Self::press_row`] takes effect now.
    pub(super) fn release_row(&mut self) {
        if let Some((r, _, Some(mods))) = self.press_item.take() {
            let tab = &mut self.app.tabs[self.app.active];
            if r < tab.view.len() {
                let sel = select::click(&tab.sel(), r, mods);
                tab.set_sel(sel);
                self.app.want_tag_check();
            }
        }
    }

    pub(super) fn render_list(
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
        let bin = tab.loc == Loc::Bin;
        let tagged = matches!(tab.loc, Loc::Tag(_));
        let cols = Columns::fit(width, bin);
        let header_el = self.list_header(&cols, p, cx);

        if let Some(el) = interact::loading_state(tab, p).or_else(|| interact::empty_state(tab, p)) {
            return div()
                .flex_1()
                .size_full()
                .flex()
                .flex_col()
                .child(header_el)
                .child(self.wrap_folder_backdrop(el, None, cx))
                .into_any_element();
        }

        let guess_h = self.viewport_h();
        let n = self.app.tabs[self.app.active].view.len();
        let (scroll_y, view_h) = interact::settle_scroll(
            &self.list_scroll,
            &mut self.app.tabs[self.app.active],
            (ROW_H, 1),
            n as f32 * ROW_H,
            guess_h,
        );
        let tab = &self.app.tabs[self.app.active];
        let first = (scroll_y / ROW_H).floor().max(0.0) as usize;
        let visible = (view_h / ROW_H).ceil() as usize + 3;
        let last = (first + visible).min(n);

        let many = tab.selected.len() > 1;
        let cursor = tab.cursor;
        let renaming_path = self.app.rename.as_ref().map(|r| r.path.clone());
        let selected_set = tab.selected.clone();

        self.app.row_rects.clear();
        let mut rows_col = div()
            .w_full()
            .flex()
            .flex_col()
            .child(interact::scroll_watch(self.list_scroll.clone(), scroll_y, cx.entity()));
        if first > 0 {
            rows_col = rows_col.child(div().h(px(first as f32 * ROW_H)));
        }

        for r in first..last {
            let e = self.app.tabs[self.app.active].entry(r).clone();
            let cut = self.app.clip.is_cut(&e.path);
            let dim = interact::fade_opacity(e.hidden, cut);
            let selected = selected_set.contains(&e.path);
            let is_cursor = cursor == Some(r) && (many || (!selected && !selected_set.is_empty()));
            let thumb = (!e.is_dir && thumbs::wants_thumb(&e.name))
                .then(|| self.app.thumbs.get(&e.path, false))
                .flatten();
            let icon_el = list_icon(&e, thumb, &mut self.app.file_icons, self.app.scale, cut);
            let mask = self.app.tags.mask(&e.path);
            let dots_el = super::tag_ui::render_dots(mask);

            let date = if bin {
                e.modified_text.clone()
            } else {
                text::friendly_date(&e.modified_text, &days.0, &days.1)
            };
            let kind_str = if tagged {
                e.path.parent().map(|pp| pp.display().to_string()).unwrap_or_default()
            } else {
                e.kind.clone()
            };
            let size_str = if !e.is_dir || (bin && e.size > 0) {
                fsops::format_size(e.size)
            } else {
                String::new()
            };

            let name_el = if renaming_path.as_ref() == Some(&e.path) {
                self.sync_rename_focus(window, cx);
                div()
                    .flex_1()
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
                let mut row_name = div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(13.5))
                            .text_color(p.text)
                            .child(e.name.clone()),
                    );
                if let Some(dots) = dots_el {
                    row_name = row_name.child(dots);
                }
                row_name.into_any_element()
            };

            let bg = row_fill(p, selected, false).unwrap_or(gpui::rgba(0x00000000));
            let border_col = if p.high_contrast && selected {
                p.accent
            } else if is_cursor {
                p.accent_border
            } else {
                gpui::rgba(0x00000000)
            };

            let row_path = e.path.clone();
            let is_dir = e.is_dir;
            let row_rect_tracker = self.view_entity_id();
            let _ = row_rect_tracker;

            let mut row = div()
                .id(SharedString::from(format!("list-row-{r}")))
                .w_full()
                .h(px(ROW_H))
                .px(px(6.0))
                .rounded(px(shape::MENU_ROW))
                .bg(bg)
                .border_1()
                .border_color(border_col)
                .opacity(dim)
                .hover(|s| {
                    if selected || p.high_contrast { s } else { s.bg(p.row_hover) }
                })
                .flex()
                .items_center()
                .child({
                    let ent = cx.entity().clone();
                    canvas(
                        move |bounds, window, cx| {
                            let r_box = Rect::from_min_size(
                                pos2(f32::from(bounds.origin.x), f32::from(bounds.origin.y)),
                                vec2(f32::from(bounds.size.width), f32::from(bounds.size.height)),
                            );
                            if !bin && is_dir {
                                let shown = dnd::shown_part(r_box, window);
                                dnd::zone(shown, Dest::Dir(row_path.clone()), shape::MENU_ROW);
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
                .child(
                    div()
                        .w(px(cols.name))
                        .flex()
                        .items_center()
                        .gap(px(10.0))
                        .pr(px(8.0))
                        .child(icon_el)
                        .child(name_el),
                )
                .child(
                    div()
                        .w(px(cols.modified))
                        .px(px(10.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .child(date),
                );
            if cols.kind > 0.0 {
                row = row.child(
                    div()
                        .w(px(cols.kind))
                        .px(px(10.0))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .child(kind_str),
                );
            }
            row = row.child(
                div()
                    .w(px(cols.size))
                    .px(px(10.0))
                    .flex()
                    .justify_end()
                    .text_size(px(12.0))
                    .text_color(p.muted)
                    .child(size_str),
            );

            row = row
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, ev: &gpui::MouseDownEvent, window, cx| {
                        this.press_row(r, ev, window, cx);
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

            rows_col = rows_col.child(row);
        }

        if last < n {
            rows_col = rows_col.child(div().h(px((n - last) as f32 * ROW_H)));
        }

        let layout = select::Layout {
            count: n,
            cols: 1,
            item: vec2(width, ROW_H),
            step: vec2(width, ROW_H),
        };
        let scroll_box = div()
            .id("file-list-scroll")
            .flex_1()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.list_scroll)
            .child(rows_col);

        let band_box = self.wrap_folder_backdrop(scroll_box.into_any_element(), Some(layout), cx);

        div()
            .flex_1()
            .size_full()
            .flex()
            .flex_col()
            .child(header_el)
            .child(band_box)
            .into_any_element()
    }

    fn list_header(&self, cols: &Columns, p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let tab = &self.app.tabs[self.app.active];
        let tagged = matches!(tab.loc, Loc::Tag(_));
        let mut row = div()
            .w_full()
            .h(px(HEADER_H))
            .mb(px(HEADER_GAP))
            .border_b_1()
            .border_color(p.border)
            .flex()
            .items_center();

        for (key, label, _, w) in cols.each() {
            if w <= 0.0 {
                continue;
            }
            let label = if tagged && key == SortKey::Kind { "Where" } else { label };
            let sorted = tab.sort == key;
            let right = key == SortKey::Size;
            let arrow = if sorted {
                Some(if tab.ascending { glyph::SORT_UP } else { glyph::SORT_DOWN })
            } else {
                None
            };
            let mut cell = div()
                .id(SharedString::from(format!("list-col-{label}")))
                .w(px(w))
                .h(px(HEADER_H))
                .px(px(10.0))
                .rounded(px(shape::MENU_ROW))
                .hover(|s| s.bg(p.row_hover))
                .cursor_pointer()
                .flex()
                .items_center()
                .gap(px(4.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    let tab = &mut this.app.tabs[this.app.active];
                    (tab.sort, tab.ascending) = click_sort(tab.sort, tab.ascending, key);
                    tab.dirty = true;
                    cx.notify();
                }));
            if right {
                cell = cell.justify_end();
            }
            let lbl_el = div()
                .text_size(px(11.5))
                .text_color(if sorted { p.text } else { p.muted })
                .child(label);
            if right {
                if let Some(a) = arrow {
                    cell = cell.child(
                        div()
                            .font_family("Segoe Fluent Icons")
                            .text_size(px(8.0))
                            .text_color(p.muted)
                            .child(a.to_string()),
                    );
                }
                cell = cell.child(lbl_el);
            } else {
                cell = cell.child(lbl_el);
                if let Some(a) = arrow {
                    cell = cell.child(
                        div()
                            .font_family("Segoe Fluent Icons")
                            .text_size(px(8.0))
                            .text_color(p.muted)
                            .child(a.to_string()),
                    );
                }
            }
            row = row.child(cell);
        }
        row.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shellman_ui::theme::{window_style::WindowStyle, Color32, Colors};

    #[test]
    fn clicking_a_title_sorts_and_clicking_again_reverses() {
        assert_eq!(click_sort(SortKey::Name, true, SortKey::Name), (SortKey::Name, false));
        assert_eq!(click_sort(SortKey::Name, true, SortKey::Size), (SortKey::Size, false));
        assert_eq!(click_sort(SortKey::Size, false, SortKey::Kind), (SortKey::Kind, true));
        assert_eq!(click_sort(SortKey::Kind, true, SortKey::Modified), (SortKey::Modified, false));
    }

    #[test]
    fn selected_rows_are_the_selection_wash_converted_for_glass() {
        let p = Palette::from_colors(
            &Colors::new(false, Color32::from_rgb(59, 130, 246)),
            WindowStyle::NoTransparency,
        );
        let sel = row_fill(&p, true, false).unwrap();
        assert_eq!(sel, p.accent_bg);
        assert!(sel.a > 0.0);
        assert!(row_fill(&p, false, false).is_none());
        assert_eq!(row_fill(&p, false, true), Some(p.row_hover));
        let hc = Palette::from_colors(&Colors::high_contrast(), WindowStyle::NoTransparency);
        assert!(row_fill(&hc, true, true).is_none() && row_fill(&hc, false, true).is_none());
    }

    #[test]
    fn columns_share_the_width() {
        let wide = Columns::fit(900.0, false);
        assert_eq!(wide.name + wide.modified + wide.kind + wide.size, 900.0);
        let narrow = Columns::fit(500.0, false);
        assert_eq!(narrow.kind, 0.0, "the type column goes first");
        assert!(narrow.name >= 160.0);
    }
}
