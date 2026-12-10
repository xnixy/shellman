//! Everything around the text: the title bar with the tabs (as Terminal's), the menu bar (File,
//! Edit, View, each shellman's own glass menu), the find bar floating over the text, the banner
//! for a file changed elsewhere, the status bar, the dialogs, and the items a screen reader is
//! told about.

use super::editor::EditorElement;
use super::{Cmd, Dialog, NotepadView};
use crate::doc::Disk;
use crate::encoding::{Encoding, LineEnding};
use gpui::{
    canvas, div, prelude::FluentBuilder, px, AnyElement, App, Bounds, Context, Div, FontWeight, InteractiveElement,
    IntoElement, MouseButton, ParentElement, Pixels, Render, Rgba, ScrollEvent, SharedString, StatefulInteractiveElement,
    Styled, Window, WindowControlArea,
};
use shellman_gpui::access::{id_of, Item, Role};
use shellman_gpui::components::{primary_button, secondary_button};
use shellman_gpui::menu::Entry;
use shellman_gpui::titlebar::{caption_buttons, search_pill, TITLEBAR_H};
use shellman_gpui::Palette;
use shellman_ui::theme::glyph;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const MENU_BAR_H: f32 = 34.0;
const STATUS_H: f32 = 28.0;
const ICONS: &str = "Segoe Fluent Icons";

type Anchors = Rc<RefCell<HashMap<String, Bounds<Pixels>>>>;

