//! The "now" pill: a quiet island just left of the clock that shows the one live thing worth a
//! glance (`pick`): an event about to start or under way ("Design review · in 12 min", its
//! calendar's colour), else what is playing ("Midnight City · M83" with a still equaliser mark).
//!
//! It lives in the top bar's own window, as a fourth island. Its glass changes size only when
//! the thing shown changes (it snaps to the new width; only the content cross-fades), never per
//! frame; at rest nothing animates and nothing ticks (the countdown moves with the clock's
//! minute repaint, and the track's progress is not shown here). Long titles are cut with an
//! ellipsis; the whole text is in the hover tip.
//!
//! It also shows work an app reports on its taskbar button ("Copying · 64%", a ring filling in
//! the accent; amber and a pause mark when paused, red and "!" when stopped) and an app asking
//! for attention (its name, an amber dot), as `pick` orders them. The percentage changes the
//! words only: the glass keeps the width of "100%".
//!
//! A click on an event opens the calendar on its day; on a track it plays or pauses; on progress
//! or a call for attention it brings that window (the copy dialog, the app) forward. The wheel
//! over a track goes to the next (down) or previous (up) one. Screen readers hear what shows and
//! what a click does (`Shown::spoken`).

pub mod feed;
pub mod pick;

use super::{highlight, layout};
use crate::geom::{pos2, vec2, Pos2, Rect};
use crate::ui::paint::{rgb, theme};
use crate::ui::{Align2, Font, Sense, Ui};
use pick::{Fade, Kind, Shown};
use shellman_core::system::media::Action;
use shellman_core::taskbar_list::Progress;
use shellman_gpui::access::{Item, Role};
use std::time::{Duration, Instant};

/// Inside the pill's ends, between the mark and the text, and the widest it gets.
const PAD: f32 = 16.0;
const MARK: f32 = 14.0;
const MARK_GAP: f32 = 9.0;
pub const MAX_W: f32 = 340.0;
/// Narrower than this and the pill is left out (a crowded bar).
const MIN_W: f32 = 120.0;
/// The least room the left island keeps for the app's name.
const LEFT_ROOM: f32 = 220.0;
const SEP: &str = "  ·  ";
const PAUSE: char = '\u{E769}';
/// Wheel steps closer than this make one skip.
const SKIP_GAP: Duration = Duration::from_millis(350);

/// What a click or the wheel on the pill asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Open the calendar on this day.
    Day(i64),
    Media(Action),
    /// Bring this window forward (progress, a call for attention).
    Window(isize),
}

#[derive(Default)]
pub struct Pill {
    pub fade: Fade,
    /// When the wheel last skipped a track.
    skipped: Option<Instant>,
}

fn title_font() -> Font {
    Font::semibold(13.5)
}

fn detail_font() -> Font {
    Font::new(13.5)
}

/// The title's and the detail's widths as drawn, cut so the pill stays within `max`. The detail
/// is measured at its widest (progress: "100%"), so the glass does not move as it counts.
fn widths(ui: &mut Ui, s: &Shown, max: f32) -> (f32, f32) {
    let title = ui.text_width(&s.title, title_font()).ceil();
    let widest = s.widest_detail();
    let detail = if widest.is_empty() { 0.0 } else { ui.text_width(&format!("{SEP}{widest}"), detail_font()).ceil() };
    let room = (max - 2.0 * PAD - MARK - MARK_GAP).max(0.0);
    // The title gives way first (down to a fair share), then the detail.
    let detail = detail.min((room - title.min(room * 0.5)).max(0.0));
    let title = title.min(room - detail);
    (title, detail)
}

fn content_width(ui: &mut Ui, s: &Shown, max: f32) -> f32 {
    let (t, d) = widths(ui, s, max);
    2.0 * PAD + MARK + MARK_GAP + t + d
}

/// The progress mark: a ring filling clockwise from the top. Indeterminate: a still quarter (at
/// rest nothing moves). Paused: amber with a pause mark; stopped: red with "!" (shapes as well as
/// colours, for high contrast, where the colours are Windows' own).
fn paint_ring(ui: &mut Ui, at: Pos2, s: &Shown) {
    let c = theme();
    let r = 6.0;
    let (color, glyph) = match s.progress {
        Progress::Paused => (c.warn, Some(PAUSE)),
        Progress::Error => (c.danger, Some('!')),
        _ => (c.accent, None),
    };
    let track = if c.high_contrast { c.muted } else { c.track };
    ui.circle_stroke(at, r, 2.0, track);
    let len = match s.progress {
        Progress::Indeterminate => 0.25,
        _ => s.done.clamp(0.0, 1.0),
    };
    if len > 0.0 {
        let steps = ((len * 32.0).ceil() as usize).max(2);
        let top = -std::f32::consts::FRAC_PI_2;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = top + std::f32::consts::TAU * len * i as f32 / steps as f32;
                at + vec2(a.cos(), a.sin()) * r
            })
            .collect();
        ui.line(pts, 2.0, color);
    }
    match glyph {
        Some('!') => {
            ui.text(at, Align2::CENTER_CENTER, "!", Font::semibold(10.0), color);
        }
        Some(g) => ui.glyph(at, g, 7.0, color),
        None => {}
    }
}

