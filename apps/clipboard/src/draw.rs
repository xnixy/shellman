//! Drawing the panel's pieces where the layout puts them: the header, the search field, the cards
//! and the empty states.

use crate::item::{file_name, Content, Item};
use crate::layout::{Layout, Rect};
use gpui::{div, img, px, AnyElement, Entity, FontWeight, IntoElement, ObjectFit, ParentElement, RenderImage, Rgba, Styled, StyledImage};
use shellman_gpui::{Palette, TextField};
use shellman_ui::theme::{glyph, shape};
use std::sync::Arc;

pub const FONT: &str = "Segoe UI";
const ICONS: &str = "Segoe Fluent Icons";
/// Segoe Fluent Icons' filled pin, for a pinned card.
const PINNED: char = '\u{E842}';

fn at(r: Rect) -> gpui::Div {
    div().absolute().left(px(r.x)).top(px(r.y)).w(px(r.w)).h(px(r.h))
}

fn icon(c: char, size: f32, color: Rgba) -> gpui::Div {
    div().font_family(ICONS).text_size(px(size)).text_color(color).flex().items_center().justify_center().child(c.to_string())
}

/// A faint fill that shows over glass; in high contrast, none (an outline is drawn instead).
fn soft(p: &Palette) -> Rgba {
    if p.high_contrast {
        p.bg
    } else {
        p.row_hover
    }
}