/// Records where its parent (which must be `relative`) is drawn, under `key`.
fn mark(anchors: &Anchors, key: impl Into<String>) -> impl IntoElement {
    let anchors = anchors.clone();
    let key = key.into();
    canvas(move |b, _, _| {
        anchors.borrow_mut().insert(key, b);
    }, |_, _, _, _| {})
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn icon(glyph: char, size: f32, color: Rgba) -> Div {
    div().font_family(ICONS).text_size(px(size)).text_color(color).child(SharedString::from(glyph.to_string()))
}

/// A small square button with a glyph, lit when `on`.
fn tool_button(id: &'static str, glyph: char, on: bool, p: &Palette) -> gpui::Stateful<Div> {
    let hover = p.row_hover;
    div()
        .id(id)
        .w(px(28.))
        .h(px(28.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .cursor_pointer()
        .when(on, |d| d.bg(p.accent_bg).border_1().border_color(p.accent_border))
        .hover(move |s| s.bg(hover))
        .child(icon(glyph, 12., if on { p.accent_text } else { p.subtext }))
}

/// A small square button with a short text ("Aa"), lit when `on`.
fn text_toggle(id: &'static str, label: &'static str, on: bool, p: &Palette) -> gpui::Stateful<Div> {
    let hover = p.row_hover;
    div()
        .id(id)
        .h(px(28.))
        .min_w(px(28.))
        .px(px(6.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .when(on, |d| d.bg(p.accent_bg).border_1().border_color(p.accent_border))
        .text_color(if on { p.accent_text } else { p.subtext })
        .hover(move |s| s.bg(hover))
        .child(label)
}

impl NotepadView {
    // --- The title bar and its tabs ----------------------------------------------------------------

    fn title_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let mut tabs = div().id("notepad-tabs").flex().items_center().gap(px(4.)).overflow_x_scroll().max_w(px(760.));
        for (i, d) in self.docs.iter().enumerate() {
            let id = d.id;
            let shown = i == self.active;
            let dirty = d.is_dirty();
            let hover = p.row_hover;
            let mut tab = div()
                .id(("tab", id as usize))
                .relative()
                .h(px(30.))
                .min_w(px(96.))
                .max_w(px(220.))
                .pl(px(10.))
                .pr(px(4.))
                .rounded(px(8.))
                .when(shown, |t| t.bg(p.surface0).border_1().border_color(p.border))
                .flex()
                .items_center()
                .gap(px(7.))
                .cursor_pointer()
                .hover(move |s| if shown { s } else { s.bg(hover) })
                .child(mark(&self.anchors, format!("tab{id}")))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        if let Some(i) = this.docs.iter().position(|d| d.id == id) {
                            this.select_tab(i);
                            this.tab_drag = Some(id);
                        }
                        window.focus(&this.focus, cx);
                        cx.notify();
                    }),
                )
                .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, _| this.tab_drag = None))
                .on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, _, cx| this.close_tab(id, cx)))
                .on_mouse_move(cx.listener(move |this, e: &gpui::MouseMoveEvent, _, cx| {
                    let Some(dragged) = this.tab_drag else { return };
                    if e.pressed_button != Some(MouseButton::Left) {
                        this.tab_drag = None;
                        return;
                    }
                    let (Some(from), Some(to)) = (this.docs.iter().position(|d| d.id == dragged), this.docs.iter().position(|d| d.id == id)) else {
                        return;
                    };
                    if from != to {
                        let doc = this.docs.remove(from);
                        this.docs.insert(to, doc);
                        this.active = to;
                        cx.notify();
                    }
                }))
                .child(icon(glyph::DOC, 12., if shown { p.accent } else { p.muted }).flex_shrink_0())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_x_hidden()
                        .whitespace_nowrap()
                        .text_size(px(12.))
                        .font_weight(if shown { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                        .text_color(if shown { p.text } else { p.subtext })
                        .child(SharedString::from(d.name())),
                );
            if dirty {
                tab = tab.child(div().w(px(6.)).h(px(6.)).rounded(px(999.)).bg(p.accent).flex_shrink_0());
            }
            tab = tab.child(
                div()
                    .id(("tab-close", id as usize))
                    .w(px(20.))
                    .h(px(20.))
                    .rounded(px(5.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .hover(move |s| s.bg(hover))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.close_tab(id, cx);
                    }))
                    .child(icon(glyph::CLOSE, 9., p.muted)),
            );
            tabs = tabs.child(tab);
        }
        let new_tab = tool_button("new-tab", glyph::ADD, false, &p)
            .relative()
            .child(mark(&self.anchors, "new-tab"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, _, window, cx| this.run(Cmd::New, window, cx)));
        div()
            .h(px(TITLEBAR_H))
            .w_full()
            .flex_shrink_0()
            .pl(px(8.))
            .flex()
            .items_center()
            .gap(px(4.))
            .child(tabs)
            .child(new_tab)
            .child(div().flex_1().min_w(px(32.)).h_full().window_control_area(WindowControlArea::Drag))
            .child(caption_buttons(true, window.is_maximized(), true, &p))
    }

    // --- The menu bar -------------------------------------------------------------------------------

    fn menu_bar(&mut self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let mut bar = div().h(px(MENU_BAR_H)).w_full().flex_shrink_0().px(px(6.)).flex().items_center().gap(px(2.));
        for (key, label) in [("file", "File"), ("edit", "Edit"), ("view", "View")] {
            let hover = p.row_hover;
            bar = bar.child(
                div()
                    .id(key)
                    .relative()
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .text_size(px(13.))
                    .text_color(p.text)
                    .cursor_pointer()
                    .hover(move |s| s.bg(hover))
                    .child(mark(&self.anchors, key))
                    .child(label)
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_click(cx.listener(move |this, _, window, cx| this.open_bar_menu(key, false, window, cx))),
            );
        }
        bar.child(div().flex_1().h_full().window_control_area(WindowControlArea::Drag))
    }

    pub(crate) fn open_bar_menu(&mut self, which: &str, keyboard: bool, window: &mut Window, cx: &mut Context<Self>) {
        let entries = match which {
            "edit" => edit_entries(self, cx, false),
            "view" => view_entries(self),
            "encoding" => encoding_entries(self),
            "eol" => eol_entries(self),
            _ => file_entries(self),
        };
        if let Some(at) = self.anchor_of(which, window) {
            self.open_menu(entries, at, keyboard, cx);
        }
    }

    // --- The find bar -------------------------------------------------------------------------------

    fn find_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.find.open {
            return None;
        }
        let p = self.palette;
        let q = self.find.query.clone();
        let find_focused = self.find.find_field.read(cx).is_focused(window);
        let replace_focused = self.find.replace_field.read(cx).is_focused(window);
        let (count, count_color) = match &self.find.matcher {
            Err(e) => (e.clone(), p.danger_text),
            Ok(None) => (String::new(), p.muted),
            Ok(Some(_)) => match self.find_count() {
                Some((0, _)) => ("No results".to_owned(), p.danger_text),
                Some((n, Some(i))) if n < super::COUNT_CAP => (format!("{i} of {n}"), p.subtext),
                Some((n, _)) if n >= super::COUNT_CAP => (format!("{n}+"), p.subtext),
                Some((n, _)) => (format!("{n} found"), p.subtext),
                None => (String::new(), p.muted),
            },
        };
        let first = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .child(
                tool_button("find-more", if self.find.replace { glyph::SORT_UP } else { glyph::SORT_DOWN }, false, &p)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.find.replace = !this.find.replace;
                        cx.notify();
                    })),
            )
            .child(div().relative().child(search_pill(self.find.find_field.clone(), 220., find_focused, &p)).child(mark(&self.anchors, "find-field")))
            .child(div().w(px(70.)).text_size(px(11.5)).text_color(count_color).whitespace_nowrap().overflow_x_hidden().child(count))
            .child(tool_button("find-prev", glyph::UP, false, &p).on_click(cx.listener(|this, _, _, cx| {
                this.find_step(true);
                cx.notify();
            })))
            .child(tool_button("find-next", glyph::SORT_DOWN, false, &p).on_click(cx.listener(|this, _, _, cx| {
                this.find_step(false);
                cx.notify();
            })))
            .child(text_toggle("find-case", "Aa", q.match_case, &p).on_click(cx.listener(|this, _, _, cx| this.set_option(|q| q.match_case = !q.match_case, cx))))
            .child(text_toggle("find-word", "W", q.whole_word, &p).on_click(cx.listener(|this, _, _, cx| this.set_option(|q| q.whole_word = !q.whole_word, cx))))
            .child(text_toggle("find-regex", ".*", q.regex, &p).on_click(cx.listener(|this, _, _, cx| this.set_option(|q| q.regex = !q.regex, cx))))
            .child(tool_button("find-close", glyph::CLOSE, false, &p).on_click(cx.listener(|this, _, window, cx| this.close_find(window, cx))));
        let mut card = div()
            .id("find-bar")
            .occlude()
            .absolute()
            .top(px(6.))
            .right(px(16.))
            .p(px(6.))
            .rounded(px(10.))
            .bg(p.popup)
            .border_1()
            .border_color(if p.high_contrast { p.text } else { p.border_strong })
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(6.))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(first);
        if self.find.replace {
            card = card.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .pl(px(32.))
                    .child(div().relative().child(search_pill(self.find.replace_field.clone(), 220., replace_focused, &p)).child(mark(&self.anchors, "replace-field")))
                    .child(secondary_button("replace-one", "Replace", false, &p, cx.listener(|this, _, _, cx| this.replace_one(cx))).h(px(28.)))
                    .child(secondary_button("replace-all", "Replace all", false, &p, cx.listener(|this, _, _, cx| this.replace_all(cx))).h(px(28.))),
            );
        }
        Some(card.into_any_element())
    }

    // --- The banner, the status bar -----------------------------------------------------------------

    fn banner(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.palette;
        let d = self.doc();
        let (text, buttons): (&str, Vec<(&'static str, &'static str, Cmd)>) = match d.disk {
            Disk::Changed => ("This file was changed by another program.", vec![("banner-reload", "Reload", Cmd::Reload), ("banner-keep", "Keep mine", Cmd::KeepMine)]),
            Disk::Gone => ("This file was deleted or moved. Save it to keep it.", vec![("banner-keep", "Keep", Cmd::KeepMine)]),
            Disk::Same => return None,
        };
        let mut row = div()
            .w_full()
            .flex_shrink_0()
            .px(px(14.))
            .py(px(6.))
            .bg(p.warn_bg)
            .border_b_1()
            .border_color(p.border)
            .flex()
            .items_center()
            .gap(px(10.))
            .child(icon('\u{E7BA}', 13., p.warn))
            .child(div().flex_1().text_size(px(12.5)).text_color(p.text).child(text));
        for (id, label, cmd) in buttons {
            row = row.child(secondary_button(id, label, false, &p, cx.listener(move |this, _, window, cx| this.run(cmd.clone(), window, cx))).h(px(26.)));
        }
        Some(row)
    }

    fn status_bar(&mut self, cx: &mut Context<Self>) -> Div {
        let p = self.palette;
        let d = self.doc();
        let head = d.sel.head;
        let mut left = format!("Ln {}, Col {}", head.line + 1, d.buf.char_of_col(head) + 1);
        if !d.sel.is_empty() {
            let r = d.sel.range();
            if r.end.line - r.start.line < 20_000 {
                left.push_str(&format!("  ·  {} selected", d.buf.char_count(r)));
            } else {
                left.push_str(&format!("  ·  {} lines selected", r.end.line - r.start.line + 1));
            }
        }
        let note = self.note.as_ref().map(|(n, _)| n.clone());
        let item = |id: &'static str, text: String, p: &Palette| {
            let hover = p.row_hover;
            div()
                .id(id)
                .relative()
                .h(px(22.))
                .px(px(8.))
                .rounded(px(5.))
                .flex()
                .items_center()
                .cursor_pointer()
                .hover(move |s| s.bg(hover))
                .child(text)
        };
        let eol = if d.mixed_eol { format!("{} (mixed)", d.eol.label()) } else { d.eol.label().to_owned() };
        div()
            .h(px(STATUS_H))
            .w_full()
            .flex_shrink_0()
            .px(px(10.))
            .border_t_1()
            .border_color(p.border)
            .flex()
            .items_center()
            .gap(px(6.))
            .text_size(px(12.))
            .text_color(p.subtext)
            .child(div().pl(px(4.)).whitespace_nowrap().child(left))
            .child(div().flex_1().min_w_0().overflow_x_hidden().whitespace_nowrap().pl(px(12.)).text_color(p.text).children(note))
            .child(item("zoom", format!("{}%", (self.settings.zoom * 100.0).round()), &p).on_click(cx.listener(|this, _, window, cx| this.run(Cmd::ZoomReset, window, cx))))
            .child(div().w(px(1.)).h(px(14.)).bg(p.border))
            .child(
                item("eol", eol, &p)
                    .child(mark(&self.anchors, "eol"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_bar_menu("eol", false, window, cx))),
            )
            .child(div().w(px(1.)).h(px(14.)).bg(p.border))
            .child(
                item("encoding", d.encoding.label(), &p)
                    .child(mark(&self.anchors, "encoding"))
                    .on_click(cx.listener(|this, _, window, cx| this.open_bar_menu("encoding", false, window, cx))),
            )
    }

    // --- Dialogs ------------------------------------------------------------------------------------

    fn dialog_card(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let p = self.palette;
        let dialog = self.dialog.as_ref()?;
        let name_of = |id: u64| self.docs.iter().find(|d| d.id == id).map(|d| d.name()).unwrap_or_default();
        let (title, text, buttons): (String, String, Vec<AnyElement>) = match dialog {
            Dialog::Unsaved { id, .. } => (
                format!("Save changes to \"{}\"?", name_of(*id)),
                "Your changes will be lost if you don't save them.".into(),
                vec![
                    primary_button("unsaved-save", "Save", false, &p, cx.listener(|this, _, _, cx| this.answer_unsaved(Some(true), cx))).into_any_element(),
                    secondary_button("unsaved-drop", "Don't save", false, &p, cx.listener(|this, _, _, cx| this.answer_unsaved(Some(false), cx))).into_any_element(),
                    secondary_button("unsaved-cancel", "Cancel", false, &p, cx.listener(|this, _, window, cx| {
                        this.answer_unsaved(None, cx);
                        window.focus(&this.focus, cx);
                    }))
                    .into_any_element(),
                ],
            ),
            Dialog::Lossy { id, .. } => (
                format!("Some characters in \"{}\" can't be saved as ANSI", name_of(*id)),
                "Save it as UTF-8 to keep every character, or as ANSI with a question mark in place of each one that can't be written.".into(),
                vec![
                    primary_button("lossy-utf8", "Save as UTF-8", false, &p, cx.listener(|this, _, _, cx| this.answer_lossy(Some(true), cx))).into_any_element(),
                    secondary_button("lossy-anyway", "Save as ANSI", false, &p, cx.listener(|this, _, _, cx| this.answer_lossy(Some(false), cx))).into_any_element(),
                    secondary_button("lossy-cancel", "Cancel", false, &p, cx.listener(|this, _, _, cx| this.answer_lossy(None, cx))).into_any_element(),
                ],
            ),
            Dialog::Error { title, text } => (
                title.clone(),
                text.clone(),
                vec![primary_button("error-ok", "OK", false, &p, cx.listener(|this, _, window, cx| {
                    this.dialog = None;
                    window.focus(&this.focus, cx);
                    cx.notify();
                }))
                .into_any_element()],
            ),
            Dialog::GoTo => {
                let field = self.goto_field.clone();
                let count = self.doc().buf.line_count();
                (
                    "Go to line".into(),
                    format!("A line number from 1 to {count}"),
                    vec![
                        div().w(px(160.)).child(field).into_any_element(),
                        primary_button("goto-go", "Go to", false, &p, cx.listener(|this, _, window, cx| this.go_to_line(window, cx))).into_any_element(),
                        secondary_button("goto-cancel", "Cancel", false, &p, cx.listener(|this, _, window, cx| {
                            this.dialog = None;
                            window.focus(&this.focus, cx);
                            cx.notify();
                        }))
                        .into_any_element(),
                    ],
                )
            }
        };
        let _ = window;
        let card = div()
            .id("dialog-card")
            .relative()
            .w(px(460.))
            .rounded(px(shellman_ui::theme::shape::DIALOG))
            .bg(p.popup)
            .border_1()
            .border_color(if p.high_contrast { p.text } else { p.border_strong })
            .p(px(22.))
            .shadow_lg()
            .flex()
            .flex_col()
            .gap(px(10.))
            .on_click(|_, _, cx| cx.stop_propagation())
            .child(mark(&self.anchors, "dialog"))
            .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title))
            .child(div().text_size(px(13.)).text_color(p.subtext).child(text))
            .child(div().mt(px(8.)).flex().items_center().gap(px(10.)).children(buttons));
        Some(
            div()
                .id("dialog-scrim")
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .bg(p.modal_scrim)
                .occlude()
                .flex()
                .items_center()
                .justify_center()
                .child(card)
                .into_any_element(),
        )
    }

    // --- Screen readers -----------------------------------------------------------------------------

    fn describe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.access.take_focus() {
            if id == id_of("editor") {
                window.focus(&self.focus, cx);
            }
        }
        if !self.access.listening() {
            let size = window.viewport_size();
            self.access.publish((f32::from(size.width), f32::from(size.height)), window.scale_factor());
            return;
        }
        let at = |key: &str| self.anchors.borrow().get(key).map(|b| [f32::from(b.left()), f32::from(b.top()), f32::from(b.size.width), f32::from(b.size.height)]);
        let mut items = Vec::new();
        for (i, d) in self.docs.iter().enumerate() {
            if let Some(b) = at(&format!("tab{}", d.id)) {
                let name = if d.is_dirty() { format!("{}, unsaved changes", d.name()) } else { d.name() };
                items.push(Item::new(id_of(("tab", d.id)), b, Role::Tab, name).selected(i == self.active));
            }
        }
        if let Some(b) = at("new-tab") {
            items.push(Item::new(id_of("new-tab"), b, Role::Button, "New tab"));
        }
        for (key, name) in [("file", "File"), ("edit", "Edit"), ("view", "View")] {
            if let Some(b) = at(key) {
                items.push(Item::new(id_of(key), b, Role::MenuItem, name));
            }
        }
        if let Some(l) = &self.layout {
            let b = l.bounds;
            let d = self.doc();
            let line: String = d.buf.line(d.sel.head.line).chars().take(2000).collect();
            let mut item = Item::new(id_of("editor"), [f32::from(b.left()), f32::from(b.top()), f32::from(b.size.width), f32::from(b.size.height)], Role::TextInput, format!("Text editor, {}", d.name()))
                .focused(self.focus.is_focused(window));
            item.text = Some(line);
            items.push(item);
        }
        if self.find.open {
            for (key, name, field) in [("find-field", "Find", self.find.find_field.clone()), ("replace-field", "Replace with", self.find.replace_field.clone())] {
                if let Some(b) = at(key) {
                    let f = field.read(cx);
                    let mut item = Item::new(id_of(key), b, Role::TextInput, name).focused(f.is_focused(window));
                    item.text = Some(f.text().to_owned());
                    items.push(item);
                }
            }
        }
        let d = self.doc();
        if let Some(b) = at("eol") {
            items.push(Item::new(id_of("eol"), b, Role::Button, format!("Line endings: {}", d.eol.label())));
        }
        if let Some(b) = at("encoding") {
            items.push(Item::new(id_of("encoding"), b, Role::Button, format!("Encoding: {}", d.encoding.label())));
        }
        if let Some(b) = at("encoding") {
            let pos = format!("Line {}, column {}", d.sel.head.line + 1, d.buf.char_of_col(d.sel.head) + 1);
            items.push(Item::new(id_of("position"), [10.0, b[1], 160.0, b[3]], Role::Label, pos));
        }
        if self.dialog.is_some() {
            if let Some(b) = at("dialog") {
                items.push(Item::new(id_of("dialog"), b, Role::Group, "Dialog"));
            }
        }
        for item in items {
            self.access.item(item);
        }
        let size = window.viewport_size();
        self.access.publish((f32::from(size.width), f32::from(size.height)), window.scale_factor());
    }
}

