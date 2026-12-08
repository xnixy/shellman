//! Drawing a bar window, frame by frame, on GPUI.
//!
//! The bars lay everything out themselves, in points of the window (`geom`), and decide what a
//! click means while they draw: the dock's icons slide, the top bar's islands grow and shrink with
//! what they show, and what was hovered last frame decides the preview panel. So each window's
//! view keeps the pointer's state (`Input`, fed by GPUI's mouse events) and its own memory
//! (animations, small values kept between frames), and each frame runs the bar's code with a
//! [`Ui`]: it asks what the pointer does over a rectangle ([`Ui::interact`]), paints shapes, text
//! and pictures, and describes what it drew to screen readers. The shapes become absolutely
//! placed GPUI elements, so text is GPUI's and images load through its asset cache.
//!
//! A window repaints when its input changes, when the shell wakes it (`wake`), while something
//! animates ([`Ui::request_repaint`]), and when a timer it asked for runs out
//! ([`Ui::repaint_after`]). An idle bar draws nothing.

pub mod islands;
pub mod paint;
pub mod widgets;

use crate::geom::{pos2, vec2, Pos2, Rect, Vec2};
use gpui::{Image, Rgba, Window};
use shellman_gpui::access::{self, Access, Item, Role};
use std::any::Any;
use std::collections::HashMap;
use std::hash::Hash;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub use islands::Isle;
pub use paint::{Align2, Font, Galley, Op};

/// How far, in points, the pointer may move between press and release for it to count as a
/// click (and the dock's drag threshold).
pub const CLICK_SLOP: f32 = 6.0;
/// How long the pointer rests on something before its tip shows.
const TIP_DELAY: Duration = Duration::from_millis(500);

/// `r` as GPUI bounds (to anchor a menu to it).
pub fn bounds(r: Rect) -> gpui::Bounds<gpui::Pixels> {
    gpui::Bounds::new(gpui::point(gpui::px(r.left()), gpui::px(r.top())), gpui::size(gpui::px(r.width()), gpui::px(r.height())))
}

/// A stable id from any hashable key.
pub fn id(key: impl Hash) -> u64 {
    access::id_of(key)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Primary,
    Secondary,
    Middle,
}

impl Button {
    fn index(self) -> usize {
        match self {
            Button::Primary => 0,
            Button::Secondary => 1,
            Button::Middle => 2,
        }
    }

