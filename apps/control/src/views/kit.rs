//! The control centre's building blocks: a frame's layout (`Ui`), the things a click, a key or a
//! screen reader can reach (`Target`), and the quiet Glasshouse pieces drawn with them: round
//! glyph chips, thin sliders and small buttons, borderless, in the field fill (the text colour,
//! faint), with the accent only for things that are on.
//!
//! The panel is laid out by hand, top to bottom, the way it always was: every piece has a fixed
//! height and is placed at a computed rectangle, so the panel knows its own height (the window
//! is fitted to it), where each item is (for a screen reader) and what Tab goes through, before
//! anything is drawn.

use crate::app::Control;
use gpui::{
    div, px, AnyElement, AnyView, App, AppContext, ClickEvent, Context, Div, InteractiveElement, IntoElement,
    MouseDownEvent, ParentElement, Render, Rgba, SharedString, StatefulInteractiveElement, Styled,
    Window,
};
use shellman_core::system::{media, power};
use shellman_gpui::access::{id_of, Item, Role};
pub use shellman_gpui::theme::{field, mix};
use shellman_gpui::theme::Palette;

/// Spacing, in points.
pub const GAP: f32 = 10.0;
pub const TILE_INSET: f32 = 12.0;
pub const CHIP: f32 = 30.0;
pub const GLYPH: f32 = 16.0;
/// Text sizes, and the height of a line of each.
pub const LABEL: f32 = 13.0;
pub const LABEL_H: f32 = 17.0;
pub const SMALL: f32 = 11.5;
pub const SMALL_H: f32 = 15.0;
/// Corner radii: controls (chips, buttons), rows, cards.
pub const CONTROL_RADIUS: f32 = 8.0;
pub const ROW_RADIUS: f32 = 9.0;
pub const CARD_RADIUS: f32 = 12.0;
pub const FONT: &str = "Segoe UI";
pub const ICON_FONT: &str = "Segoe Fluent Icons";
/// A slider's row, and the glyph before its track.
pub const SLIDER_H: f32 = 26.0;
const SLIDER_GLYPH_W: f32 = 26.0;

/// Everything a click, a key or a screen reader can reach, in the panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Target {
    /// The round buttons of the top row.
    Settings,
    Lock,
    Sleep,
    Power,
    /// One of the power choices (Restart, Shut down, ...).
    Choice(power::Action),
    /// A connectivity tile's body (opens its Settings page), and its chip (the switch), by the
    /// tile's place in `connect::tiles`.
    Tile(usize),
    Chip(usize),
    /// The glyph before the volume slider (mute), and the slider.
    Mute,
    Volume,
    /// An output row, by its place in the list as shown.
    Output(usize),
    Mic,
    SoundLink,
    /// A screen's brightness slider, by its place among the screens.
    Brightness(usize),
    DisplayLink,
    Media(media::Action),
}

impl Target {
    pub fn is_slider(self) -> bool {
        matches!(self, Target::Volume | Target::Brightness(_))
    }

    /// A stable id, for a screen reader and the slider's drag.
    pub fn id(self) -> u64 {
        id_of(format!("{self:?}"))
    }
}

/// A rectangle in points of the panel's content: left, top, width, height.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// `w` by `h`, centred on `(cx, cy)`.
    pub fn centered(cx: f32, cy: f32, w: f32, h: f32) -> Self {
        Self::new(cx - w / 2.0, cy - h / 2.0, w, h)
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn cy(self) -> f32 {
        self.y + self.h / 2.0
    }

    /// Grown by `dx` on the left and right and `dy` on the top and bottom (shrunk when negative).
    pub fn expand(self, dx: f32, dy: f32) -> Self {
        Self::new(self.x - dx, self.y - dy, self.w + 2.0 * dx, self.h + 2.0 * dy)
    }

    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn ltwh(self) -> [f32; 4] {
        [self.x, self.y, self.w, self.h]
    }
}