impl Render for NotepadView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.find.open {
            self.sync_find(cx);
        }
        let p = self.palette;
        let d = self.doc();
        let title = format!("{}{} - Notepad", if d.is_dirty() { "*" } else { "" }, d.name());
        let loading = d.loading.then(|| format!("Opening {}…", d.name()));
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        let bar = self.title_bar(window, cx);
        let menus = self.menu_bar(cx);
        let banner = self.banner(cx);
        let find = self.find_bar(window, cx);
        let status = self.settings.status_bar.then(|| self.status_bar(cx));
        let dialog = self.dialog_card(window, cx);
        self.describe(window, cx);

        let editor = div()
            .id("editor")
            .relative()
            .flex_1()
            .min_h_0()
            .w_full()
            .track_focus(&self.focus)
            .on_scroll(cx.listener(|this, e: &ScrollEvent, _, cx| this.wheel(e, cx)))
            .child(EditorElement { view: cx.entity() })
            .children(loading.map(|text| {
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(13.))
                    .text_color(p.subtext)
                    .child(text)
            }))
            .children(find);

        div()
            .id("notepad")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(p.bg)
            .font_family("Segoe UI")
            .text_color(p.text)
            .on_key_down(cx.listener(Self::on_key_down))
            .child(bar)
            .child(menus)
            .child(div().w_full().h(px(1.)).flex_shrink_0().bg(p.border))
            .children(banner)
            .child(editor)
            .children(status)
            .children(dialog)
    }
}

