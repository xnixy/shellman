//! The details box at the right of the folder (shown with the header's details button): a large
//! preview of the selection, its name and subline, its tags (+ tag editor popup), the facts, and
//! Open / Properties buttons.

use super::actions::Action;
use super::details::Total;
use super::rows::{kind_of, FileKind};
use super::tab::Loc;
use super::text;
use crate::tags::COUNT;
use gpui::{
    div, img, px, AnyElement, Context, InteractiveElement, IntoElement, MouseButton,
    ParentElement, SharedString, StatefulInteractiveElement, Styled,
};
use shellman_core::fsops::{self, Entry};
use shellman_core::thumbs;
use shellman_gpui::components::{primary_button, secondary_button};
use shellman_gpui::Palette;
use shellman_ui::theme::{glyph, shape};
use std::path::PathBuf;

/// "12 files, 3 folders" and their size, for a count (with "so far" while it runs).
pub(super) fn total_text(t: &Total) -> (String, String) {
    let mut parts = Vec::new();
    if t.files > 0 || t.folders == 0 {
        parts.push(text::count(t.files as usize, "file"));
    }
    if t.folders > 0 {
        parts.push(text::count(t.folders as usize, "folder"));
    }
    let mut size = fsops::format_size(t.bytes);
    if t.partial {
        size += " so far…";
    }
    (parts.join(", "), size)
}

/// The line under the name: "PNG · 3840 × 2160 · 4.2 MB", or for a folder its type.
pub(super) fn subline(e: &Entry, pixels: Option<(u32, u32)>, online_only: bool) -> String {
    let mut parts = vec![if e.is_dir {
        "Folder".to_owned()
    } else {
        e.kind.replace(" file", "")
    }];
    if let Some((w, h)) = pixels {
        parts.push(format!("{w} × {h}"));
    }
    if !e.is_dir {
        parts.push(fsops::format_size(e.size));
    }
    if online_only {
        parts.push("Available online only".to_owned());
    }
    parts.join(" · ")
}

impl super::FileMan {
    /// Whether the details box shows: the setting, or in a picker only when asked for there.
    pub(super) fn details_on(&self) -> bool {
        match &self.pick {
            Some(p) => p.details,
            None => self.settings.details,
        }
    }

    pub(super) fn toggle_details(&mut self) {
        if self.narrow {
            if self.details_on() && self.details_alone {
                self.details_alone = false;
                return;
            }
            self.details_alone = true;
            if self.details_on() {
                return;
            }
        }
        match &mut self.pick {
            Some(p) => p.details = !p.details,
            None => {
                self.settings.details = !self.settings.details;
                self.save_pending = true;
            }
        }
        if !self.details_on() {
            self.details.stop();
        }
    }
}

impl super::FilesView {
    pub(super) fn render_details_pane(
        &mut self,
        width: f32,
        back: bool,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = &self.app.tabs[self.app.active];
        let sig = (tab.id, tab.gen, tab.selected.len(), tab.cursor, tab.anchor);
        if self.app.details_sel.0 != Some(sig) {
            let mut sel: Vec<Entry> = tab
                .selected
                .iter()
                .filter_map(|path| tab.row_of(path).map(|r| tab.entry(r).clone()))
                .collect();
            sel.sort_by(|a, b| a.path.cmp(&b.path));
            self.app.details_sel = (Some(sig), sel);
        }
        let sel = self.app.details_sel.1.clone();
        let loc = tab.loc.clone();
        let view_len = tab.view.len();
        let items: Vec<(PathBuf, bool)> = sel.iter().map(|e| (e.path.clone(), e.is_dir)).collect();
        self.app.details.want(items, &self.app.tx);
        let reading = self.app.details.reading.clone();

        let preview_h = ((width - 36.0) * 0.6).clamp(80.0, 190.0).round();
        let preview_el = match sel.as_slice() {
            [] if matches!(&loc, Loc::Dir(d) if crate::net::server_root(d).is_some()) => {
                self.kind_well(preview_h, FileKind::Computer, p)
            }
            [] if matches!(loc, Loc::Dir(_)) => self.kind_well(preview_h, FileKind::Folder, p),
            [] => {
                let g = match loc {
                    Loc::Pc => glyph::PC,
                    Loc::Bin => glyph::DELETE,
                    Loc::Net => super::rail::net_glyph::NETWORK,
                    _ => glyph::FOLDER,
                };
                let col = if matches!(loc, Loc::Dir(_)) { p.accent_text } else { p.muted };
                div()
                    .w_full()
                    .h(px(preview_h))
                    .rounded(px(shape::TILE))
                    .bg(p.surface0)
                    .flex()
                    .items_center()
                    .justify_center()
                    .font_family("Segoe Fluent Icons")
                    .text_size(px(42.0))
                    .text_color(col)
                    .child(g.to_string())
                    .into_any_element()
            }
            [e] => self.details_preview(preview_h, e, reading.lines.as_deref(), p),
            many => div()
                .w_full()
                .h(px(preview_h))
                .rounded(px(shape::TILE))
                .bg(p.surface0)
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_size(px(36.0))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(p.text)
                        .child(many.len().to_string()),
                )
                .child(div().text_size(px(12.5)).text_color(p.muted).child("selected"))
                .into_any_element(),
        };