/// A block placed at `r` in the content.
pub fn at(r: R) -> Div {
    div().absolute().left(px(r.x)).top(px(r.y)).w(px(r.w)).h(px(r.h))
}

/// One frame of the panel being laid out: the elements placed so far (in paint order, the
/// last on top), a cursor going down the column, and what Tab and a screen reader can reach.
pub struct Ui {
    pub p: Palette,
    pub elements: Vec<AnyElement>,
    /// The column: its left edge and width.
    pub left: f32,
    pub width: f32,
    /// Where the next item goes, the space left after each, and the bottom of the last one.
    pub y: f32,
    pub spacing: f32,
    pub last_bottom: f32,
    /// What has the keyboard focus, and whether its ring shows (only after a key moved it).
    focus: Option<Target>,
    ring: bool,
    /// What Tab goes through, top to bottom.
    pub order: Vec<Target>,
    /// What a screen reader hears, when one listens.
    pub items: Vec<Item>,
    listening: bool,
    /// How far the content is scrolled (0 or less): a screen reader's items are in the window's
    /// points, not the content's.
    scroll_y: f32,
}

/// What `Ui::scope` saved, to put back at its end.
pub struct Scope {
    spacing: f32,
}

impl Ui {
    #[allow(clippy::too_many_arguments)]
    pub fn new(p: Palette, left: f32, width: f32, top: f32, spacing: f32, focus: Option<Target>, ring: bool, listening: bool, scroll_y: f32) -> Self {
        Self {
            p,
            elements: Vec::new(),
            left,
            width,
            y: top,
            spacing,
            last_bottom: top,
            focus,
            ring,
            order: Vec::new(),
            items: Vec::new(),
            listening,
            scroll_y,
        }
    }

    /// The next item: the column's width, `h` tall. The cursor moves past it and the spacing.
    pub fn alloc(&mut self, h: f32) -> R {
        let r = R::new(self.left, self.y, self.width, h);
        self.y += h + self.spacing;
        self.last_bottom = r.bottom();
        r
    }

    /// Extra space before the next item (on top of the spacing).
    pub fn space(&mut self, h: f32) {
        self.y += h;
    }

    /// A group of items with their own spacing; `end` puts the outer spacing after the group.
    pub fn scope(&mut self, spacing: f32) -> Scope {
        let saved = Scope { spacing: self.spacing };
        self.spacing = spacing;
        saved
    }

    pub fn end(&mut self, saved: Scope) {
        self.spacing = saved.spacing;
        self.y = self.last_bottom + self.spacing;
    }

    pub fn add(&mut self, e: impl IntoElement) {
        self.elements.push(e.into_any_element());
    }

    /// Where the next element goes, so a backing can be put under what follows (`add_under`).
    pub fn mark(&self) -> usize {
        self.elements.len()
    }

    pub fn add_under(&mut self, mark: usize, e: impl IntoElement) {
        self.elements.insert(mark.min(self.elements.len()), e.into_any_element());
    }

    pub fn focused(&self, t: Target) -> bool {
        self.focus == Some(t)
    }

    /// `t` takes part in Tab; while it has the focus after a key, its ring shows around `r`.
    /// Call after drawing it, so the ring is on top.
    pub fn focusable(&mut self, t: Target, r: R, radius: f32) {
        if self.tab_stop(t) {
            let ring = at(r.expand(2.0, 2.0)).rounded(px(radius + 2.0)).border_2().border_color(self.p.text);
            self.add(ring);
        }
    }

    /// `t` takes part in Tab. True while it has the focus after a key, when its ring shows: for a
    /// control that draws its own ring.
    pub fn tab_stop(&mut self, t: Target) -> bool {
        self.order.push(t);
        self.ring && self.focused(t)
    }

    /// Tell a screen reader about `t` at `r`: its role and name, and `more` of its state.
    pub fn speak(&mut self, t: Target, r: R, role: Role, name: impl FnOnce() -> String, more: impl FnOnce(Item) -> Item) {
        if self.listening {
            let item = Item::new(t.id(), self.window_bounds(r), role, name()).focused(self.focused(t));
            self.items.push(more(item));
        }
    }

