//! Drawing the two widgets on their glass, as the design has them: Today (the date large, the
//! weather beside it, then the next events or a note) and Now playing (art, title, artist and
//! time, a thin progress line, previous / play-pause / next). The glass itself is the window's.
//! Every piece is placed at its point of the window, as the design measures it.

use super::icons::{self, Pic, SkyPic};
use super::model::{NowModel, TodayModel};
use super::place::{self, ART, NOTE_H, PAD_TOP, PAD_X, PLAY_PAD, ROW_H, ROWS_GAP};
use super::Widgets;
use crate::geom::{pos2, vec2, Rect};
use crate::ui::{at, centred, glyph_at, hline, line, measure, mix, rgba, right, wash};
use gpui::{img, px, svg, AnyElement, Entity, FontWeight, InteractiveElement, IntoElement, MouseButton, ObjectFit, ParentElement, RenderImage, Rgba, StatefulInteractiveElement, Styled, StyledImage, Window};
use shellman_core::system::media::Action;
use shellman_gpui::access::{self, Access, Item as AccessItem, Role};
use shellman_ui::theme::{colors, glyph, shape, with_alpha, Color32};
use std::sync::Arc;

/// What the pointer asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Media(Action),
    /// Open Settings on the Desktop page (a note that needs setting up was clicked).
    Settings,
}

/// The design's dimmer grey (`--dim`), under the muted one.
fn dim() -> Color32 {
    let c = colors();
    if c.high_contrast {
        return c.muted;
    }
    mix(c.muted, if c.light { Color32::WHITE } else { Color32::BLACK }, 0.22)
}

/// What a widget is drawn with: its elements, what it tells a screen reader, and where clicks go.
pub struct Paint<'a> {
    pub window: &'a Window,
    pub access: &'a mut Access,
    pub widgets: Entity<Widgets>,
    /// Arranging: nothing takes clicks or shows hover (the widget is a piece to drag).
    pub arranging: bool,
    pub out: Vec<AnyElement>,
}

impl Paint<'_> {
    fn add(&mut self, e: impl IntoElement) {
        self.out.push(e.into_any_element());
    }

    /// Painted text a screen reader should read: a label over `r`.
    fn label(&mut self, r: Rect, key: &str, text: impl FnOnce() -> String) {
        if self.access.listening() {
            self.access.item(AccessItem::new(access::id_of(("widget label", key)), r.ltwh(), Role::Label, text()));
        }
    }

    /// A picture filling `r`, in `color`.
    fn pic(&mut self, p: Pic, r: Rect, color: Rgba) {
        self.add(at(r).child(svg().path(icons::path(p)).size_full().text_color(color)));
    }

    /// `e` takes a click (unless arranging) and sends `event`.
    fn clickable(&self, e: gpui::Stateful<gpui::Div>, event: Event) -> gpui::Stateful<gpui::Div> {
        if self.arranging {
            return e;
        }
        let widgets = self.widgets.clone();
        e.cursor_pointer().on_click(move |_, _, cx| widgets.update(cx, |w, cx| {
            w.event(event);
            cx.notify();
        }))
    }
}