        let (name, sub) = match sel.as_slice() {
            [] => (loc.title(), text::count(view_len, "item")),
            [e] => (e.name.clone(), subline(e, reading.pixels, reading.online_only)),
            many => {
                let files: u64 = many.iter().filter(|e| !e.is_dir).map(|e| e.size).sum();
                let quick = text::count(many.len(), "item");
                let sub = match &reading.total {
                    Some(t) => total_text(t).1,
                    None if many.iter().any(|e| e.is_dir) => "Counting…".to_owned(),
                    None => fsops::format_size(files),
                };
                (quick, sub)
            }
        };

        let mut body = div()
            .id("details-scroll")
            .flex_1()
            .w_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.0));

        if back {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .child(
                        div()
                            .id("details-back")
                            .w(px(30.0))
                            .h(px(30.0))
                            .rounded(px(8.0))
                            .bg(p.surface0)
                            .border_1()
                            .border_color(p.border)
                            .cursor_pointer()
                            .hover(|s| s.bg(p.surface1))
                            .flex()
                            .items_center()
                            .justify_center()
                            .font_family("Segoe Fluent Icons")
                            .text_size(px(13.0))
                            .text_color(p.text)
                            .child(glyph::BACK.to_string())
                            .on_click(cx.listener(|this, _, _, cx| {
                                cx.stop_propagation();
                                this.app.details_alone = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_size(px(14.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child("Details"),
                    ),
            );
        }

        body = body
            .child(preview_el)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.0))
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(16.0))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(p.text)
                            .child(name),
                    )
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(px(12.5))
                            .text_color(p.muted)
                            .child(sub),
                    ),
            );

        if !sel.is_empty() && !matches!(loc, Loc::Bin) {
            body = body.child(self.details_tags(&sel, p, cx));
        }

        let mut facts: Vec<(&'static str, String, bool)> = Vec::new();
        let (today, yesterday) = text::today();
        match sel.as_slice() {
            [e] => {
                facts.push(("Modified", text::friendly_date(&e.modified_text, &today, &yesterday), false));
                if let Some(cr) = &reading.created {
                    facts.push(("Created", text::friendly_date(cr, &today, &yesterday), false));
                }
                if let Some(parent) = e.path.parent() {
                    facts.push(("Where", parent.display().to_string(), true));
                }
                if e.is_dir {
                    let v = match &reading.total {
                        Some(t) => {
                            let (n, size) = total_text(t);
                            format!("{n} · {size}")
                        }
                        None => "Counting…".into(),
                    };
                    facts.push(("Contains", v, false));
                }
            }
            [] => {
                if let Some(d) = loc.dir() {
                    facts.push(("Where", d.display().to_string(), true));
                }
            }
            many => {
                if let Some(t) = &reading.total {
                    let (n, size) = total_text(t);
                    facts.push(("Contains", n, false));
                    facts.push(("Size", size, false));
                }
                let parents: std::collections::HashSet<_> = many.iter().filter_map(|e| e.path.parent()).collect();
                if parents.len() == 1 {
                    if let Some(pp) = parents.into_iter().next() {
                        facts.push(("Where", pp.display().to_string(), true));
                    }
                }
            }
        }

        let mut facts_col = div().flex().flex_col().gap(px(6.0));
        for (label, value, copy) in facts {
            let full = match sel.as_slice() {
                [e] => e.path.display().to_string(),
                _ => value.clone(),
            };
            let mut frow = div()
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().w(px(80.0)).text_size(px(12.5)).text_color(p.muted).child(label))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.5))
                        .text_color(p.text)
                        .child(value),
                );
            if copy {
                frow = frow.child(
                    div()
                        .id(SharedString::from(format!("details-copy-{label}")))
                        .w(px(24.0))
                        .h(px(24.0))
                        .rounded(px(12.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(p.row_hover))
                        .font_family("Segoe Fluent Icons")
                        .text_size(px(12.0))
                        .text_color(p.muted)
                        .child(glyph::COPY.to_string())
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.app.pending_clipboard_text = Some(full.clone());
                            this.app.toast("Path copied");
                        })),
                );
            }
            facts_col = facts_col.child(frow);
        }
        body = body.child(facts_col);

        let mut card = div()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .rounded(px(shape::ISLAND))
            .bg(if p.high_contrast { p.bg } else { p.card })
            .border_1()
            .border_color(if p.high_contrast { p.text } else { p.border })
            .p(px(18.0))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(12.0))
            .child(body);

        if !sel.is_empty() && !matches!(loc, Loc::Bin) {
            let open_btn = primary_button(
                "details-open",
                "Open",
                false,
                p,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.queue_action(Action::OpenSelected);
                }),
            );
            let props_btn = secondary_button(
                "details-props",
                "Properties",
                false,
                p,
                cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.queue_action(Action::Properties);
                }),
            );
            card = card.child(div().flex().items_center().gap(px(8.0)).child(open_btn).child(props_btn));
        }

        card.into_any_element()
    }

    fn details_preview(
        &mut self,
        preview_h: f32,
        e: &Entry,
        lines: Option<&[String]>,
        p: &Palette,
    ) -> AnyElement {
        if e.is_dir {
            return self.kind_well(preview_h, FileKind::Folder, p);
        }
        let thumb = thumbs::wants_thumb(&e.name)
            .then(|| self.app.thumbs.get(&e.path, true))
            .flatten();
        if let (Some(image), false) = (&thumb, thumbs::is_program(&e.name)) {
            return div()
                .w_full()
                .h(px(preview_h))
                .rounded(px(shape::TILE))
                .bg(p.surface0)
                .overflow_hidden()
                .flex()
                .items_center()
                .justify_center()
                .child(img(image.clone()).size_full())
                .into_any_element();
        }
        if let Some(lines) = lines {
            let mut col = div()
                .w_full()
                .h(px(preview_h))
                .rounded(px(shape::TILE))
                .bg(p.card)
                .border_1()
                .border_color(p.border)
                .p(px(12.0))
                .overflow_hidden()
                .flex()
                .flex_col()
                .gap(px(2.0));
            for line in lines.iter().take(10) {
                col = col.child(
                    div()
                        .font_family("Cascadia Mono")
                        .text_size(px(10.5))
                        .text_color(p.muted)
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(line.clone()),
                );
            }
            return col.into_any_element();
        }
        let Some(image) = thumb else {
            return self.kind_well(preview_h, kind_of(e), p);
        };
        let max_s = 64.0_f32.min(preview_h * 0.5);
        div()
            .w_full()
            .h(px(preview_h))
            .rounded(px(shape::TILE))
            .bg(p.surface0)
            .flex()
            .items_center()
            .justify_center()
            .child(img(image).w(px(max_s)).h(px(max_s)))
            .into_any_element()
    }

    /// The preview of an item with no picture of its own: its kind's Neon tile, large.
    fn kind_well(&mut self, preview_h: f32, kind: FileKind, p: &Palette) -> AnyElement {
        let size = if preview_h >= 140.0 { 88.0 } else { 64.0 };
        let mut well = div()
            .w_full()
            .h(px(preview_h))
            .rounded(px(shape::TILE))
            .bg(p.surface0)
            .flex()
            .items_center()
            .justify_center();
        if let Some(image) = self.app.file_icons.get(kind, size, self.app.scale) {
            well = well.child(img(image).w(px(size)).h(px(size)));
        }
        well.into_any_element()
    }

    fn details_tags(&mut self, sel: &[Entry], p: &Palette, cx: &mut Context<Self>) -> AnyElement {
        let on: Vec<usize> = (0..COUNT)
            .filter(|&i| sel.iter().all(|e| self.app.tags.mask(&e.path) & (1 << i) != 0))
            .collect();
        let mut wrap = div().flex().flex_wrap().items_center().gap(px(6.0));
        for &i in &on {
            let name = self.app.tags.store.name(i).to_owned();
            wrap = wrap.child(
                div()
                    .h(px(26.0))
                    .px(px(10.0))
                    .rounded(px(13.0))
                    .bg(p.surface0)
                    .border_1()
                    .border_color(p.border)
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .child(div().w(px(8.0)).h(px(8.0)).rounded(px(4.0)).bg(super::tag_ui::colour(i)))
                    .child(div().text_size(px(12.0)).text_color(p.text).child(name)),
            );
        }
        wrap = wrap.child(
            div()
                .id("details-add-tag")
                .h(px(26.0))
                .px(px(10.0))
                .rounded(px(13.0))
                .bg(p.surface0)
                .border_1()
                .border_color(p.border)
                .hover(|s| s.bg(p.surface1))
                .cursor_pointer()
                .opacity(0.8)
                .flex()
                .items_center()
                .text_size(px(12.0))
                .text_color(p.subtext)
                .child("+ tag")
                .on_click(cx.listener(|this, _, _, cx| {
                    cx.stop_propagation();
                    this.tag_menu_open = !this.tag_menu_open;
                    if !this.tag_menu_open {
                        this.app.tag_edit = false;
                    }
                    cx.notify();
                })),
        );

        let mut container = div().flex().flex_col().gap(px(8.0)).child(wrap);
        if self.tag_menu_open {
            let paths: Vec<PathBuf> = sel.iter().map(|e| e.path.clone()).collect();
            container = container.child(self.render_inline_tag_menu(&paths, p, cx));
        }
        container.into_any_element()
    }

    fn render_inline_tag_menu(
        &mut self,
        paths: &[PathBuf],
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut box_ = div()
            .w_full()
            .rounded(px(10.0))
            .bg(p.surface0)
            .border_1()
            .border_color(p.border_strong)
            .p(px(6.0))
            .flex()
            .flex_col()
            .gap(px(2.0));

        for i in 0..COUNT {
            let on = paths.iter().all(|pp| self.app.tags.mask(pp) & (1 << i) != 0);
            let mut row = div()
                .id(SharedString::from(format!("details-tag-opt-{i}")))
                .h(px(30.0))
                .px(px(8.0))
                .rounded(px(shape::MENU_ROW))
                .flex()
                .items_center()
                .gap(px(8.0))
                .child(div().w(px(10.0)).h(px(10.0)).rounded(px(5.0)).bg(super::tag_ui::colour(i)));

            if self.app.tag_edit {
                let tf = self.tag_inputs[i].clone();
                tf.update(cx, |f, _| f.set_palette(*p));
                row = row.child(div().flex_1().child(tf));
            } else {
                let name = self.app.tags.store.name(i).to_owned();
                let paths_click = paths.to_vec();
                row = row
                    .cursor_pointer()
                    .hover(|s| s.bg(p.row_hover))
                    .child(div().flex_1().text_size(px(13.0)).text_color(p.text).child(name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        let mut changed = false;
                        for pp in &paths_click {
                            changed |= this.app.tags.store.set(pp, i, !on);
                        }
                        if changed {
                            this.app.tags_changed();
                        }
                        cx.notify();
                    }));
            }
            if on {
                row = row.child(
                    div()
                        .font_family("Segoe Fluent Icons")
                        .text_size(px(11.0))
                        .text_color(p.accent_text)
                        .child(glyph::CHECK.to_string()),
                );
            }
            box_ = box_.child(row);
        }

        let edit_label = if self.app.tag_edit { "Done renaming" } else { "Rename tags…" };
        box_ = box_
            .child(div().my(px(4.0)).h(px(1.0)).bg(p.border))
            .child(
                div()
                    .id("details-tag-rename-toggle")
                    .h(px(28.0))
                    .px(px(8.0))
                    .rounded(px(shape::MENU_ROW))
                    .cursor_pointer()
                    .hover(|s| s.bg(p.row_hover))
                    .flex()
                    .items_center()
                    .gap(px(8.0))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(|this, _, _, cx| {
                        cx.stop_propagation();
                        this.app.tag_edit = !this.app.tag_edit;
                        if this.app.tag_edit {
                            for i in 0..COUNT {
                                let name = this.app.tags.store.name(i).to_owned();
                                this.tag_inputs[i].update(cx, |tf, cx| tf.set_text(name, cx));
                            }
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .font_family("Segoe Fluent Icons")
                            .text_size(px(12.0))
                            .text_color(p.muted)
                            .child(glyph::RENAME.to_string()),
                    )
                    .child(div().text_size(px(12.5)).text_color(p.text).child(edit_label)),
            );

        box_.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_read_naturally() {
        let t = Total { files: 12, folders: 3, bytes: 2048, partial: false };
        assert_eq!(total_text(&t), ("12 files, 3 folders".into(), fsops::format_size(2048)));
        let empty = Total::default();
        assert_eq!(total_text(&empty).0, "0 files");
        let running = Total { files: 1, folders: 0, bytes: 10, partial: true };
        assert!(total_text(&running).1.ends_with("so far…"));
    }

    #[test]
    fn the_line_under_the_name_says_type_size_and_pixels() {
        let e = Entry {
            name: "dock.png".into(),
            key: "dock.png".into(),
            path: PathBuf::from(r"C:\dock.png"),
            is_dir: false,
            size: 4_400_000,
            modified: None,
            modified_text: String::new(),
            kind: "PNG file".into(),
            hidden: false,
        };
        let s = subline(&e, Some((3840, 2160)), false);
        assert!(s.starts_with("PNG · 3840 × 2160 · "), "{s}");
        let dir = Entry { is_dir: true, kind: "Folder".into(), ..e };
        assert_eq!(subline(&dir, None, false), "Folder");
        assert_eq!(subline(&dir, None, true), "Folder · Available online only");
    }
}