    /// Tell a screen reader about a label (`key` makes its id) at `r`.
    pub fn speak_label(&mut self, key: &str, r: R, name: impl FnOnce() -> String) {
        if self.listening {
            self.items.push(Item::new(id_of(key), self.window_bounds(r), Role::Label, name()));
        }
    }

    fn window_bounds(&self, r: R) -> [f32; 4] {
        [r.x, r.y + self.scroll_y, r.w, r.h]
    }
}

/// One line of text in `r`, cut with an ellipsis when it does not fit.
pub fn text(r: R, s: impl Into<SharedString>, size: f32, color: Rgba) -> Div {
    at(r)
        .flex()
        .items_center()
        .text_size(px(size))
        .line_height(px(r.h))
        .text_color(color)
        .child(div().w_full().truncate().child(s.into()))
}

/// A glyph of Segoe Fluent Icons in the colour the element around it has.
pub fn glyph(ch: char, size: f32) -> Div {
    div().font_family(ICON_FONT).text_size(px(size)).line_height(px(size + 4.0)).child(ch.to_string())
}

/// A glyph centred in `r`.
pub fn glyph_at(r: R, ch: char, size: f32, color: Rgba) -> Div {
    at(r).flex().items_center().justify_center().text_color(color).child(glyph(ch, size))
}

/// `c` with the alpha `a` of 255.
pub fn alpha(c: Rgba, a: u8) -> Rgba {
    Rgba { a: a as f32 / 255.0, ..c }
}

/// The hairline of a soft piece: the text colour in high contrast.
pub fn line(p: &Palette) -> Rgba {
    if p.high_contrast {
        p.text
    } else {
        p.border
    }
}

/// The fill and glyph colour of something that is on: the accent fill with its ink. The theme
/// already falls back to the text colour where the accent would hardly show (black on dark, white
/// on light), and in high contrast it is highlight under highlight text.
pub fn on_colors(p: &Palette) -> (Rgba, Rgba) {
    (p.accent, p.on_accent)
}

/// The click handler for `t`.
pub fn click(cx: &mut Context<Control>, t: Target) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    let view = cx.entity().downgrade();
    move |_, window, cx| {
        let _ = view.update(cx, |this, cx| this.click(t, window, cx));
    }
}

/// The right-click handler for `t` (a tile opens its Settings page).
pub fn secondary(cx: &mut Context<Control>, t: Target) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    let view = cx.entity().downgrade();
    move |_, _, cx| {
        let _ = view.update(cx, |this, cx| this.secondary(t, cx));
    }
}

/// A round chip with a glyph, in `r`: filled with the "on" colour when on, faint text when off.
/// Hovered, it steps deeper (high contrast: its outline thickens).
pub fn chip(p: &Palette, r: R, glyph_ch: char, on: bool) -> Div {
    let (on_fill, on_fg) = on_colors(p);
    let (fill, fg) = if on { (on_fill, on_fg) } else { (field(p, false), p.text) };
    // On, the accent leans toward the text colour, which keeps its ink readable; high contrast
    // keeps Windows' highlight pair and shows hover by the outline.
    let hover = if on { mix(fill, p.text, 0.12) } else { field(p, true) };
    let mut el = at(r).rounded(px(CONTROL_RADIUS)).bg(fill).text_color(fg).flex().items_center().justify_center();
    if p.high_contrast {
        el = el.border_1().border_color(p.text).hover(|s| s.border_2());
    } else {
        el = el.hover(move |s| s.bg(hover));
    }
    el.child(glyph(glyph_ch, GLYPH))
}