    pub fn of(b: gpui::MouseButton) -> Option<Self> {
        match b {
            gpui::MouseButton::Left => Some(Button::Primary),
            gpui::MouseButton::Right => Some(Button::Secondary),
            gpui::MouseButton::Middle => Some(Button::Middle),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Click {
    button: Button,
    from: Pos2,
    to: Pos2,
    count: usize,
}

/// The pointer over one window, as GPUI reported it since the last frame.
#[derive(Default)]
pub struct Input {
    /// Where it is, `None` while it is out of the window (and no button holds it).
    pub pos: Option<Pos2>,
    down: [bool; 3],
    /// Where each button that is down went down.
    origin: [Option<Pos2>; 3],
    /// Presses and clicks since the last frame.
    presses: Vec<(Button, Pos2)>,
    clicks: Vec<Click>,
    /// The wheel since the last frame, in points (up is positive).
    scroll: f32,
}

impl Input {
    pub fn moved(&mut self, p: Pos2) {
        self.pos = Some(p);
    }

    /// The pointer left the window. A button held down keeps it (GPUI captures the mouse).
    pub fn left(&mut self) {
        if !self.down.iter().any(|d| *d) {
            self.pos = None;
        }
    }

    pub fn press(&mut self, b: Button, p: Pos2, count: usize) {
        let i = b.index();
        self.pos = Some(p);
        self.down[i] = true;
        self.origin[i] = Some(p);
        self.presses.push((b, p));
        let _ = count;
    }

    pub fn release(&mut self, b: Button, p: Pos2, count: usize) {
        let i = b.index();
        self.pos = Some(p);
        self.down[i] = false;
        if let Some(from) = self.origin[i].take() {
            if from.distance(p) <= CLICK_SLOP {
                self.clicks.push(Click { button: b, from, to: p, count });
            }
        }
    }

    pub fn scroll(&mut self, dy: f32) {
        self.scroll += dy;
    }

    fn end_frame(&mut self) {
        self.presses.clear();
        self.clicks.clear();
        self.scroll = 0.0;
    }
}

/// An animated value.
struct Anim {
    from: f32,
    to: f32,
    start: Instant,
    secs: f32,
}

impl Anim {
    fn value(&self, now: Instant) -> f32 {
        if self.secs <= 0.0 {
            return self.to;
        }
        let t = (now.saturating_duration_since(self.start).as_secs_f32() / self.secs).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * t
    }

    fn done(&self, now: Instant) -> bool {
        self.secs <= 0.0 || now.saturating_duration_since(self.start).as_secs_f32() >= self.secs
    }
}

/// What a window keeps between frames.
#[derive(Default)]
pub struct Memory {
    pub input: Input,
    anims: HashMap<u64, Anim>,
    temp: HashMap<u64, Box<dyn Any>>,
    /// The widgets of the last frame, in the order drawn: a later one wins the pointer.
    hits: Vec<(u64, Rect)>,
    /// What the pointer has rested on, and since when (for its tip).
    resting: Option<(u64, Instant)>,
    /// The screen reader's view of this window, once it has a handle.
    pub access: Option<Access>,
}

/// What a frame asked of the window besides its content.
pub struct Finished {
    pub ops: Vec<Op>,
    /// Draw again on the next frame (something moves).
    pub animate: bool,
    /// Draw again after this long.
    pub after: Option<Duration>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sense {
    Hover,
    Click,
}

/// What the pointer did over one rectangle this frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct Resp {
    pub id: u64,
    pub rect: Rect,
    hovered: bool,
    down_on: bool,
    clicked: [bool; 3],
    double: bool,
    pressed: bool,
}

impl Resp {
    pub fn hovered(&self) -> bool {
        self.hovered
    }

    pub fn clicked(&self) -> bool {
        self.clicked[0]
    }

    pub fn secondary_clicked(&self) -> bool {
        self.clicked[1]
    }

    pub fn middle_clicked(&self) -> bool {
        self.clicked[2]
    }

    pub fn double_clicked(&self) -> bool {
        self.double
    }

    /// The primary button went down on it and is still down.
    pub fn is_pointer_button_down_on(&self) -> bool {
        self.down_on
    }

    /// The primary button went down on it this frame.
    pub fn pressed(&self) -> bool {
        self.pressed
    }

    /// An id derived from this one, for its animations.
    pub fn with(&self, key: impl Hash) -> u64 {
        id((self.id, key))
    }
}

/// One frame of one window.
pub struct Ui<'a> {
    window: &'a mut Window,
    mem: &'a mut Memory,
    rect: Rect,
    scale: f32,
    now: Instant,
    ops: Vec<Op>,
    foreground: Vec<Op>,
    on_top: bool,
    opacity: f32,
    clip: Option<Rect>,
    hits: Vec<(u64, Rect)>,
    animate: bool,
    after: Option<Duration>,
    rested: bool,
    tip: Option<(Rect, String)>,
}

impl<'a> Ui<'a> {
    pub fn begin(window: &'a mut Window, mem: &'a mut Memory) -> Self {
        let size = window.viewport_size();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(f32::from(size.width), f32::from(size.height)));
        let scale = window.scale_factor();
        Self {
            window,
            mem,
            rect,
            scale,
            now: Instant::now(),
            ops: Vec::new(),
            foreground: Vec::new(),
            on_top: false,
            opacity: 1.0,
            clip: None,
            hits: Vec::new(),
            animate: false,
            after: None,
            rested: false,
            tip: None,
        }
    }

    /// Ends the frame: the tip (if one is due) goes on top, the screen reader hears what was
    /// drawn, and the pointer's events are used up.
    pub fn finish(mut self) -> Finished {
        if let Some((anchor, text)) = self.tip.take() {
            widgets::tooltip(&mut self, anchor, &text);
        }
        if !self.rested {
            self.mem.resting = None;
        }
        self.mem.hits = std::mem::take(&mut self.hits);
        self.mem.input.end_frame();
        let size = (self.rect.width(), self.rect.height());
        if let Some(a) = &mut self.mem.access {
            a.publish(size, self.scale);
        }
        let mut ops = self.ops;
        ops.extend(self.foreground);
        Finished { ops, animate: self.animate, after: self.after }
    }

    pub fn window(&mut self) -> &mut Window {
        self.window
    }

    /// The whole window, in points.
    pub fn max_rect(&self) -> Rect {
        self.rect
    }

    /// Pixels per point.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn now(&self) -> Instant {
        self.now
    }

