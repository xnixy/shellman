//! Small pieces the bars draw on their islands: hover washes, chips, round icon buttons, the
//! switch, and the hover tip.

use super::paint::{faded, mix, rgb, theme, with_alpha, Align2, Font, Theme, TRANSPARENT, WHITE};
use super::{Resp, Sense, Ui};
use crate::geom::{pos2, vec2, Rect, Vec2};
use gpui::Rgba;
use shellman_gpui::access::Role;
use std::hash::Hash;

/// In high contrast, where there is no colour for a hover wash, an outline in the text colour.
pub fn contrast_outline(ui: &mut Ui, rect: Rect, radius: f32, on: bool) {
    let t = theme();
    if t.high_contrast && on {
        ui.stroke(rect, radius, 1.0, t.text);
    }
}

/// A soft highlight behind a bar item while it is hovered or pressed.
pub fn highlight(ui: &mut Ui, rect: Rect, resp: &Resp, radius: f32) {
    let t = theme();
    contrast_outline(ui, rect, radius, resp.hovered() || resp.is_pointer_button_down_on());
    let fill = if resp.is_pointer_button_down_on() {
        t.press_soft
    } else if resp.hovered() {
        t.hover_soft
    } else {
        return;
    };
    ui.fill(rect, radius, fill);
}

/// The faint fill and line of a soft chip (or a card) on glass, and its hovered fill. In high
/// contrast both fills are the window colour and the line is the text colour.
pub fn soft_colors(t: &Theme) -> (Rgba, Rgba, Rgba) {
    if t.high_contrast {
        return (t.bg, t.bg, t.text);
    }
    if t.light {
        let black = |a: u8| with_alpha(rgb(0, 0, 0), a);
        (black(18), black(30), black(26))
    } else {
        let white = |a: u8| with_alpha(WHITE, a);
        (white(22), white(36), white(23))
    }
}

/// How a chip is filled.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Chip {
    /// A faint fill and a hairline: a button.
    Soft,
    /// The accent, for the one that matters.
    Accent,
    /// Nothing until hovered.
    Plain,
}

const CHIP_PAD: f32 = 12.0;
const CHIP_ICON_W: f32 = 20.0;

fn chip_font(kind: Chip) -> Font {
    if kind == Chip::Accent {
        Font::semibold(13.0)
    } else {
        Font::new(13.0)
    }
}

/// How wide a chip with `label` (and an icon, if any) is.
pub fn chip_width(ui: &mut Ui, label: &str, icon: bool, kind: Chip) -> f32 {
    let text = ui.text_width(label, chip_font(kind));
    (text + if icon { CHIP_ICON_W } else { 0.0 } + CHIP_PAD * 2.0).ceil()
}

/// A chip in `rect`: a rounded label, with a glyph before it if `icon` is given.
pub fn chip(ui: &mut Ui, rect: Rect, key: impl Hash, label: &str, icon: Option<char>, kind: Chip) -> Resp {
    let t = theme();
    let resp = ui.interact(rect, key, Sense::Click);
    ui.speak(&resp, Role::Button, || label.to_owned());
    let hovered = resp.hovered();
    let (soft, soft_hover, line) = soft_colors(&t);
    let (fill, stroke, text) = match kind {
        Chip::Soft => (if hovered { soft_hover } else { soft }, Some(line), t.text),
        Chip::Plain => (if hovered { soft_hover } else { TRANSPARENT }, None, t.text),
        Chip::Accent => {
            // Under the pointer it leans toward the text colour, so `on_accent` keeps its contrast.
            let fill = if hovered && !t.high_contrast { mix(t.accent, t.text, 0.12) } else { t.accent };
            (fill, None, t.on_accent)
        }
    };
    let r = rect.height() / 2.0;
    match stroke {
        Some(line) => ui.fill_stroke(rect, r, fill, 1.0, line),
        None => ui.fill(rect, r, fill),
    }
    if hovered && kind != Chip::Accent {
        contrast_outline(ui, rect, r, true);
    }
    let mut x = rect.left() + CHIP_PAD;
    if let Some(g) = icon {
        ui.glyph(pos2(x + 7.0, rect.center().y), g, 12.0, text);
        x += CHIP_ICON_W;
    }
    let room = Rect::from_min_max(pos2(x, rect.top()), pos2(rect.right() - CHIP_PAD + 2.0, rect.bottom()));
    ui.text_in(room, label, chip_font(kind), text, false);
    resp
}