/// A borderless button with a glyph in `r`, filled with the "on" colour while `active`.
pub fn round_button(ui: &mut Ui, cx: &mut Context<Control>, t: Target, r: R, glyph_ch: char, active: bool, tip: &'static str) {
    let p = ui.p;
    let (on_fill, on_fg) = on_colors(&p);
    let (fill, fg) = if active { (on_fill, on_fg) } else { (field(&p, false), p.text) };
    let hover = field(&p, true);
    let mut el = at(r)
        .id(("button", t.id() as usize))
        .rounded(px(CONTROL_RADIUS))
        .bg(fill)
        .text_color(fg)
        .flex()
        .items_center()
        .justify_center()
        .child(glyph(glyph_ch, GLYPH))
        .on_click(click(cx, t))
        .tooltip(tooltip(tip, p));
    if !active && p.high_contrast {
        el = el.border_1().border_color(p.text).hover(|s| s.border_2());
    } else if !active {
        el = el.hover(move |s| s.bg(hover));
    }
    ui.add(el);
    ui.focusable(t, r, CONTROL_RADIUS);
    // A plain button (Settings, Lock, Sleep invoke); the power one says when its choices show.
    ui.speak(t, r, Role::Button, || if active { format!("{tip}, choices shown") } else { tip.to_owned() }, |i| i);
}

/// A glyph and the shared thin slider after it, on a row of their own. `value` is 0..=1.
/// `name` is what a screen reader calls the slider; `glyph_name` names the glyph as a button
/// (mute, for sound), or None when it is only a picture.
pub fn slider(ui: &mut Ui, cx: &mut Context<Control>, t: Target, value: f32, glyph_ch: char, name: &str, glyph_name: Option<&str>) {
    let p = ui.p;
    let row = ui.alloc(SLIDER_H);
    let icon = R::new(row.x, row.y, SLIDER_GLYPH_W, row.h);
    match glyph_name {
        Some(glyph_name) => {
            let text = p.text;
            let el = at(icon)
                .id("slider-glyph")
                .flex()
                .items_center()
                .justify_center()
                .text_color(p.muted)
                .cursor_pointer()
                .hover(move |s| s.text_color(text))
                .child(glyph(glyph_ch, 15.0))
                .on_click(click(cx, Target::Mute));
            ui.add(el);
            ui.focusable(Target::Mute, icon.expand(-1.0, -1.0), CONTROL_RADIUS);
            ui.speak(Target::Mute, icon, Role::Button, || glyph_name.to_owned(), |i| i);
        }
        None => ui.add(glyph_at(icon, glyph_ch, 15.0, p.muted)),
    }
    let track = R::new(icon.right() + 6.0, row.y, row.right() - icon.right() - 6.0, row.h);
    let weak = cx.entity().downgrade();
    let weak_release = weak.clone();
    let key = t.id();
    let ring = ui.tab_stop(t);
    let el = at(track).flex().items_center().child(
        shellman_gpui::slider::slider(("slider", key as usize), key, value, false, p.text, &p, move |v, _, cx| {
            let _ = weak.update(cx, |this, cx| this.slide(t, v, true, cx));
        })
        .focused(ring)
        // A dragged slider keeps its level until the next reading.
        .on_release(move |_, cx| {
            let _ = weak_release.update(cx, |this, cx| {
                if this.release() {
                    cx.notify();
                }
            });
        }),
    );
    ui.add(el);
    let percent = (value * 100.0).round() as f64;
    ui.speak(t, track, Role::Slider, || name.to_owned(), |i| i.value(percent));
}