// --- Menus ----------------------------------------------------------------------------------------

fn file_entries(v: &NotepadView) -> Vec<Entry<Cmd>> {
    let d = v.doc();
    vec![
        Entry::item(Cmd::New, "&New tab").icon(glyph::ADD).hint("Ctrl+N"),
        Entry::item(Cmd::Open, "&Open…").icon(glyph::FOLDER).hint("Ctrl+O"),
        Entry::separator(),
        Entry::item(Cmd::Save, "&Save").icon('\u{E74E}').hint("Ctrl+S").enabled(!d.loading),
        Entry::item(Cmd::SaveAs, "Save &as…").hint("Ctrl+Shift+S").enabled(!d.loading),
        Entry::item(Cmd::SaveAll, "Save a&ll").hint("Ctrl+Alt+S").enabled(v.docs.iter().any(|d| d.is_dirty() && d.path.is_some())),
        Entry::separator(),
        Entry::item(Cmd::Print, "&Print…").icon('\u{E749}').hint("Ctrl+P").enabled(!d.loading),
        Entry::separator(),
        Entry::item(Cmd::CloseTab, "&Close tab").icon(glyph::CLOSE).hint("Ctrl+W"),
        Entry::item(Cmd::Exit, "E&xit"),
    ]
}

/// The Edit menu, and (with `context`) the text's right-click menu.
pub(crate) fn edit_entries(v: &NotepadView, cx: &App, context: bool) -> Vec<Entry<Cmd>> {
    let d = v.doc();
    let has_sel = !d.sel.is_empty();
    let can_paste = cx.read_from_clipboard().and_then(|c| c.text()).is_some_and(|t| !t.is_empty());
    let mut e = vec![
        Entry::item(Cmd::Undo, "&Undo").icon(glyph::UNDO).hint("Ctrl+Z").enabled(d.history.can_undo()),
        Entry::item(Cmd::Redo, "&Redo").icon('\u{E7A6}').hint("Ctrl+Y").enabled(d.history.can_redo()),
        Entry::separator(),
        Entry::item(Cmd::Cut, "Cu&t").icon(glyph::CUT).hint("Ctrl+X").enabled(has_sel),
        Entry::item(Cmd::Copy, "&Copy").icon(glyph::COPY).hint("Ctrl+C").enabled(has_sel),
        Entry::item(Cmd::Paste, "&Paste").icon(glyph::PASTE).hint("Ctrl+V").enabled(can_paste),
        Entry::item(Cmd::Delete, "De&lete").icon(glyph::DELETE).hint("Del").enabled(has_sel),
        Entry::separator(),
    ];
    if !context {
        e.extend([
            Entry::item(Cmd::Find, "&Find…").icon(glyph::SEARCH).hint("Ctrl+F"),
            Entry::item(Cmd::FindNext, "Find &next").hint("F3"),
            Entry::item(Cmd::FindPrev, "Find pre&vious").hint("Shift+F3"),
            Entry::item(Cmd::Replace, "R&eplace…").hint("Ctrl+H"),
            Entry::item(Cmd::GoTo, "&Go to…").hint("Ctrl+G"),
            Entry::separator(),
        ]);
    }
    e.push(Entry::item(Cmd::SelectAll, "Select &all").hint("Ctrl+A"));
    if !context {
        e.push(Entry::item(Cmd::TimeDate, "Time/&Date").icon('\u{E787}').hint("F5"));
    }
    e
}

