//! What one shelf window shows this frame, worked out from the shelf's state: the shelf's layout,
//! each stack's cards, name and count, the open fan's pills, the glass islands under them and
//! what the drop target and the click-outside watch need. `views` turns it into elements; the
//! glass itself (blur, rim, shadow) is the window's (`GlassPanel`).

use crate::app::{Shelf, FAN_TIME};
use crate::arrange::{self, place as arrange_place, Item as Piece};
use crate::cards::{self, Card, Cards, Fill, Placed};
use crate::displays::Placement;
use crate::geom::{pos2, vec2, Rect};
use crate::geometry::{self, Layout};
use crate::stacks::{self, Item};
use crate::text;
use shellman_core::outside;
use shellman_core::settings::desktop::Stack;
use shellman_core::thumbs::{is_program, wants_thumb};
use shellman_ui::glass::Island;
use shellman_ui::theme::colors;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::time::Instant;
use windows::Win32::Foundation::RECT;

/// What the pointer (or the keyboard) asked for.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Toggle(Stack),
    Open(PathBuf),
    OpenFolder(Stack),
    DragOut(PathBuf),
}

/// A value easing between 0 and 1 over a time, as a fan opens and shuts.
#[derive(Default)]
pub struct Anim {
    value: f32,
    last: Option<Instant>,
}

impl Anim {
    /// Moves toward 1 (`on`) or 0 by the time since the last step; `time` seconds end to end.
    pub fn step(&mut self, on: bool, time: f32) -> f32 {
        let target = if on { 1.0 } else { 0.0 };
        let now = Instant::now();
        if self.value == target {
            self.last = None;
            return self.value;
        }
        let dt = self.last.map_or(0.0, |l| now.duration_since(l).as_secs_f32());
        self.last = Some(now);
        let step = dt / time.max(1e-3);
        self.value = if on { (self.value + step).min(1.0) } else { (self.value - step).max(0.0) };
        self.value
    }

    /// Still on its way.
    pub fn moving(&self) -> bool {
        self.last.is_some()
    }
}

/// One stack as drawn.
pub struct StackFrame {
    pub kind: Stack,
    pub rect: Rect,
    /// Its muted line: how many it holds, or when the newest came.
    pub line: String,
    pub cards: Vec<Placed>,
    pub empty: bool,
    /// Its fan is open.
    pub active: bool,
}

/// One item of an open fan.
pub struct FanItem {
    pub path: PathBuf,
    pub name: String,
    pub line: String,
    pub card: Option<Placed>,
}

/// An open (or opening, or closing) fan.
pub struct FanFrame {
    pub kind: Stack,
    /// The pills, items first and "Open in Files" last.
    pub pills: Vec<Rect>,
    pub items: Vec<FanItem>,
    /// The last pill's words.
    pub open_label: String,
    pub more: Option<String>,
    /// How far open, 0 to 1.
    pub t: f32,
}

impl FanFrame {
    /// Fully open: its pills take clicks and show hover.
    pub fn settled(&self) -> bool {
        self.t >= 1.0
    }
}

/// One shelf window's frame.
pub struct Frame {
    pub layout: Layout,
    pub stacks: Vec<StackFrame>,
    pub fan: Option<FanFrame>,
    /// A drag the shelf would take hovers over it.
    pub keep: bool,
    pub arranging: bool,
    /// While arranging: the shelf is the chosen piece.
    pub selected: bool,
}

/// What a window shows this time: its frame (None: no shelf), the glass islands, and while a
/// fan moves the part of the window it moves in (window pixels).
pub struct Out {
    pub frame: Option<Frame>,
    pub islands: Vec<Island>,
    pub moving: Option<RECT>,
}

/// Whether an item's picture is a photo-like preview (fills its card) rather than an icon (sits
/// on paper).
fn is_preview(item: &Item) -> bool {
    !item.is_dir() && wants_thumb(&item.name) && !is_program(&item.name)
}

/// The muted line under a stack's name: when the newest came (Recent) or how many it holds.
fn stack_line(kind: Stack, items: &[Item], now: i64, offset: i64) -> String {
    match kind {
        Stack::Recent => items.first().map_or_else(|| "Nothing yet".to_owned(), |i| text::day(i.time + offset, now)),
        _ => text::count(items.len()),
    }
}

/// What a screen reader reads for a stack.
pub fn stack_spoken(s: &StackFrame) -> String {
    text::spoken(&[s.kind.label(), &s.line])
}