/// A small link under a view's controls, `text` with an "open" glyph at its right.
pub fn link(ui: &mut Ui, cx: &mut Context<Control>, t: Target, text_s: &'static str) {
    let p = ui.p;
    let r = ui.alloc(28.0);
    let back = r.expand(4.0, 0.0);
    let (hover_fill, text_c) = (p.row_hover, p.text);
    let hc = p.high_contrast;
    let el = at(back)
        .id(("link", t.id() as usize))
        .rounded(px(ROW_RADIUS))
        .text_color(p.muted)
        .hover(move |s| {
            // High contrast: no wash, an outline in the text colour instead.
            let s = s.text_color(text_c);
            if hc {
                s.border_1().border_color(text_c)
            } else {
                s.bg(hover_fill)
            }
        })
        .on_click(click(cx, t))
        .child(
            div()
                .absolute()
                .left(px(4.0))
                .top_0()
                .h_full()
                .w(px((r.w - 24.0).max(1.0)))
                .flex()
                .items_center()
                .text_size(px(SMALL))
                .child(div().w_full().truncate().child(text_s)),
        )
        .child(
            div()
                .absolute()
                .right(px(4.0))
                .top_0()
                .h_full()
                .w(px(16.0))
                .flex()
                .items_center()
                .justify_center()
                .child(glyph(shellman_ui::theme::glyph::OPEN_EXTERNAL, 10.0)),
        );
    ui.add(el);
    ui.focusable(t, back, ROW_RADIUS);
    ui.speak(t, back, Role::Link, || text_s.to_owned(), |i| i);
}

/// A tooltip: `text` on a small card.
struct Tip {
    text: SharedString,
    p: Palette,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        div()
            .font_family(FONT)
            .text_size(px(12.0))
            .px(px(8.0))
            .py(px(4.0))
            .rounded(px(7.0))
            .bg(Rgba { a: 1.0, ..p.card })
            .border_1()
            .border_color(line(&p))
            .text_color(p.text)
            .child(self.text.clone())
    }
}

pub fn tooltip(text: &'static str, p: Palette) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| cx.new(|_| Tip { text: text.into(), p }).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use shellman_gpui::theme::to_rgba;
    use shellman_ui::theme::window_style::WindowStyle;
    use shellman_ui::theme::{Color32, Colors};

    fn luminance(c: Rgba) -> f32 {
        let ch = |v: f32| if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
    }

    fn contrast(a: Rgba, b: Rgba) -> f32 {
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn black_and_white_accents_fall_back_to_text() {
        for light in [false, true] {
            for accent in [Color32::BLACK, Color32::WHITE, Color32::from_rgb(0, 103, 192)] {
                let c = Colors::new(light, accent);
                let p = Palette::from_colors(&c, WindowStyle::Frosted);
                let (fill, fg) = on_colors(&p);
                assert!(contrast(fill, to_rgba(c.bg)) >= 1.6, "on fill must stand out ({light}, {accent:?})");
                assert!(contrast(fill, fg) >= 3.0, "glyph must read on the fill ({light}, {accent:?})");
            }
        }
    }

    #[test]
    fn the_layout_stacks_items_with_their_spacing() {
        let p = Palette::from_colors(&Colors::new(false, Color32::from_rgb(0, 103, 192)), WindowStyle::Frosted);
        let mut ui = Ui::new(p, 16.0, 328.0, 16.0, 10.0, None, false, false, 0.0);
        let a = ui.alloc(34.0);
        let s = ui.scope(8.0);
        let b = ui.alloc(17.0);
        ui.space(2.0);
        let c = ui.alloc(28.0);
        ui.end(s);
        let d = ui.alloc(1.0);
        assert_eq!(a, R::new(16.0, 16.0, 328.0, 34.0));
        assert_eq!(b.y, 60.0);
        assert_eq!(c.y, 60.0 + 17.0 + 8.0 + 2.0);
        assert_eq!(d.y, c.bottom() + 10.0);
        assert_eq!(ui.last_bottom, d.bottom());
    }

    #[test]
    fn a_hovered_field_is_deeper_and_high_contrast_has_none() {
        let p = Palette::from_colors(&Colors::new(true, Color32::from_rgb(0, 103, 192)), WindowStyle::Frosted);
        assert!(field(&p, true).a > field(&p, false).a);
        let mut hc = p;
        hc.high_contrast = true;
        assert_eq!(field(&hc, true), hc.bg);
        assert_eq!(line(&hc), hc.text);
    }
}