    // The pointer.

    /// Where the pointer is, while it is over the window.
    pub fn pointer(&self) -> Option<Pos2> {
        self.mem.input.pos.filter(|p| self.rect.contains(*p))
    }

    pub fn primary_down(&self) -> bool {
        self.mem.input.down[0]
    }

    /// The wheel this frame, in points; up is positive.
    pub fn scroll_delta(&self) -> f32 {
        self.mem.input.scroll
    }

    /// The topmost widget of the last frame at `p`.
    fn top_at(&self, p: Pos2) -> Option<u64> {
        self.mem.hits.iter().rev().find(|(_, r)| r.contains(p)).map(|(i, _)| *i)
    }

    fn ours(&self, id: u64, rect: Rect, p: Pos2) -> bool {
        let clipped = self.clip.is_none_or(|c| c.contains(p));
        clipped && rect.contains(p) && self.top_at(p).is_none_or(|t| t == id)
    }

    /// What the pointer does over `rect`. Where widgets overlap, the one drawn last wins.
    pub fn interact(&mut self, rect: Rect, key: impl Hash, sense: Sense) -> Resp {
        let id = id(key);
        self.hits.push((id, rect));
        let input = &self.mem.input;
        let any_down = input.down.iter().any(|d| *d);
        let pos = input.pos;
        let origin = input.origin[0];
        let mut r = Resp { id, rect, ..Default::default() };
        r.hovered = pos.is_some_and(|p| self.ours(id, rect, p))
            && (!any_down || origin.is_some_and(|o| self.ours(id, rect, o)));
        if sense == Sense::Hover {
            return r;
        }
        r.down_on = input.down[0] && origin.is_some_and(|o| self.ours(id, rect, o));
        for c in &input.clicks {
            if self.ours(id, rect, c.from) && rect.contains(c.to) {
                r.clicked[c.button.index()] = true;
                if c.button == Button::Primary && c.count >= 2 {
                    r.double = true;
                }
            }
        }
        r.pressed = input.presses.iter().any(|(b, p)| *b == Button::Primary && self.ours(id, rect, *p));
        r
    }

    // Repainting.

    /// Draw again on the next frame.
    pub fn request_repaint(&mut self) {
        self.animate = true;
    }

    /// Draw again after `d`.
    pub fn repaint_after(&mut self, d: Duration) {
        self.after = Some(self.after.map_or(d, |a| a.min(d)));
    }

    // Memory.

    /// `target`, reached linearly over `secs` from wherever the value was. Asks for frames
    /// until it is there.
    pub fn animate_value(&mut self, key: u64, target: f32, secs: f32) -> f32 {
        let now = self.now;
        let a = self.mem.anims.entry(key).or_insert(Anim { from: target, to: target, start: now, secs });
        if a.to != target {
            *a = Anim { from: a.value(now), to: target, start: now, secs };
        }
        let v = a.value(now);
        if !a.done(now) {
            self.animate = true;
        }
        v
    }

    /// 0 when off, 1 when on, easing between over `secs`.
    pub fn animate_bool(&mut self, key: u64, on: bool, secs: f32) -> f32 {
        self.animate_value(key, if on { 1.0 } else { 0.0 }, secs)
    }