pub fn today(d: &mut Paint, rect: Rect, m: &TodayModel) {
    let c = colors();
    let (left, right_x) = (rect.left() + PAD_X, rect.right() - PAD_X);
    let top = rect.top() + PAD_TOP;
    let width = right_x - left;
    // The date and weather block as one label: "Sunday, 15, November, 12°, Cloudy, 8° to 13°".
    let head = Rect::from_min_max(pos2(left, top), pos2(right_x, top + place::HEADER_H));
    d.label(head, "today head", || {
        let mut parts = vec![m.weekday.as_str(), m.day.as_str(), m.month.as_str()];
        if let Some(w) = &m.weather {
            parts.extend([w.temp.as_str(), w.line.as_str(), w.range.as_str()]);
        }
        crate::text::spoken(&parts)
    });
    // The date.
    d.add(line(left, top + 11.0, width, m.weekday.clone(), 14.0, FontWeight::NORMAL, rgba(c.muted)));
    d.add(line(left - 3.0, top + 26.0 + 32.0, width, m.day.clone(), 64.0, FontWeight::LIGHT, rgba(c.text)));
    d.add(line(left, top + 26.0 + 64.0 + 4.0 + 11.0, width, m.month.clone(), 14.0, FontWeight::SEMIBOLD, rgba(c.text)));
    // The weather, right-aligned beside it.
    if let Some(w) = &m.weather {
        let temp_w = measure(d.window, &w.temp, 34.0, FontWeight::LIGHT);
        d.add(right(right_x, top + 17.0, width / 2.0, w.temp.clone(), 34.0, FontWeight::LIGHT, rgba(c.text)));
        let icon = Rect::from_center_size(pos2(right_x - temp_w - 8.0 - 13.0, top + 17.0), vec2(26.0, 26.0));
        d.pic(Pic::Sky(SkyPic::from(w.sky)), icon, rgba(c.muted));
        d.add(right(right_x, top + 34.0 + 6.0 + 9.0, width / 2.0, w.line.clone(), 12.0, FontWeight::NORMAL, rgba(dim())));
        d.add(right(right_x, top + 34.0 + 6.0 + 9.0 + 18.0, width / 2.0, w.range.clone(), 12.0, FontWeight::NORMAL, rgba(dim())));
    }
    let mut y = top + place::HEADER_H + ROWS_GAP;
    if let Some(h) = &m.heading {
        d.add(hline(left, right_x, y, rgba(c.hairline)));
        d.add(line(left, y + place::HEADING_H / 2.0 + 1.0, width, h.clone(), 12.0, FontWeight::SEMIBOLD, rgba(dim())));
        d.label(Rect::from_min_max(pos2(left, y), pos2(right_x, y + place::HEADING_H)), "today heading", || h.clone());
        y += place::HEADING_H;
    }
    // The times' column: the design's 46 pt, wider for "10:05 PM" on a 12-hour clock.
    let time_w = m.rows.iter().map(|r| measure(d.window, &r.time, 14.0, FontWeight::SEMIBOLD)).fold(46.0_f32, f32::max);
    for (n, row) in m.rows.iter().enumerate() {
        d.label(Rect::from_min_max(pos2(left, y), pos2(right_x, y + ROW_H)), &format!("today row {n}"), || {
            crate::text::spoken(&[&row.time, &row.title, row.chip.as_deref().unwrap_or(""), &row.detail])
        });
        d.add(hline(left, right_x, y, rgba(c.hairline)));
        let line1 = y + 11.0 + 11.0;
        let line2 = y + 11.0 + 22.0 + 2.0 + 9.0;
        d.add(line(left, line1, time_w + 4.0, row.time.clone(), 14.0, FontWeight::SEMIBOLD, rgba(c.text)));
        let x = left + time_w + 14.0;
        let mut room = right_x - x;
        if let Some(chip) = &row.chip {
            let w = measure(d.window, chip, 12.0, FontWeight::SEMIBOLD) + 22.0;
            let r = Rect::from_min_size(pos2(right_x - w, y + 11.0), vec2(w, 26.0));
            // The one thing to look at ("Now", "in 5 min"): a pill in the main button's colours.
            d.add(at(r).rounded(px(13.0)).bg(rgba(c.primary)));
            d.add(centred(r.center().x, r.center().y, w, chip.clone(), 12.0, FontWeight::SEMIBOLD, rgba(c.on_primary)));
            room -= w + 10.0;
        }
        let weight = if row.next { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
        d.add(line(x, line1, room, row.title.clone(), 14.0, weight, rgba(c.text)));
        let mut dx = x;
        if let Some(dot) = row.color {
            d.add(at(Rect::from_center_size(pos2(x + 3.5, line2), vec2(7.0, 7.0))).rounded_full().bg(rgba(dot)));
            dx += 12.0;
        }
        d.add(line(dx, line2, right_x - dx, row.detail.clone(), 12.0, FontWeight::NORMAL, rgba(dim())));
        y += ROW_H;
    }
    if let Some(note) = &m.note {
        let h = if note.detail.is_some() { NOTE_H } else { place::NOTE_ONE_H };
        let r = Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), y + h));
        let spoken = crate::text::spoken(&[&note.title, note.detail.as_deref().unwrap_or("")]);
        if note.settings {
            // A note that opens Settings is a button; otherwise a line to read.
            let hover = rgba(wash(c.row_hover));
            let hc = c.high_contrast;
            let text = rgba(c.text);
            let area = at(r.shrink2(vec2(8.0, 2.0))).id("today note").rounded(px(shape::MENU_ROW)).hover(move |s| if hc { s.border(px(1.0)).border_color(text) } else { s.bg(hover) });
            let area = d.clickable(area, Event::Settings);
            d.add(area);
            if d.access.listening() {
                d.access.item(AccessItem::new(access::id_of("today note"), r.ltwh(), Role::Button, spoken));
            }
        } else {
            d.label(r, "today note", || spoken);
        }
        d.add(hline(left, right_x, y, rgba(c.hairline)));
        let line1 = if note.detail.is_some() { y + 22.0 } else { y + h / 2.0 + 1.0 };
        let line2 = y + 11.0 + 22.0 + 2.0 + 9.0;
        let weight = if note.strong { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
        d.add(line(left, line1, width, note.title.clone(), 14.0, weight, rgba(if note.strong { c.text } else { c.muted })));
        if let Some(detail) = &note.detail {
            d.add(line(left, line2, width, detail.clone(), 12.0, FontWeight::NORMAL, rgba(dim())));
        }
    }
}

