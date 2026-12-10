//! Self-contained single-line GPUI `TextField` entity (`7 pt` Guesthouse field styling), with
//! IME, selection, clipboard shortcuts, and mouse caret placement.

use crate::line_edit::{EditMods, KeyEditOutcome, LineEdit};
use crate::theme::Palette;
use gpui::{
    div, fill, point, px, relative, size, App, Bounds, ClipboardItem, ContentMask, Context,
    DispatchPhase, Element, ElementId, ElementInputHandler, Entity, EntityInputHandler, FocusHandle,
    Focusable, GlobalElementId, Hsla, InteractiveElement, IntoElement, KeyDownEvent, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PaintQuad, ParentElement, Pixels, TextAlign,
    Point, Render, ShapedLine, SharedString, Style, Styled, TextRun, UTF16Selection, UnderlineStyle,
    Window,
};
use gpui::prelude::FluentBuilder;
use std::ops::Range;

#[derive(Clone)]
struct FieldLayout {
    bounds: Bounds<Pixels>,
    line: Option<ShapedLine>,
    scroll: Pixels,
}

impl FieldLayout {
    fn x_for(&self, at: usize) -> Pixels {
        self.bounds.left() - self.scroll + self.line.as_ref().map_or(px(0.), |l| l.x_for_index(at))
    }

    fn index_for(&self, position: Point<Pixels>) -> usize {
        let x = position.x - self.bounds.left() + self.scroll;
        self.line.as_ref().map_or(0, |l| l.closest_index_for_x(x))
    }
}

/// Reusable single-line text input entity.
pub struct TextField {
    edit: LineEdit,
    placeholder: String,
    focus_handle: FocusHandle,
    field_layout: Option<FieldLayout>,
    dragging: bool,
    disabled: bool,
    palette: Palette,
    /// Drawn without its own box, to sit inside a search pill that draws one.
    bare: bool,
    /// The text's size in pixels; the window's small size (0.875 rem) when None.
    text_size: Option<f32>,
}

impl TextField {
    pub fn new(initial: impl Into<String>, placeholder: impl Into<String>, palette: Palette, cx: &mut Context<Self>) -> Self {
        Self {
            edit: LineEdit::new(initial),
            placeholder: placeholder.into(),
            focus_handle: cx.focus_handle(),
            field_layout: None,
            dragging: false,
            disabled: false,
            palette,
            bare: false,
            text_size: None,
        }
    }

    /// Sizes the text at `px` pixels instead of the window's small size (0.875 rem).
    pub fn set_text_size(&mut self, px: f32) {
        self.text_size = Some(px);
    }

    /// Draws the field without its own box, for a pill (`crate::titlebar::search_pill`) that has one.
    pub fn set_bare(&mut self, bare: bool) {
        self.bare = bare;
    }

    /// Whether the field has the keyboard focus.
    pub fn is_focused(&self, window: &Window) -> bool {
        !self.disabled && self.focus_handle.is_focused(window)
    }

    pub fn text(&self) -> &str {
        &self.edit.text
    }

    pub fn set_text(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.edit.set_text(text.into());
        cx.notify();
    }

    /// Replaces the text and puts the caret at its end, as when a completion is taken.
    pub fn set_text_caret_end(&mut self, text: impl Into<String>, cx: &mut Context<Self>) {
        self.edit.set_text(text.into());
        let end = self.edit.text.len();
        self.edit.selection = end..end;
        self.edit.reversed = false;
        cx.notify();
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        if self.disabled != disabled {
            self.disabled = disabled;
            cx.notify();
        }
    }

    pub fn set_palette(&mut self, palette: Palette) {
        self.palette = palette;
    }

    pub fn set_placeholder(&mut self, placeholder: impl Into<String>) {
        self.placeholder = placeholder.into();
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.edit.selection = 0..self.edit.text.len();
        self.edit.reversed = false;
        cx.notify();
    }

    pub fn select_chars(&mut self, end_chars: usize, cx: &mut Context<Self>) {
        let byte_end = self
            .edit
            .text
            .char_indices()
            .nth(end_chars)
            .map_or(self.edit.text.len(), |(idx, _)| idx);
        self.edit.selection = 0..byte_end;
        self.edit.reversed = false;
        cx.notify();
    }