    pub fn temp<T: Clone + 'static>(&self, key: u64) -> Option<T> {
        self.mem.temp.get(&key)?.downcast_ref::<T>().cloned()
    }

    pub fn set_temp<T: 'static>(&mut self, key: u64, value: T) {
        self.mem.temp.insert(key, Box::new(value));
    }

    // Screen readers.

    /// Whether a screen reader listens: describe items only then.
    pub fn speaking(&self) -> bool {
        self.mem.access.as_ref().is_some_and(Access::listening)
    }

    pub fn describe(&mut self, item: Item) {
        if let Some(a) = &mut self.mem.access {
            a.item(item);
        }
    }

    /// Describe a widget as `role` named `name` (built only while a reader listens).
    pub fn speak(&mut self, resp: &Resp, role: Role, name: impl FnOnce() -> String) {
        if self.speaking() {
            self.describe(Item::new(resp.id, resp.rect.ltwh(), role, name()));
        }
    }

    /// [`Ui::speak`] with a selected state (a toggle that shows its panel open).
    pub fn speak_selected(&mut self, resp: &Resp, role: Role, selected: bool, name: impl FnOnce() -> String) {
        if self.speaking() {
            self.describe(Item::new(resp.id, resp.rect.ltwh(), role, name()).selected(selected));
        }
    }

    /// The tip shown after the pointer rests on `resp` a moment.
    pub fn tooltip(&mut self, resp: &Resp, text: impl Into<String>) {
        if !resp.hovered() || self.mem.input.down.iter().any(|d| *d) {
            return;
        }
        self.rested = true;
        let since = match self.mem.resting {
            Some((id, since)) if id == resp.id => since,
            _ => {
                self.mem.resting = Some((resp.id, self.now));
                self.now
            }
        };
        let rested = self.now.saturating_duration_since(since);
        if rested >= TIP_DELAY {
            self.tip = Some((resp.rect, text.into()));
        } else {
            self.repaint_after(TIP_DELAY - rested);
        }
    }

    // Painting.

    fn push(&mut self, op: Op) {
        let op = match self.clip {
            Some(clip) => Op::Clip { rect: clip, ops: vec![op] },
            None => op,
        };
        if self.on_top {
            self.foreground.push(op);
        } else {
            self.ops.push(op);
        }
    }

    fn fade(&self, c: Rgba) -> Rgba {
        Rgba { a: c.a * self.opacity, ..c }
    }

    /// A place in the paint order, to fill later with [`Ui::paint_at`]: for what goes under
    /// content that has to be laid out first.
    pub fn placeholder(&mut self) -> usize {
        self.ops.push(Op::Many(Vec::new()));
        self.ops.len() - 1
    }

    /// Paint what `f` paints at `place` (from [`Ui::placeholder`]).
    pub fn paint_at<R>(&mut self, place: usize, f: impl FnOnce(&mut Self) -> R) -> R {
        let rest = std::mem::take(&mut self.ops);
        let r = f(self);
        let made = std::mem::replace(&mut self.ops, rest);
        if let Some(Op::Many(slot)) = self.ops.get_mut(place) {
            *slot = made;
        }
        r
    }

    /// Paint what `f` paints at `k` of its opacity.
    pub fn with_opacity<R>(&mut self, k: f32, f: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.opacity;
        self.opacity *= k.clamp(0.0, 1.0);
        let r = f(self);
        self.opacity = before;
        r
    }

    /// Paint what `f` paints only inside `clip`.
    pub fn with_clip<R>(&mut self, clip: Rect, f: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.clip;
        self.clip = Some(before.map_or(clip, |b| b.intersect(clip)));
        let r = f(self);
        self.clip = before;
        r
    }

    /// Paint what `f` paints above everything else of the frame.
    pub fn on_top<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.on_top;
        self.on_top = true;
        let r = f(self);
        self.on_top = before;
        r
    }

    pub fn fill(&mut self, rect: Rect, radius: f32, color: Rgba) {
        if color.a > 0.0 {
            let fill = self.fade(color);
            self.push(Op::Rect { rect, radius, fill, line: None });
        }
    }

    /// A line just inside `rect`'s edge.
    pub fn stroke(&mut self, rect: Rect, radius: f32, width: f32, color: Rgba) {
        if color.a > 0.0 {
            let line = Some((width, self.fade(color)));
            self.push(Op::Rect { rect, radius, fill: Rgba::default(), line });
        }
    }

    pub fn fill_stroke(&mut self, rect: Rect, radius: f32, fill: Rgba, width: f32, color: Rgba) {
        let fill = self.fade(fill);
        let line = (color.a > 0.0 && width > 0.0).then(|| (width, self.fade(color)));
        self.push(Op::Rect { rect, radius, fill, line });
    }

    pub fn circle(&mut self, center: Pos2, r: f32, color: Rgba) {
        self.fill(Rect::from_center_size(center, Vec2::splat(2.0 * r)), r, color);
    }

    pub fn circle_stroke(&mut self, center: Pos2, r: f32, width: f32, color: Rgba) {
        // Centred on the radius, as a stroked circle is.
        let outer = Rect::from_center_size(center, Vec2::splat(2.0 * r + width));
        self.stroke(outer, r + width / 2.0, width, color);
    }

    /// A line through `points`.
    pub fn line(&mut self, points: Vec<Pos2>, width: f32, color: Rgba) {
        if points.len() >= 2 && color.a > 0.0 {
            let color = self.fade(color);
            self.push(Op::Path { points, width, color });
        }
    }

    pub fn segment(&mut self, a: Pos2, b: Pos2, width: f32, color: Rgba) {
        // Straight lines along an axis are thin rectangles: crisper than a path.
        if a.x == b.x {
            let r = Rect::from_min_max(pos2(a.x - width / 2.0, a.y.min(b.y)), pos2(a.x + width / 2.0, a.y.max(b.y)));
            self.fill(r, 0.0, color);
        } else if a.y == b.y {
            let r = Rect::from_min_max(pos2(a.x.min(b.x), a.y - width / 2.0), pos2(a.x.max(b.x), a.y + width / 2.0));
            self.fill(r, 0.0, color);
        } else {
            self.line(vec![a, b], width, color);
        }
    }

    /// A soft shadow under `rect`.
    pub fn shadow(&mut self, rect: Rect, radius: f32, offset_y: f32, blur: f32, color: Rgba) {
        if color.a > 0.0 {
            let color = self.fade(color);
            self.push(Op::Shadow { rect, radius, offset_y, blur, color });
        }
    }

    pub fn image(&mut self, rect: Rect, image: Arc<Image>, radius: f32) {
        let opacity = self.opacity;
        self.image_faded(rect, image, radius, opacity);
    }

    pub fn image_faded(&mut self, rect: Rect, image: Arc<Image>, radius: f32, opacity: f32) {
        if opacity > 0.0 {
            let opacity = opacity * self.opacity;
            self.push(Op::Image { rect, image, radius, opacity });
        }
    }

    /// Any GPUI element, placed at `rect`.
    pub fn element(&mut self, rect: Rect, element: gpui::AnyElement) {
        self.push(Op::Element { rect, element });
    }

    /// One line of text measured, to place it.
    pub fn layout(&mut self, text: impl Into<String>, font: Font) -> Galley {
        paint::layout(self.window, text.into(), font)
    }

    /// The width of one line of text.
    pub fn text_width(&mut self, text: &str, font: Font) -> f32 {
        self.layout(text, font).size.x
    }

    /// The height of `text` wrapped at `width`.
    pub fn wrapped_height(&mut self, text: &str, font: Font, width: f32) -> f32 {
        paint::wrapped_height(self.window, text, font, width)
    }

    pub fn galley(&mut self, at: Pos2, galley: &Galley, color: Rgba) {
        let color = self.fade(color);
        self.push(Op::Text { at, galley: galley.clone(), color, width: None, rows: None });
    }

    /// Text placed by `align` against `at`. Returns where it went.
    pub fn text(&mut self, at: Pos2, align: Align2, text: impl Into<String>, font: Font, color: Rgba) -> Rect {
        let g = self.layout(text, font);
        let min = pos2(at.x - g.size.x * align.x, at.y - g.size.y * align.y);
        self.galley(min, &g, color);
        Rect::from_min_size(min, g.size)
    }

    /// A glyph of the icon font centred on `at`.
    pub fn glyph(&mut self, at: Pos2, glyph: char, size: f32, color: Rgba) {
        self.text(at, Align2::CENTER_CENTER, glyph.to_string(), Font::icons(size), color);
    }

    /// One line of text in `rect`, cut with an ellipsis when it does not fit; against its right
    /// edge with `right`.
    pub fn text_in(&mut self, rect: Rect, text: &str, font: Font, color: Rgba, right: bool) {
        if rect.width() <= 4.0 || text.is_empty() {
            return;
        }
        let g = self.layout(text, font);
        let w = g.size.x.min(rect.width());
        let x = if right { rect.right() - w } else { rect.left() };
        let at = pos2(x, rect.center().y - g.size.y / 2.0);
        let color = self.fade(color);
        let width = (g.size.x > rect.width()).then_some(rect.width());
        self.push(Op::Text { at, galley: g, color, width, rows: None });
    }

    /// Text wrapped in `rect`'s width, at most `rows` lines, the last cut with an ellipsis.
    pub fn wrapped(&mut self, rect: Rect, text: &str, font: Font, color: Rgba, rows: usize) {
        let g = Galley { text: text.to_owned().into(), font, size: rect.size() };
        let color = self.fade(color);
        self.push(Op::Text { at: rect.min, galley: g, color, width: Some(rect.width()), rows: Some(rows) });
    }
}