fn view_entries(v: &NotepadView) -> Vec<Entry<Cmd>> {
    vec![
        Entry::submenu(
            "&Zoom",
            vec![
                Entry::item(Cmd::ZoomIn, "Zoom &in").hint("Ctrl+Plus"),
                Entry::item(Cmd::ZoomOut, "Zoom &out").hint("Ctrl+Minus"),
                Entry::item(Cmd::ZoomReset, "&Restore default zoom").hint("Ctrl+0"),
            ],
        )
        .icon('\u{E71E}'),
        Entry::item(Cmd::StatusBar, "&Status bar").checked(v.settings.status_bar),
        Entry::item(Cmd::WordWrap, "&Word wrap").checked(v.settings.word_wrap).hint("Alt+Z"),
    ]
}

fn encoding_entries(v: &NotepadView) -> Vec<Entry<Cmd>> {
    let d = v.doc();
    let mut e = vec![Entry::heading("Save with")];
    for enc in Encoding::ALL {
        e.push(Entry::item(Cmd::SaveWith(enc), enc.label()).checked(d.encoding == enc));
    }
    e.push(Entry::separator());
    let can_reopen = d.path.is_some() && !d.is_dirty() && !d.loading;
    let reopen: Vec<Entry<Cmd>> = Encoding::ALL.iter().map(|&enc| Entry::item(Cmd::ReopenWith(enc), enc.label()).enabled(can_reopen)).collect();
    e.push(Entry::submenu("&Reopen with", reopen));
    e
}

fn eol_entries(v: &NotepadView) -> Vec<Entry<Cmd>> {
    let d = v.doc();
    let mut e = vec![Entry::heading("Line endings")];
    for eol in LineEnding::ALL {
        e.push(Entry::item(Cmd::Eol(eol), eol.label()).checked(d.eol == eol && !d.mixed_eol));
    }
    e
}