impl Shelf {
    /// Window `hwnd`'s frame: place it, keep it at its level, close a fan that lost the focus,
    /// and work out what it shows. `cards` and `anim` are the window's own.
    pub fn frame(&mut self, hwnd: isize, focused: bool, scale: f32, size: (f32, f32), cards: &mut Cards, anim: &mut Anim) -> (Out, bool) {
        let none = Out { frame: None, islands: Vec::new(), moving: None };
        let Some(i) = self.index_of(hwnd) else { return (none, false) };
        let arranging = arrange::active();
        if arranging {
            self.follow_drag(i);
        }
        self.replace_if_moved(i);
        self.keep_level(hwnd);
        let shown = self.settings.shelf_shown() && (arranging || !crate::window::covered(hwnd)) && self.wins[i].monitor.is_some();
        self.check_fan(hwnd, focused, shown);
        // The window must sit at the scale of the monitor it was placed on before the shelf is
        // laid out in its points; a frame at the old scale draws nothing.
        let placed = self.wins[i].placed.filter(|p| (p.scale - scale).abs() < 0.01);
        let again = self.wins[i].placed.is_some() && placed.is_none();
        match (shown, placed) {
            (true, Some(p)) => {
                let (out, more) = self.shelf_frame(i, p, scale, size, cards, anim);
                (out, more || again)
            }
            _ => {
                if let Ok(mut d) = self.wins[i].drop.lock() {
                    d.zone = None;
                }
                self.fan_closed(hwnd);
                (none, again)
            }
        }
    }