    fn place_caret(&mut self, position: Point<Pixels>, extend: bool, drag: bool, cx: &mut Context<Self>) {
        let Some(layout) = &self.field_layout else {
            return;
        };
        let at = layout.index_for(position);
        self.edit.unmark();
        self.edit.move_to(at, extend);
        self.dragging = drag;
        cx.notify();
    }

    fn on_key_down(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        if self.disabled {
            return;
        }
        let mods = EditMods {
            ctrl: event.keystroke.modifiers.control,
            shift: event.keystroke.modifiers.shift,
            alt: event.keystroke.modifiers.alt,
        };
        match self.edit.key(&event.keystroke.key, mods) {
            KeyEditOutcome::Changed | KeyEditOutcome::Moved => cx.notify(),
            KeyEditOutcome::Copy(s) => {
                if !s.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(s));
                }
            }
            KeyEditOutcome::Cut(s) => {
                cx.write_to_clipboard(ClipboardItem::new_string(s));
                cx.notify();
            }
            KeyEditOutcome::Paste => {
                if let Some(item) = cx.read_from_clipboard() {
                    if let Some(text) = item.text() {
                        self.edit.insert(&text);
                        cx.notify();
                    }
                }
            }
            KeyEditOutcome::Submit | KeyEditOutcome::Escape | KeyEditOutcome::Ignored => {}
        }
    }
}

impl Focusable for TextField {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl EntityInputHandler for TextField {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.edit.bytes_of_utf16(&range_utf16);
        actual_range.replace(self.edit.utf16_of_range(&range));
        Some(self.edit.text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.edit.utf16_of_range(&self.edit.selection),
            reversed: self.edit.reversed,
        })
    }

    fn marked_text_range(&self, _window: &mut Window, _cx: &mut Context<Self>) -> Option<Range<usize>> {
        self.edit.marked.as_ref().map(|r| self.edit.utf16_of_range(r))
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        if self.edit.marked.is_some() {
            self.edit.unmark();
            cx.notify();
        }
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let range = range_utf16.map(|r| self.edit.bytes_of_utf16(&r));
        self.edit.replace(range, text);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        text: &str,
        selected_utf16: Option<Range<usize>>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.disabled {
            return;
        }
        let range = range_utf16.map(|r| self.edit.bytes_of_utf16(&r));
        let in_text = LineEdit::new(text);
        let selected = selected_utf16.map(|r| in_text.bytes_of_utf16(&r));
        self.edit.replace_and_mark(range, text, selected);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: Range<usize>,
        _element_bounds: Bounds<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.field_layout.as_ref()?;
        let range = self.edit.bytes_of_utf16(&range_utf16);
        Some(Bounds::from_corners(
            point(layout.x_for(range.start), layout.bounds.top()),
            point(layout.x_for(range.end), layout.bounds.bottom()),
        ))
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        let layout = self.field_layout.as_ref()?;
        layout.bounds.contains(&point).then(|| self.edit.utf16_of(layout.index_for(point)))
    }
}

impl Render for TextField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette;
        let focused = !self.disabled && self.focus_handle.is_focused(window);
        let border = if focused { p.accent } else { p.border_strong };
        let accent: Hsla = p.accent.into();

        div()
            .id("text-field")
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::on_key_down))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseDownEvent, window, cx| {
                    if !this.disabled {
                        this.focus_handle.focus(window, cx);
                    }
                }),
            )
            .w_full()
            .flex()
            .items_center()
            .when(!self.bare, |d| {
                d.h(px(34.)).px(px(10.)).rounded(px(7.)).bg(p.surface0).border_1().border_color(border)
            })
            .when(self.bare, |d| d.h_full())
            .text_sm()
            .when_some(self.text_size, |d, size| d.text_size(px(size)))
            .text_color(if self.disabled { p.muted } else { p.text })
            .child(FieldText {
                edit: self.edit.clone(),
                view: cx.entity(),
                placeholder: SharedString::from(self.placeholder.clone()),
                text: if self.disabled { p.muted.into() } else { p.text.into() },
                muted: p.muted.into(),
                caret: accent,
                selection: Hsla { a: 0.30, ..accent },
            })
    }
}