/// A round icon button centred in `rect`. `danger` turns it red when hovered (a close button).
/// `name` is what a screen reader calls it.
pub fn round_icon(ui: &mut Ui, rect: Rect, key: impl Hash, g: char, danger: bool, name: &str) -> Resp {
    let t = theme();
    let resp = ui.interact(rect, key, Sense::Click);
    ui.speak(&resp, Role::Button, || name.to_owned());
    let radius = rect.width().min(rect.height()) / 2.0;
    let mut fg = t.text;
    if resp.hovered() {
        let mut fill = if danger { rgb(196, 43, 28) } else { soft_colors(&t).1 };
        if danger {
            fg = WHITE;
        }
        // High contrast has no red: a hovered close button is highlight under highlight text.
        if t.high_contrast && danger {
            fg = t.on_accent;
            fill = t.accent;
        }
        ui.circle(rect.center(), radius, fill);
        if t.high_contrast && !danger {
            ui.circle_stroke(rect.center(), radius - 0.5, 1.0, t.text);
        }
    }
    ui.glyph(rect.center(), g, 11.0, fg);
    resp
}

/// A switch's track: a 38x22 pill, its knob 3 pt in from the ends.
pub const SWITCH: Vec2 = Vec2::new(38.0, 22.0);
const KNOB_INSET: f32 = 3.0;

/// Off: `surface1` track with a `text` knob. On: the accent with an `on_accent` knob.
pub fn switch(ui: &mut Ui, track: Rect, key: u64, on: bool, hovered: bool) {
    let c = theme();
    let t = ui.animate_bool(key, on, 0.1);
    let r = track.height() / 2.0 - KNOB_INSET;
    let x = track.left() + KNOB_INSET + r + (track.width() - 2.0 * (KNOB_INSET + r)) * t;
    let round = track.height() / 2.0;
    let knob_r = if hovered { r + 0.5 } else { r };
    if c.high_contrast {
        let (fill, knob) = if on { (c.accent, c.on_accent) } else { (c.bg, c.text) };
        ui.fill_stroke(track, round, fill, 1.0, c.text);
        ui.circle(pos2(x, track.center().y), knob_r - 1.0, knob);
        return;
    }
    ui.fill(track, round, mix(c.surface1, c.accent, t));
    if t < 1.0 {
        ui.stroke(track, round, 1.0, faded(c.border, 1.0 - t));
    }
    ui.circle(pos2(x, track.center().y), knob_r, mix(c.text, c.on_accent, t));
}

/// The hover tip: a small popover under `anchor` (over it when there is no room below), kept
/// inside the window.
pub(super) fn tooltip(ui: &mut Ui, anchor: Rect, text: &str) {
    let t = theme();
    let font = Font::new(12.5);
    let lines: Vec<&str> = text.lines().collect();
    let widths: Vec<f32> = lines.iter().map(|l| ui.text_width(l, font)).collect();
    let line_h = font.line_h();
    let w = widths.iter().copied().fold(0.0, f32::max) + 16.0;
    let h = line_h * lines.len() as f32 + 8.0;
    let window = ui.max_rect();
    let x = (anchor.center().x - w / 2.0).clamp(window.left() + 2.0, (window.right() - w - 2.0).max(window.left() + 2.0));
    let below = anchor.bottom() + 4.0;
    let y = if below + h <= window.bottom() { below } else { (anchor.top() - 4.0 - h).max(window.top()) };
    let rect = Rect::from_min_size(pos2(x, y), vec2(w, h));
    ui.on_top(|ui| {
        if !t.high_contrast {
            ui.shadow(rect, 6.0, 1.0, 6.0, t.shadow);
        }
        ui.fill_stroke(rect, 6.0, t.popup, 1.0, t.border);
        for (i, line) in lines.iter().enumerate() {
            ui.text(pos2(rect.left() + 8.0, rect.top() + 4.0 + i as f32 * line_h), Align2::LEFT_TOP, *line, font, t.text);
        }
    });
}