/// Paint one thing in `rect` at `alpha`.
fn paint(ui: &mut Ui, rect: Rect, s: &Shown, alpha: f32, hovered: bool) {
    if alpha <= 0.0 {
        return;
    }
    let c = theme();
    let (tw, dw) = widths(ui, s, rect.width());
    ui.with_clip(rect, |ui| {
        ui.with_opacity(alpha, |ui| {
            let mid = rect.center().y;
            let mark = pos2(rect.left() + PAD + MARK / 2.0, mid);
            match s.kind {
                Kind::Event => {
                    let color = s.color.map_or(c.accent, |[r, g, b]| rgb(r, g, b));
                    ui.circle(mark, 4.5, color);
                }
                Kind::Media if s.playing && !hovered => {
                    // A still equaliser: three bars of different heights, in the accent.
                    for (i, h) in [7.0, 12.0, 9.0].into_iter().enumerate() {
                        let x = mark.x - 4.5 + i as f32 * 4.5;
                        let r = Rect::from_center_size(pos2(x, mid + 6.0 - h / 2.0), vec2(2.6, h));
                        ui.fill(r, 1.0, c.accent_text);
                    }
                }
                Kind::Media => {
                    // Paused, or hovered while playing: what a click does.
                    let g = if s.playing { PAUSE } else { '\u{E768}' };
                    ui.glyph(mark, g, 12.0, c.text);
                }
                Kind::Progress => paint_ring(ui, mark, s),
                Kind::Attention => {
                    // Amber, as the dock's icon glows; in high contrast also a ring in the text
                    // colour, so it is a shape and not only a colour (the words say it too).
                    ui.circle(mark, 4.5, c.warn);
                    if c.high_contrast {
                        ui.circle_stroke(mark, 6.5, 1.0, c.text);
                    }
                }
            }
            let x = rect.left() + PAD + MARK + MARK_GAP;
            let line = |x0: f32, w: f32| Rect::from_min_max(pos2(x0, rect.top()), pos2(x0 + w + 1.0, rect.bottom()));
            ui.text_in(line(x, tw), &s.title, title_font(), c.text, false);
            if dw > 8.0 {
                ui.text_in(line(x + tw, dw), &format!("{SEP}{}", s.detail), detail_font(), c.muted, false);
            }
        });
    });
}

impl Pill {
    /// What should show now (from `pick`). True when the bars must repaint.
    pub fn update(&mut self, next: Option<Shown>, now: Instant) -> bool {
        self.fade.update(next, now)
    }

    /// Draw the pill in `row`, ending at `right`, never left of `limit` plus the left island's
    /// room. Returns its island and what it was asked, if anything.
    pub fn draw(&mut self, ui: &mut Ui, row: Rect, right: f32, limit: f32) -> (Option<Rect>, Option<Asked>) {
        let now = Instant::now();
        self.fade.settle(now);
        if !self.fade.visible() {
            return (None, None);
        }
        let room = (right - (limit + LEFT_ROOM)).min(MAX_W);
        if room < MIN_W {
            return (None, None);
        }
        let to_w = self.fade.to.clone().map(|s| content_width(ui, &s, room));
        let from_w = self.fade.from.clone().map(|s| content_width(ui, &s, room));
        let Some(w) = pick::island_width(from_w, to_w) else { return (None, None) };
        let w = w.clamp(MIN_W, room).round();
        let island = Rect::from_x_y_ranges(right - w..=right, row.y_range());

        let resp = ui.interact(island, "now pill", Sense::Click);
        let inset = 5.0;
        highlight(ui, island.shrink(inset), &resp, (layout::ISLAND_H - 2.0 * inset) / 2.0);
        let t = self.fade.progress(now);
        let ease = t * t * (3.0 - 2.0 * t);
        if let Some(s) = self.fade.from.clone() {
            paint(ui, island, &s, 1.0 - ease, false);
        }
        if let Some(s) = self.fade.to.clone() {
            paint(ui, island, &s, ease, resp.hovered());
        }
        if self.fade.moving(now) {
            ui.request_repaint();
        }

        let mut asked = None;
        if let Some(s) = self.fade.to.clone() {
            let tip = match s.kind {
                Kind::Event => format!("{}{SEP}{}\nClick to open the calendar", s.title, s.detail),
                Kind::Media => format!("{}{SEP}{}\nClick to play or pause · scroll for the next or previous track", s.title, s.detail),
                Kind::Progress => format!("{}{SEP}{}\nClick to show the progress", s.title, s.detail),
                Kind::Attention => format!("{}{SEP}{}\nClick to bring it forward", s.title, s.detail),
            };
            if ui.speaking() {
                ui.describe(Item::new(resp.id, island.ltwh(), Role::Button, s.spoken()));
            }
            ui.tooltip(&resp, tip);
            if resp.clicked() {
                asked = Some(match s.kind {
                    Kind::Event => Asked::Day(s.day),
                    Kind::Media => Asked::Media(Action::PlayPause),
                    Kind::Progress | Kind::Attention => Asked::Window(s.hwnd),
                });
            }
            if s.kind == Kind::Media && resp.hovered() {
                let scroll = ui.scroll_delta();
                let free = self.skipped.is_none_or(|at| now.saturating_duration_since(at) > SKIP_GAP);
                if scroll != 0.0 && free {
                    self.skipped = Some(now);
                    asked = Some(Asked::Media(if scroll < 0.0 { Action::Next } else { Action::Previous }));
                }
            }
        }
        (Some(island), asked)
    }
}