struct FieldText {
    edit: LineEdit,
    view: Entity<TextField>,
    placeholder: SharedString,
    text: Hsla,
    muted: Hsla,
    caret: Hsla,
    selection: Hsla,
}

struct Prepainted {
    layout: FieldLayout,
    line: ShapedLine,
    selection: Option<PaintQuad>,
    caret: Option<PaintQuad>,
}

impl Element for FieldText {
    type RequestLayoutState = ();
    type PrepaintState = Prepainted;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        style.size.height = window.line_height().into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Prepainted {
        let edit = &self.edit;
        let style = window.text_style();
        let empty = edit.text.is_empty();
        let (shown, color) = if empty {
            (self.placeholder.clone(), self.muted)
        } else {
            (SharedString::from(edit.text.clone()), self.text)
        };
        let run = TextRun {
            len: shown.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs: Vec<TextRun> = match edit.marked.clone().filter(|_| !empty) {
            Some(marked) => {
                let underline = UnderlineStyle { color: Some(color), thickness: px(1.), wavy: false };
                [
                    TextRun { len: marked.start, ..run.clone() },
                    TextRun { len: marked.end - marked.start, underline: Some(underline), ..run.clone() },
                    TextRun { len: shown.len() - marked.end, ..run },
                ]
                .into_iter()
                .filter(|r| r.len > 0)
                .collect()
            }
            None => vec![run],
        };
        let font_size = style.font_size.to_pixels(window.rem_size());
        let line = window.text_system().shape_line(shown, font_size, &runs, None);

        let width = bounds.size.width;
        let caret_x = if empty { px(0.) } else { line.x_for_index(edit.caret()) };
        let mut scroll = self.view.read(cx).field_layout.as_ref().map_or(px(0.), |l| l.scroll);
        if caret_x - scroll > width - px(2.) {
            scroll = caret_x - width + px(2.);
        }
        if caret_x < scroll {
            scroll = caret_x;
        }
        let overflow = if empty { px(0.) } else { (line.width - width + px(2.)).max(px(0.)) };
        scroll = scroll.min(overflow).max(px(0.));

        let layout = FieldLayout { bounds, line: (!empty).then(|| line.clone()), scroll };
        let (selection, caret) = if edit.selection.is_empty() {
            let x = layout.x_for(edit.caret());
            (None, Some(fill(Bounds::new(point(x, bounds.top()), size(px(1.5), bounds.size.height)), self.caret)))
        } else {
            let from = point(layout.x_for(edit.selection.start), bounds.top());
            let to = point(layout.x_for(edit.selection.end), bounds.bottom());
            (Some(fill(Bounds::from_corners(from, to), self.selection)), None)
        };
        Prepainted { layout, line, selection, caret }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut (),
        prepainted: &mut Prepainted,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.view.read(cx).focus_handle.clone();
        let handler = ElementInputHandler::new(bounds, self.view.clone());
        window.handle_input(&focus_handle, handler, cx);

        let origin = point(bounds.left() - prepainted.layout.scroll, bounds.top());
        let line_height = window.line_height();
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            if let Some(selection) = prepainted.selection.take() {
                window.paint_quad(selection);
            }
            let _ = prepainted.line.paint(origin, line_height, TextAlign::Left, None, window, cx);
            if focus_handle.is_focused(window) {
                if let Some(caret) = prepainted.caret.take() {
                    window.paint_quad(caret);
                }
            }
        });

        let view = self.view.clone();
        window.on_mouse_event(move |event: &MouseDownEvent, phase, _window, cx| {
            if phase == DispatchPhase::Bubble && event.button == MouseButton::Left && bounds.contains(&event.position) {
                view.update(cx, |view, cx| view.place_caret(event.position, event.modifiers.shift, true, cx));
            }
        });
        let view = self.view.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, _window, cx| {
            if phase == DispatchPhase::Bubble && event.pressed_button == Some(MouseButton::Left) {
                view.update(cx, |view, cx| {
                    if view.dragging {
                        view.place_caret(event.position, true, true, cx);
                    }
                });
            }
        });
        let view = self.view.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _window, cx| {
            if phase == DispatchPhase::Bubble {
                view.update(cx, |view, _| view.dragging = false);
            }
        });

        let layout = prepainted.layout.clone();
        self.view.update(cx, |view, _| view.field_layout = Some(layout));
    }
}
