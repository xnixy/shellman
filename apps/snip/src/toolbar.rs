//! The overlay's toolbar: a pill at the top of the monitor the pointer was on, with the four
//! modes and a close button. Where its parts go, in the overlay's points; tested without windows.

use shellman_core::settings::snip::Mode;

pub const BUTTON: f32 = 40.0;
pub const GAP: f32 = 4.0;
pub const PAD: f32 = 4.0;
/// Room for the line between the modes and the close button.
pub const DIVIDER: f32 = 9.0;
pub const TOP: f32 = 20.0;
pub const HEIGHT: f32 = BUTTON + 2.0 * PAD;
/// Under the pill: a line saying what to do.
pub const HINT_GAP: f32 = 8.0;
pub const HINT_H: f32 = 26.0;

/// One of the toolbar's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Mode(Mode),
    Close,
}

impl Button {
    pub const ALL: [Button; 5] =
        [Button::Mode(Mode::Rectangle), Button::Mode(Mode::Window), Button::Mode(Mode::FullScreen), Button::Mode(Mode::FreeForm), Button::Close];

    /// What a screen reader calls it.
    pub fn name(self) -> String {
        match self {
            Button::Mode(m) => format!("{} snip", m.label()),
            Button::Close => "Close the snipping tool".into(),
        }
    }

    /// Its Segoe Fluent Icons glyph.
    pub fn glyph(self) -> char {
        match self {
            Button::Mode(Mode::Rectangle) => '\u{F407}',
            Button::Mode(Mode::Window) => '\u{E737}',
            Button::Mode(Mode::FullScreen) => '\u{E740}',
            Button::Mode(Mode::FreeForm) => '\u{F408}',
            Button::Close => '\u{E711}',
        }
    }
}

/// The pill on a monitor `width` points wide: `[left, top, width, height]`.
pub fn pill(width: f32) -> [f32; 4] {
    let w = PAD * 2.0 + BUTTON * 5.0 + GAP * 3.0 + DIVIDER;
    [((width - w) / 2.0).round(), TOP, w, HEIGHT]
}

/// Each button's place, in `Button::ALL`'s order.
pub fn buttons(width: f32) -> [[f32; 4]; 5] {
    let [l, t, _, _] = pill(width);
    let mut x = l + PAD;
    std::array::from_fn(|i| {
        if i == 4 {
            x += DIVIDER - GAP;
        }
        let r = [x, t + PAD, BUTTON, BUTTON];
        x += BUTTON + GAP;
        r
    })
}

/// The hint under the pill, centred on it: `[left, top, width, height]` for a hint `text_w`
/// points wide.
pub fn hint(width: f32, text_w: f32) -> [f32; 4] {
    let [_, t, _, h] = pill(width);
    let w = text_w + 28.0;
    [((width - w) / 2.0).round(), t + h + HINT_GAP, w, HINT_H]
}

/// What the overlay says to do in each mode.
pub fn hint_text(mode: Mode) -> &'static str {
    match mode {
        Mode::Rectangle => "Drag to snip a rectangle. Esc to cancel",
        Mode::Window => "Click a window to snip it, or Enter for the one in front. Esc to cancel",
        Mode::FullScreen => "Click a screen to snip it, or Enter for this one. Esc to cancel",
        Mode::FreeForm => "Draw around what to snip. Esc to cancel",
    }
}

/// Which button is at `p`, if any.
pub fn button_at(width: f32, p: (f32, f32)) -> Option<Button> {
    buttons(width)
        .iter()
        .position(|[l, t, w, h]| p.0 >= *l && p.0 < l + w && p.1 >= *t && p.1 < t + h)
        .map(|i| Button::ALL[i])
}

/// Whether `p` is on the pill (where a press does not start a snip).
pub fn on_pill(width: f32, p: (f32, f32)) -> bool {
    let [l, t, w, h] = pill(width);
    p.0 >= l && p.0 < l + w && p.1 >= t && p.1 < t + h
}

/// The mode after `m`, or before it, round the four.
pub fn step(m: Mode, back: bool) -> Mode {
    let i = Mode::ALL.iter().position(|x| *x == m).unwrap_or(0);
    let n = Mode::ALL.len();
    Mode::ALL[if back { (i + n - 1) % n } else { (i + 1) % n }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pill_is_centred_with_the_close_button_set_apart() {
        let [l, t, w, h] = pill(1000.0);
        assert_eq!((t, h), (TOP, 48.0));
        assert_eq!(w, 4.0 * 2.0 + 200.0 + 12.0 + 9.0);
        assert_eq!(l, ((1000.0 - w) / 2.0f32).round());
        let b = buttons(1000.0);
        assert_eq!(b[0][0], l + PAD);
        assert_eq!(b[1][0] - b[0][0], BUTTON + GAP);
        assert_eq!(b[4][0] - b[3][0], BUTTON + DIVIDER, "the divider's room before close");
        assert_eq!(b[4][0] + BUTTON + PAD, l + w, "close ends at the pill's edge");
    }

    #[test]
    fn buttons_are_found_where_they_are() {
        let b = buttons(800.0);
        let mid = |r: [f32; 4]| (r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
        assert_eq!(button_at(800.0, mid(b[1])), Some(Button::Mode(Mode::Window)));
        assert_eq!(button_at(800.0, mid(b[4])), Some(Button::Close));
        assert_eq!(button_at(800.0, (5.0, 5.0)), None);
        // Between two buttons: on the pill, on no button.
        let between = (b[0][0] + BUTTON + GAP / 2.0, b[0][1] + 5.0);
        assert_eq!(button_at(800.0, between), None);
        assert!(on_pill(800.0, between));
        assert!(!on_pill(800.0, (5.0, 5.0)));
    }

    #[test]
    fn modes_go_round() {
        assert_eq!(step(Mode::Rectangle, false), Mode::Window);
        assert_eq!(step(Mode::FreeForm, false), Mode::Rectangle);
        assert_eq!(step(Mode::Rectangle, true), Mode::FreeForm);
        assert_eq!(Button::Close.name(), "Close the snipping tool");
        assert_eq!(Button::Mode(Mode::FullScreen).name(), "Full screen snip");
        let [hl, ht, hw, _] = hint(1000.0, 200.0);
        assert_eq!((hl, ht, hw), (386.0, TOP + 48.0 + HINT_GAP, 228.0));
    }
}