/// `1:52`, `1:02:05`.
pub fn clock(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// The art's place when there is no art: a faint tile with a note glyph.
fn no_art(d: &mut Paint, r: Rect) {
    let c = colors();
    d.add(at(r).rounded(px(shape::TILE)).bg(rgba(wash(c.field))));
    d.add(glyph_at(r.center().x, r.center().y, glyph::AUDIO, 22.0, rgba(c.muted)));
}

/// Now playing while arranging with nothing playing: where it will be, and what it is.
pub fn playing_stand_in(d: &mut Paint, rect: Rect) {
    let c = colors();
    let inner = rect.shrink(PLAY_PAD);
    let art_rect = Rect::from_min_size(inner.min, vec2(ART, ART));
    no_art(d, art_rect);
    let x = art_rect.right() + 14.0;
    let room = inner.right() - x;
    d.add(line(x, inner.center().y - 10.0, room, "Now playing", 14.0, FontWeight::SEMIBOLD, rgba(c.text)));
    d.add(line(x, inner.center().y + 11.0, room, "Shows when music or a video plays", 12.5, FontWeight::NORMAL, rgba(c.muted)));
    d.label(inner, "now playing stand-in", || "Now playing, shows when music or a video plays".to_owned());
}

/// A round media button: a picture, a hover wash (an outline in high contrast) and a click.
/// `name` is what a screen reader says.
#[allow(clippy::too_many_arguments)]
fn media_button(d: &mut Paint, id: &'static str, name: &str, center: crate::geom::Pos2, hit: f32, pic: Pic, side: f32, enabled: bool, event: Event) {
    let c = colors();
    let r = Rect::from_center_size(center, vec2(hit, hit));
    let quiet = if enabled { rgba(c.muted) } else { rgba(with_alpha(c.muted, 90)) };
    let (hover, text, hc) = (rgba(wash(c.row_hover)), rgba(c.text), c.high_contrast);
    let mut el = at(r).id(id).group(id).rounded_full();
    if enabled && !d.arranging {
        el = el.hover(move |s| if hc { s.border(px(1.0)).border_color(text) } else { s.bg(hover) });
        el = d.clickable(el, event);
    }
    let icon = Rect::from_center_size(pos2(hit / 2.0, hit / 2.0), vec2(side, side));
    let mut picture = svg().path(icons::path(pic)).size_full().text_color(quiet);
    if enabled && !d.arranging {
        picture = picture.group_hover(id, move |s| s.text_color(text));
    }
    d.add(el.child(at(icon).child(picture)));
    if d.access.listening() {
        d.access.item(AccessItem::new(access::id_of(("media", id)), r.ltwh(), Role::Button, name).enabled(enabled));
    }
}

pub fn playing(d: &mut Paint, rect: Rect, m: &NowModel, art: Option<Arc<RenderImage>>) {
    let c = colors();
    let inner = rect.shrink(PLAY_PAD);
    let art_rect = Rect::from_min_size(inner.min, vec2(ART, ART));
    match art {
        Some(image) => d.add(at(art_rect).child(img(image).size_full().object_fit(ObjectFit::Cover).rounded(px(shape::TILE)))),
        None => no_art(d, art_rect),
    }
    // The buttons, right to left: next (4 pt from the edge), play/pause, previous, 14 pt apart.
    let right_x = inner.right() - 4.0;
    let cy = inner.center().y;
    let next_c = pos2(right_x - 7.5, cy);
    let play_c = pos2(right_x - 15.0 - 14.0 - 18.0, cy);
    let prev_c = pos2(play_c.x - 18.0 - 14.0 - 7.5, cy);
    media_button(d, "prev", "Previous", prev_c, 28.0, Pic::Previous, 15.0, m.can_previous, Event::Media(Action::Previous));
    // Play / pause is the widget's main button: near-black on light, near-white on dark (in high
    // contrast the highlight, under highlight text).
    let r = Rect::from_center_size(play_c, vec2(36.0, 36.0));
    let fill = if m.can_toggle { rgba(c.primary) } else { rgba(with_alpha(c.primary, 120)) };
    let hover = rgba(mix(c.primary, c.bg, 0.12));
    let mut play = at(r).id("play").rounded_full().bg(fill);
    if m.can_toggle && !d.arranging {
        let (hc, text) = (c.high_contrast, rgba(c.text));
        play = play.hover(move |s| if hc { s.border(px(1.0)).border_color(text) } else { s.bg(hover) });
        play = d.clickable(play, Event::Media(Action::PlayPause));
    }
    let (pic, nudge) = if m.playing { (Pic::Pause, 0.0) } else { (Pic::Play, 1.0) };
    let icon = Rect::from_center_size(pos2(18.0 + nudge, 18.0), vec2(14.0, 14.0));
    d.add(play.child(at(icon).child(svg().path(icons::path(pic)).size_full().text_color(rgba(c.on_primary)))));
    if d.access.listening() {
        let name = if m.playing { "Pause" } else { "Play" };
        d.access.item(AccessItem::new(access::id_of(("media", "play")), r.ltwh(), Role::Button, name).enabled(m.can_toggle));
    }
    media_button(d, "next", "Next", next_c, 28.0, Pic::Next, 15.0, m.can_next, Event::Media(Action::Next));
    // Title, artist and time, the progress line.
    let x = art_rect.right() + 14.0;
    let room = (prev_c.x - 7.5 - 14.0 - x).max(10.0);
    let has_bar = m.duration > 0.0;
    let block = 20.0 + 3.0 + 18.0 + if has_bar { 9.0 + 4.0 } else { 0.0 };
    let y0 = cy - block / 2.0;
    d.add(line(x, y0 + 10.0, room, m.title.clone(), 14.0, FontWeight::SEMIBOLD, rgba(c.text)));
    d.label(Rect::from_min_size(pos2(x, y0), vec2(room, block)), "now playing", || crate::text::spoken(&["Now playing", &m.title, &m.line]));
    d.add(line(x, y0 + 23.0 + 9.0, room, m.line.clone(), 12.0, FontWeight::NORMAL, rgba(c.muted)));
    if has_bar {
        let bar = Rect::from_min_size(pos2(x, y0 + 20.0 + 3.0 + 18.0 + 9.0), vec2(room, 4.0));
        // Progress, so the accent on the track (grey and the highlight in high contrast).
        d.add(at(bar).rounded(px(2.0)).bg(rgba(c.track)));
        let f = (m.position / m.duration).clamp(0.0, 1.0) as f32;
        if f > 0.0 {
            let done = Rect::from_min_size(bar.min, vec2((bar.width() * f).max(4.0), 4.0));
            d.add(at(done).rounded(px(2.0)).bg(rgba(c.accent_fill)));
        }
    }
}

/// Arrange mode's cover over a widget: takes the press that starts its drag, and wears the
/// accent ring (heavier when the widget is the chosen piece).
pub fn arrange_cover(r: Rect, radius: f32, selected: bool, on_down: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut gpui::App) + 'static) -> AnyElement {
    let accent = shellman_gpui::theme::Palette::current().accent;
    at(r)
        .id("arrange widget")
        .occlude()
        .rounded(px(radius))
        .border(px(crate::arrange::ring_width(selected)))
        .border_color(accent)
        .cursor(gpui::CursorStyle::OpenHand)
        .on_mouse_down(MouseButton::Left, on_down)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_clock() {
        assert_eq!(clock(112.4), "1:52");
        assert_eq!(clock(243.0), "4:03");
        assert_eq!(clock(3725.0), "1:02:05");
        assert_eq!(clock(-3.0), "0:00");
    }
}