/// The title, and Clear all when there is anything to clear.
pub fn header(p: &Palette, l: &Layout, clear: bool, clear_hovered: bool) -> AnyElement {
    let title = at(l.header)
        .flex()
        .items_center()
        .pl(px(4.0))
        .text_size(px(15.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text)
        .child("Clipboard");
    let mut out = div().absolute().size_full().child(title);
    if clear {
        let mut b = at(l.clear)
            .rounded(px(shape::BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(12.0))
            .text_color(p.subtext)
            .child("Clear all");
        if clear_hovered {
            b = b.bg(soft(p)).text_color(p.text);
        }
        if p.high_contrast {
            b = b.border_1().border_color(p.border_strong);
        }
        out = out.child(b);
    }
    out.into_any_element()
}

/// The search field in its wash, with the glass's search glyph.
pub fn search(p: &Palette, l: &Layout, field: &Entity<TextField>) -> AnyElement {
    let r = l.search;
    let mut wash = at(r).rounded(px(shape::FIELD));
    wash = if p.high_contrast { wash.border_1().border_color(p.border_strong) } else { wash.bg(p.field) };
    let glyph = icon(glyph::SEARCH, 14.0, p.muted).absolute().left(px(10.0)).top_0().w(px(18.0)).h(px(r.h));
    let edit = div().absolute().left(px(36.0)).top_0().w(px((r.w - 44.0).max(1.0))).h(px(r.h)).flex().items_center().child(field.clone());
    wash.child(glyph).child(edit).into_any_element()
}

/// What the card shows for its item.
fn preview(p: &Palette, item: &Item, thumb: Option<Arc<RenderImage>>) -> AnyElement {
    match &item.content {
        Content::Text { text, .. } => {
            // At most a few hundred characters go to the text system: the card shows three lines.
            let shown: String = text.chars().take(400).collect::<String>().replace('\t', "    ");
            let shown = shown.trim_matches(|c| c == '\r' || c == '\n').to_owned();
            div()
                .size_full()
                .text_size(px(13.0))
                .line_height(px(17.0))
                .text_color(p.text)
                .overflow_hidden()
                .line_clamp(3)
                .child(if shown.trim().is_empty() { "(blank)".to_owned() } else { shown })
                .into_any_element()
        }
        Content::Image(image) => {
            let size = format!("{} \u{00D7} {}", image.width, image.height);
            let pic = match thumb {
                Some(t) => div().h_full().w(px(96.0)).child(img(t).size_full().object_fit(ObjectFit::Contain)),
                None => icon(glyph::IMAGE, 24.0, p.muted).h_full().w(px(96.0)),
            };
            div()
                .size_full()
                .flex()
                .items_center()
                .gap(px(12.0))
                .child(pic)
                .child(div().text_size(px(12.0)).text_color(p.muted).child(size))
                .into_any_element()
        }
        Content::Files { paths, .. } => {
            let first = paths.first().map(|p| file_name(p)).unwrap_or_default();
            let detail = match paths.len() {
                0 | 1 => paths.first().and_then(|p| p.parent()).map(|d| d.display().to_string()).unwrap_or_default(),
                n => format!("and {} more", n - 1),
            };
            let glyph = if paths.len() == 1 && paths[0].extension().is_none() { glyph::FOLDER } else { glyph::FILE };
            div()
                .size_full()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(icon(glyph, 20.0, p.subtext).w(px(24.0)))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .min_w(px(0.0))
                        .flex_1()
                        .child(div().text_size(px(13.0)).text_color(p.text).truncate().child(first))
                        .child(div().text_size(px(12.0)).text_color(p.muted).truncate().child(detail)),
                )
                .into_any_element()
        }
    }
}

/// How a card's pointer and keyboard state shows.
#[derive(Clone, Copy, Default)]
pub struct CardState {
    pub selected: bool,
    pub hovered: bool,
    pub pin_hovered: bool,
    pub delete_hovered: bool,
}

/// Card `i` for `item`.
pub fn card(p: &Palette, l: &Layout, i: usize, item: &Item, s: CardState, thumb: Option<Arc<RenderImage>>) -> AnyElement {
    let r = l.row(i);
    let mut c = at(r).rounded(px(shape::CARD));
    c = if p.high_contrast {
        c.border_1().border_color(if s.selected { p.accent } else { p.border })
    } else if s.selected {
        c.bg(p.row_selected).border_1().border_color(p.accent_border)
    } else if s.hovered {
        c.bg(p.row_hover)
    } else {
        c.bg(p.field)
    };
    let local = |b: Rect| Rect { x: b.x - r.x, y: b.y - r.y, ..b };
    let pv = local(l.preview(i));
    let button = |b: Rect, ch: char, color: Rgba, hovered: bool| {
        let mut e = at(local(b)).rounded(px(shape::BUTTON)).child(icon(ch, 14.0, color).size_full());
        if hovered {
            e = e.bg(soft(p));
        }
        e
    };
    let (pin_glyph, pin_color) = if item.pinned { (PINNED, p.accent_text) } else { (glyph::PIN, p.muted) };
    // The buttons show on the selected or hovered card, and a pinned card always shows its pin.
    let show_buttons = s.selected || s.hovered;
    c = c.child(at(pv).child(preview(p, item, thumb)));
    if show_buttons || item.pinned {
        c = c.child(button(l.pin(i), pin_glyph, pin_color, s.pin_hovered));
    }
    if show_buttons {
        c = c.child(button(l.delete(i), glyph::DELETE, p.muted, s.delete_hovered));
    }
    c.into_any_element()
}

/// A message in the middle of the list: nothing copied yet, nothing found, the history off. With
/// `button`, a button under it (its rectangle comes from [`button_rect`]).
pub fn empty(p: &Palette, l: &Layout, title: &str, detail: &str, button: Option<(&str, bool)>) -> AnyElement {
    let col = div()
        .absolute()
        .left(px(l.list.x + 16.0))
        .top(px(l.list.y + 40.0))
        .w(px((l.list.w - 32.0).max(1.0)))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(6.0))
        .child(icon(glyph::PASTE, 28.0, p.muted).h(px(40.0)))
        .child(div().text_size(px(14.0)).text_color(p.text).font_weight(FontWeight::SEMIBOLD).child(title.to_owned()))
        .child(div().text_size(px(12.0)).text_color(p.muted).text_center().child(detail.to_owned()));
    let mut out = div().absolute().size_full().child(col);
    if let Some((label, hovered)) = button {
        let mut e = at(button_rect(l))
            .rounded(px(shape::BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .text_size(px(13.0))
            .bg(p.accent)
            .text_color(p.on_accent)
            .child(label.to_owned());
        if hovered {
            e = e.opacity(0.9);
        }
        out = out.child(e);
    }
    out.into_any_element()
}

/// Where [`empty`]'s button is: under the message, with room for two lines of detail.
pub fn button_rect(l: &Layout) -> Rect {
    let w = 120.0;
    Rect { x: l.list.x + (l.list.w - w) / 2.0, y: l.list.y + 170.0, w, h: 32.0 }
}