    /// The shelf's frame in window `i`; true while it needs another frame soon (a fan moving).
    fn shelf_frame(&mut self, i: usize, placed: Placement, scale: f32, size: (f32, f32), cards: &mut Cards, anim: &mut Anim) -> (Out, bool) {
        let hwnd = self.wins[i].hwnd;
        let stacks = self.settings.stacks();
        let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(size.0, size.1));
        let edge = self.edge();
        let layout = geometry::layout_at(window, placed.shelf_top, edge, stacks.len());
        let arranging = arrange::active();
        let high_contrast = colors().high_contrast;
        // The fan eases open and shut, on the shelf it was opened from.
        let mine = self.fan_on == Some(hwnd);
        let t = anim.step(mine && self.open.is_some(), FAN_TIME);
        let mut more = anim.moving();
        if t <= 0.0 && !more {
            self.fan_closed(hwnd);
        }
        let mine = self.fan_on == Some(hwnd);
        let eased = 1.0 - (1.0 - t).powi(3);
        let fan_kind = if mine { self.drawn.filter(|k| stacks.contains(k)) } else { None };
        let mut moving = None;
        let pills = match fan_kind {
            Some(k) => {
                let n = stacks::fan(self.stacks.items(k), geometry::FAN_ITEMS).0.len();
                let at_stack = stacks.iter().position(|s| *s == k).unwrap_or(0);
                let anchor = layout.stacks[at_stack].center().y;
                let at = |t: f32| geometry::fan_at(layout.shelf, anchor, n, edge, placed.area, t);
                if t < 1.0 {
                    moving = geometry::swept(&at(0.0), &at(1.0), scale);
                }
                at(eased)
            }
            None => Vec::new(),
        };
        let opacity = eased.clamp(0.0, 1.0);
        let now_utc = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let offset = Shelf::offset();
        let now = now_utc + offset;
        let mut islands = vec![Island::at(layout.shelf.ltwh(), geometry::RADIUS)];
        islands.extend(pills.iter().map(|r| {
            let mut island = Island::pill_at(r.ltwh());
            island.opacity = opacity;
            island
        }));
        let c = colors();
        let (paper, rim) = (c.popup, c.hairline);
        // Each stack: three overlapped cards of its newest items, back to front: the third
        // newest tilted left, the second tilted right, the newest upright.
        let places = [(2, vec2(-9.0, -4.0), -13.0_f32, 42.0, 11.0, 0.8), (1, vec2(9.0, -5.0), 11.0, 42.0, 11.0, 0.92), (0, vec2(0.0, 0.0), 0.0, 48.0, 12.0, 1.0)];
        let mut stack_frames = Vec::new();
        for (kind, rect) in stacks.iter().zip(&layout.stacks) {
            let items = self.stacks.items(*kind).to_vec();
            let box_center = pos2(rect.center().x, rect.top() + 12.0 + geometry::CARDS / 2.0);
            let mut placed_cards = Vec::new();
            for (n, off, degrees, side, radius, alpha) in places {
                let Some(item) = items.get(n) else { continue };
                let pic = self.thumbs.get(&item.path);
                let card = match &pic {
                    Some(p) if is_preview(item) => Card { size: side, radius, angle: degrees.to_radians(), fill: Fill::Picture(p.clone(), cards::cover(p)), rim: Some(rim), shadow: true, icon: None, opacity: alpha },
                    _ => Card { size: side, radius, angle: degrees.to_radians(), fill: Fill::Color(paper), rim: Some(rim), shadow: true, icon: pic.map(|p| (p, side * 0.62)), opacity: alpha },
                };
                placed_cards.extend(cards.get(&card, box_center + off, scale, high_contrast));
            }
            let active = fan_kind == Some(*kind) && t > 0.5;
            stack_frames.push(StackFrame { kind: *kind, rect: *rect, line: stack_line(*kind, &items, now, offset), cards: placed_cards, empty: items.is_empty(), active });
        }
        let fan = match fan_kind {
            Some(kind) => {
                let all = self.stacks.items(kind).to_vec();
                let (shown, left_out) = stacks::fan(&all, geometry::FAN_ITEMS);
                let mut items = Vec::new();
                for (item, rect) in shown.iter().zip(&pills) {
                    let d = 44.0;
                    let center = pos2(rect.left() + 9.0 + d / 2.0, rect.center().y);
                    let pic = self.thumbs.get(&item.path);
                    let card = match &pic {
                        Some(p) if is_preview(item) => Card { size: d, radius: d / 2.0, angle: 0.0, fill: Fill::Picture(p.clone(), cards::cover(p)), rim: Some(rim), shadow: true, icon: None, opacity: 1.0 },
                        _ => Card { size: d, radius: d / 2.0, angle: 0.0, fill: Fill::Color(crate::ui::wash(c.field)), rim: None, shadow: false, icon: pic.map(|p| (p, 26.0)), opacity: 1.0 },
                    };
                    items.push(FanItem {
                        path: item.path.clone(),
                        name: item.name.clone(),
                        line: text::item_line(item.size, item.time + offset, now),
                        card: cards.get(&card, center, scale, high_contrast),
                    });
                }
                let (open_label, more) = text::open_in_files(kind.label(), left_out);
                Some(FanFrame { kind, pills: pills.clone(), items, open_label, more, t: opacity })
            }
            None => None,
        };
        let mut selected = false;
        if arranging {
            // A piece to drag, not to use: the stacks do nothing now.
            if let Some(m) = self.wins[i].monitor.clone() {
                self.report_shelf(i);
                selected = arrange::is_selected(&arrange_place::key(&m), Piece::Shelf);
            }
            if arrange::dragging() {
                more = true;
            }
        }
        // What counts as the shelf for drops and for clicks outside an open fan.
        let origin = (placed.rect.left, placed.rect.top);
        let shelf_px = geometry::rect_to_screen(layout.shelf, origin, scale);
        if mine && !self.preview {
            let mut inside = vec![shelf_px];
            inside.extend(pills.iter().map(|r| geometry::rect_to_screen(*r, origin, scale)));
            outside::set_rects(&inside);
        }
        let dest = self.folders.drop_target(&self.settings.shelf.drop_to).map(|p| (p, self.settings.shelf.drop_to.label()));
        let keep = match self.wins[i].drop.lock() {
            Ok(mut d) => {
                // Nothing is dropped on a shelf being arranged.
                d.zone = (!arranging).then_some(shelf_px);
                d.dest = dest;
                d.hovering
            }
            Err(_) => false,
        };
        let _ = self.dragging.load(Ordering::Relaxed);
        let frame = Frame { layout, stacks: stack_frames, fan, keep, arranging, selected };
        let moving = moving.map(|(left, top, right, bottom)| RECT { left, top, right, bottom });
        (Out { frame: Some(frame), islands, moving }, more)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_animation_eases_to_its_end_and_stops() {
        let mut a = Anim::default();
        assert_eq!(a.step(false, 0.16), 0.0);
        assert!(!a.moving());
        assert_eq!(a.step(true, 0.16), 0.0);
        assert!(a.moving());
        std::thread::sleep(std::time::Duration::from_millis(60));
        let mid = a.step(true, 0.16);
        assert!(mid > 0.0 && mid < 1.0, "{mid}");
        std::thread::sleep(std::time::Duration::from_millis(150));
        assert_eq!(a.step(true, 0.16), 1.0);
        assert_eq!(a.step(true, 0.16), 1.0);
        assert!(!a.moving());
    }

    #[test]
    fn stacks_say_how_many_or_when() {
        let item = |t: i64| Item { path: PathBuf::from("C:\\x"), name: "x".into(), size: Some(1), time: t };
        assert_eq!(stack_line(Stack::Desktop, &[item(0), item(0)], 0, 0), "2 items");
        assert_eq!(stack_line(Stack::Recent, &[], 0, 0), "Nothing yet");
        assert_eq!(stack_line(Stack::Recent, &[item(1_000_000)], 1_000_100, 0), "today");
    }
}
