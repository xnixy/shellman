//! The menu window: one GPUI surface per process, made by the first menu and kept (hidden)
//! after. It keeps the open menu's rows (values replaced by indices), the navigation, the scroll
//! of each level and where everything is; it reads the pointer and the keys, draws the levels on
//! their glass islands, and names its rows to screen readers.
//!
//! What it does to the window itself (placing, showing, hiding, the focus) runs in a task of its
//! own, never inside an update of the app: see `win`.

use super::layout::{self, Laid, Level, PAD};
use super::model::{Row, RowKind};
use super::nav::{self, Key, Nav, Outcome};
use super::place::Px;
use super::{win, Anchor, Caller, OPEN_TOKEN};
use crate::access::{self, Access, Role};
use crate::motion;
use crate::surface::{self, Backdrop, GlassPanel, Layer, SurfaceOptions};
use crate::theme::Palette;
use crate::wake::{self, Waker};
use gpui::prelude::*;
use gpui::{
    div, img, px, AnyElement, AnyWindowHandle, App, Context, Div, FocusHandle, FontId, FontWeight, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Rgba, ScrollEvent, Subscription,
    Task, TextSystem, Window, WindowHandle,
};
use shellman_core::outside;
use shellman_ui::glass::{self, Island};
use shellman_ui::theme::glyph;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

/// The window's title: not shown, but Task Manager, screen readers and `FindWindow` see it.
const TITLE: &str = "shellman menu";
/// Frames drawn behind the cloak before the menu is let out: the first complete, the next at the
/// monitor's scale. Capped, in case the scale never settles.
const WARM_FRAMES: u8 = 2;
const WARM_CAP: u8 = 20;
const TEXT_FONT: &str = "Segoe UI";
const ICON_FONT: &str = "Segoe Fluent Icons";

thread_local! {
    /// The menu window's glass, made once with the window. Outside the view, so the tasks that
    /// move the window can lay the glass out without touching the app.
    static PANEL: RefCell<Option<GlassPanel>> = const { RefCell::new(None) };
    /// How the open menu leaves: back towards where it came from.
    static LEAVE: Cell<motion::Motion> = const { Cell::new(motion::MENU) };
}

/// Opens the menu window, hidden and cloaked, with its glass; `then` gets it once GPUI has made it.
pub(super) fn create(cx: &mut App, then: impl FnOnce(gpui::Result<WindowHandle<MenuView>>, &mut App) + 'static) {
    let opts = SurfaceOptions {
        title: TITLE,
        // A real size from the start, far away: it is only shown once placed and sized.
        rect: [-32000, -32000, 240, 200],
        layer: Layer::Top,
        no_activate: false,
        show: false,
        // Always transparent: the islands are the menu, the window between them is not.
        backdrop: Backdrop::Transparent,
    };
    surface::open_surface(cx, opts, MenuView::new, then);
}

/// Drops the glass before its window goes.
pub(super) fn drop_glass() {
    PANEL.with(|p| p.borrow_mut().take());
}

/// The open menu.
struct Open {
    token: u64,
    rows: Vec<Row>,
    caller: Rc<dyn Caller>,
    anchor: Anchor,
    work: Px,
    /// The monitor's physical px per logical px.
    scale: f32,
    nav: Nav,
    /// Each open level as measured.
    levels: Vec<Level>,
    /// Each open level's scroll, in logical px, and the submenus they were for.
    scroll: Vec<f32>,
    scroll_chain: Vec<usize>,
    /// The window in front before the menu, to give the focus back to.
    before: isize,
    had_focus: bool,
    /// A button went down inside the menu (so its release may pick).
    pressed_inside: bool,
    last_pointer: Option<(f32, f32)>,
    laid: Laid,
    /// Frames drawn behind the cloak; None once let out.
    warm: Option<u8>,
}

/// Text widths, glyph by glyph, cached.
#[derive(Default)]
struct Measure {
    font: Option<FontId>,
    widths: HashMap<(char, u32), f32>,
}

impl Measure {
    fn width(&mut self, ts: &TextSystem, text: &str, size: f32) -> f32 {
        let font = *self.font.get_or_insert_with(|| ts.resolve_font(&gpui::font(TEXT_FONT)));
        text.chars()
            .map(|c| {
                *self.widths.entry((c, size.to_bits())).or_insert_with(|| {
                    ts.advance(font, px(size), c).map(|s| f32::from(s.width)).unwrap_or(size * 0.55)
                })
            })
            .sum()
    }
}

pub(super) struct MenuView {
    hwnd: isize,
    handle: AnyWindowHandle,
    focus: FocusHandle,
    access: Access,
    waker: Waker,
    open: Option<Open>,
    /// The menu just closed, still drawn while it fades away.
    leaving: Option<Open>,
    measure: Measure,
    epoch: Instant,
    /// The wait for a resting pointer to open or close a submenu.
    dwell: Option<Task<()>>,
    _activation: Subscription,
}

/// What the window is asked to do, in a task of its own.
enum Op {
    /// Place, size and show it with the focus, for the menu `token`.
    Present { token: u64, laid: Laid, scale: f32 },
    /// Place and size it again (a submenu opened or closed), if `token` is still open.
    Move { token: u64, laid: Laid, scale: f32 },
    /// Let it out from behind the cloak, if `token` is still open, coming `from` its anchor's side.
    Uncloak { token: u64, from: motion::From },
    /// Out of sight, unless another menu is open by now; the focus back to `give_back`.
    Away { give_back: isize },
}

fn open_token() -> u64 {
    OPEN_TOKEN.load(Ordering::Acquire)
}

/// Do `op` to the window `hwnd`. Returns whether the window was shown.
fn apply(hwnd: isize, op: Op) -> bool {
    match op {
        Op::Present { token, laid, scale } => {
            if open_token() != token {
                return false;
            }
            glass::cloak(hwnd, true);
            // Its real size first, while hidden; only then shown.
            win::put(hwnd, laid.window);
            set_glass(&laid, scale);
            win::show_focused(hwnd);
            win::glass_under(hwnd);
            true
        }
        Op::Move { token, laid, scale } => {
            if open_token() == token {
                win::put(hwnd, laid.window);
                set_glass(&laid, scale);
                win::glass_under(hwnd);
            }
            false
        }
        Op::Uncloak { token, from } => {
            if open_token() == token {
                let m = motion::MENU.from(from);
                LEAVE.with(|l| l.set(m));
                motion::reveal(hwnd, m);
            }
            false
        }
        Op::Away { give_back } => {
            if open_token() != 0 {
                // Another menu took its place meanwhile.
                return false;
            }
            if give_back != 0 && win::foreground() == hwnd {
                win::set_foreground(give_back);
            }
            // Faded back towards its anchor; then cloaked with its glass and its glass pieces
            // hidden, so nothing of it shows or takes clicks, then hidden; it keeps its size for
            // the next menu. Unless another menu opened meanwhile.
            motion::conceal(hwnd, LEAVE.with(Cell::get), move || {
                if open_token() != 0 {
                    return;
                }
                glass::cloak(hwnd, true);
                PANEL.with(|p| {
                    if let Some(panel) = p.borrow().as_ref() {
                        panel.set_islands_only(&[], 1.0, None);
                    }
                });
                win::hide(hwnd);
            });
            false
        }
    }
}

/// Give the glass the layout's islands (and the window its region: only they take clicks).
fn set_glass(laid: &Laid, scale: f32) {
    let list: Vec<Island> = layout::pieces(laid, scale).into_iter().map(|p| Island::at(p, layout::RADIUS)).collect();
    PANEL.with(|p| {
        if let Some(panel) = p.borrow().as_ref() {
            panel.set_style(surface::glass_style(layout::RADIUS));
            panel.set_islands_only(&list, scale, None);
        }
    });
}

fn set_outside(laid: &Laid) {
    let rects: Vec<_> = laid.levels.iter().map(|r| (r.left, r.top, r.right, r.bottom)).collect();
    outside::set_rects(&rects);
}

impl MenuView {
    fn new(window: &mut Window, cx: &mut Context<Self>, hwnd: isize) -> Self {
        if hwnd != 0 {
            glass::cloak(hwnd, true);
            let panel = GlassPanel::attach(hwnd, surface::glass_style(layout::RADIUS));
            // Nothing shows or takes clicks until a menu is laid out.
            panel.set_islands_only(&[], 1.0, None);
            PANEL.with(|p| *p.borrow_mut() = Some(panel));
        }
        let waker = wake::waker(cx, |view: &mut Self, cx| view.on_wake(cx));
        let access = Access::attach(hwnd, "Menu", waker.clone());
        let activation = cx.observe_window_activation(window, |view: &mut Self, window, cx| {
            let active = window.is_window_active();
            let lost = match view.open.as_mut() {
                Some(open) if active => {
                    open.had_focus = true;
                    false
                }
                Some(open) => open.had_focus,
                None => false,
            };
            if lost {
                view.finish(None, false, cx);
            }
        });
        Self {
            hwnd,
            handle: window.window_handle(),
            focus: cx.focus_handle(),
            access,
            waker,
            open: None,
            leaving: None,
            measure: Measure::default(),
            epoch: Instant::now(),
            dwell: None,
            _activation: activation,
        }
    }

    fn now(&self) -> f64 {
        self.epoch.elapsed().as_secs_f64()
    }

    /// Run `op` on the window in a task of its own. A menu shown gets the keyboard focus.
    fn run(&self, op: Op, cx: &mut Context<Self>) {
        let (hwnd, handle, focus) = (self.hwnd, self.handle, self.focus.clone());
        if hwnd == 0 {
            return;
        }
        cx.spawn(async move |this, cx| {
            if apply(hwnd, op) {
                let _ = cx.update_window(handle, |_, window, cx| focus.focus(window, cx));
                let _ = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    fn measure_rows(measure: &mut Measure, ts: &TextSystem, rows: &[Row], max_h: f32) -> Level {
        layout::measure(rows, |text, size| measure.width(ts, text, size), max_h)
    }

    /// Open a menu of `rows` at `at`, in place of the one open.
    pub(super) fn open(
        &mut self,
        token: u64,
        rows: Vec<Row>,
        caller: Rc<dyn Caller>,
        at: Anchor,
        keyboard: bool,
        cx: &mut Context<Self>,
    ) {
        let before = match self.open.take() {
            // Another menu was open: this one takes its place, and the focus goes back where that
            // one would have given it.
            Some(old) => {
                outside::stop();
                old.caller.closed();
                old.before
            }
            None => 0,
        };
        self.dwell = None;
        OPEN_TOKEN.store(0, Ordering::Release);
        // A menu still fading away goes now: this one takes its place.
        self.leaving = None;
        let ts = cx.text_system().clone();
        let placed = win::monitor_at(at.x, at.y).and_then(|(work, scale)| {
            let level = Self::measure_rows(&mut self.measure, &ts, &rows, layout::max_height(&work, scale));
            let laid = layout::lay_out(at, work, scale, &[&level], &[])?;
            Some((work, scale, level, laid))
        });
        let Some((work, scale, level, laid)) = placed.filter(|_| self.hwnd != 0) else {
            // Not a size to give a window: no menu rather than a risk to the compositor.
            caller.closed();
            self.run(Op::Away { give_back: 0 }, cx);
            return;
        };
        let fg = win::foreground();
        let before = if before != 0 { before } else if fg != self.hwnd { fg } else { 0 };
        let mut nav = Nav::default();
        if keyboard {
            nav.light_first(&rows);
        }
        set_outside(&laid);
        self.open = Some(Open {
            token,
            rows,
            caller,
            anchor: at,
            work,
            scale,
            nav,
            levels: vec![level],
            scroll: vec![0.0],
            scroll_chain: Vec::new(),
            before,
            had_focus: false,
            pressed_inside: false,
            last_pointer: None,
            laid: laid.clone(),
            warm: Some(0),
        });
        OPEN_TOKEN.store(token, Ordering::Release);
        outside::start(self.waker.as_fn());
        self.run(Op::Present { token, laid, scale }, cx);
        cx.notify();
    }

    /// The caller replaced the entries of the menu `token`.
    pub(super) fn set_rows(&mut self, token: u64, rows: Vec<Row>, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut().filter(|o| o.token == token) else { return };
        if open.rows != rows {
            open.rows = rows;
            open.nav.fit(&open.rows);
            self.refresh(cx);
        }
    }

    /// Close the menu `token` (any, with None) without a pick.
    pub(super) fn close(&mut self, token: Option<u64>, cx: &mut Context<Self>) {
        if self.open.as_ref().is_some_and(|o| token.is_none_or(|t| t == o.token)) {
            self.finish(None, true, cx);
        }
    }

    /// For the example and tests: open the submenus along `path`.
    pub(super) fn open_path(&mut self, path: &[usize], cx: &mut Context<Self>) {
        let Some(open) = self.open.as_mut() else { return };
        let before = open.nav.clone();
        let mut nav = Nav::default();
        for (level, &row) in path.iter().enumerate() {
            let is_sub = nav::level_rows(&open.rows, &nav.chain, level)
                .and_then(|r| r.get(row))
                .is_some_and(|r| r.submenu().is_some() && r.enabled);
            if !is_sub || level + 1 >= super::model::MAX_LEVELS {
                break;
            }
            nav.chain.push(row);
            nav.hot[level] = Some(row);
            nav.hot.push(None);
            nav.level = level + 1;
        }
        open.nav = nav;
        self.after(Outcome::Nothing, before, cx);
    }

    /// Close the open menu, handing `pick` to its caller. With `give_back`, the window that had
    /// the focus before gets it back, if the menu still has it.
    fn finish(&mut self, pick: Option<usize>, give_back: bool, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else { return };
        OPEN_TOKEN.store(0, Ordering::Release);
        outside::stop();
        self.dwell = None;
        self.run(Op::Away { give_back: if give_back { open.before } else { 0 } }, cx);
        match pick {
            Some(i) => open.caller.pick(i, cx),
            None => open.caller.closed(),
        }
        // Drawn as it was until it has faded away, unless another menu opens meanwhile.
        let token = open.token;
        self.leaving = Some(open);
        motion::after_leave(cx, motion::MENU, move |this, cx| {
            if this.leaving.as_ref().is_some_and(|o| o.token == token) {
                this.leaving = None;
                cx.notify();
            }
        });
    }

    /// A wake from another thread: a click outside, or a screen reader.
    fn on_wake(&mut self, cx: &mut Context<Self>) {
        if self.open.is_some() && outside::take_click() {
            self.finish(None, false, cx);
        }
        cx.notify();
    }

    /// Lay the open levels out again (the navigation, the rows or a scroll changed), and move
    /// the window if they moved.
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let ts = cx.text_system().clone();
        let Some(open) = self.open.as_mut() else { return };
        open.nav.fit(&open.rows);
        let max_h = layout::max_height(&open.work, open.scale);
        let levels: Vec<Level> = (0..open.nav.levels())
            .map_while(|l| nav::level_rows(&open.rows, &open.nav.chain, l))
            .map(|rows| Self::measure_rows(&mut self.measure, &ts, rows, max_h))
            .collect();
        layout::sync_scroll(&mut open.scroll, &mut open.scroll_chain, &open.nav.chain, &levels);
        let tops: Vec<f32> = open
            .nav
            .chain
            .iter()
            .zip(&levels)
            .zip(&open.scroll)
            .map(|((&row, level), &s)| level.rows.get(row).map_or(0.0, |&(top, _)| top - s))
            .collect();
        let refs: Vec<&Level> = levels.iter().collect();
        let Some(laid) = layout::lay_out(open.anchor, open.work, open.scale, &refs, &tops) else {
            self.finish(None, true, cx);
            return;
        };
        open.levels = levels;
        if laid != open.laid {
            set_outside(&laid);
            open.laid = laid.clone();
            let (token, scale) = (open.token, open.scale);
            self.run(Op::Move { token, laid, scale }, cx);
        }
        cx.notify();
    }

    /// After the navigation changed from `before`: hand the caller the value of a submenu that
    /// opened, wait for a resting pointer, lay out again, and close on a pick or Esc.
    fn after(&mut self, outcome: Outcome, before: Nav, cx: &mut Context<Self>) {
        let now = self.now();
        let Some(open) = self.open.as_mut() else { return };
        if open.nav.chain != before.chain {
            let same = before.chain.iter().zip(&open.nav.chain).take_while(|(a, b)| a == b).count();
            for l in same..open.nav.chain.len() {
                let row = nav::level_rows(&open.rows, &open.nav.chain, l).and_then(|r| r.get(open.nav.chain[l]));
                if let Some(i) = row.and_then(|r| r.opens) {
                    open.caller.opened(i, cx);
                }
            }
        }
        let wait = open.nav.tick(&open.rows, now);
        self.dwell = wait.map(|wait| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs_f64(wait.max(0.01))).await;
                let _ = this.update(cx, |view, cx| view.on_dwell(cx));
            })
        });
        match outcome {
            Outcome::Pick(i) => self.finish(Some(i), true, cx),
            Outcome::Close => self.finish(None, true, cx),
            Outcome::Nothing => self.refresh(cx),
        }
    }

    fn on_dwell(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.open.as_ref() else { return };
        let before = open.nav.clone();
        self.after(Outcome::Nothing, before, cx);
    }

    /// The deepest level under a point of the window (logical px), and the row there.
    fn hit(&self, p: Point<Pixels>, window: &Window) -> Option<(usize, Option<usize>)> {
        let open = self.open.as_ref()?;
        let ppp = window.scale_factor();
        let (x, y) = (f32::from(p.x) * ppp, f32::from(p.y) * ppp);
        let w = open.laid.window;
        (0..open.levels.len().min(open.laid.levels.len())).rev().find_map(|l| {
            let r = open.laid.levels[l];
            let local = ((x - (r.left - w.left) as f32) / open.scale, (y - (r.top - w.top) as f32) / open.scale);
            let scroll = open.scroll.get(l).copied().unwrap_or(0.0);
            layout::row_at(&open.levels[l], (0.0, 0.0), scroll, local).map(|row| (l, row))
        })
    }

    fn mouse_move(&mut self, p: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.hit(p, window);
        let now = self.now();
        let Some(open) = self.open.as_mut() else { return };
        let at = (f32::from(p.x), f32::from(p.y));
        if open.last_pointer == Some(at) {
            return;
        }
        open.last_pointer = Some(at);
        let before = open.nav.clone();
        if let Some((level, row)) = target {
            open.nav.hover(&open.rows, level, row, now);
        }
        if open.nav != before {
            self.after(Outcome::Nothing, before, cx);
        }
    }

    fn mouse_down(&mut self, p: Point<Pixels>, window: &mut Window) {
        let target = self.hit(p, window);
        if let (Some(open), Some(_)) = (self.open.as_mut(), target) {
            open.pressed_inside = true;
        }
    }

    fn mouse_up(&mut self, p: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.hit(p, window);
        let Some(open) = self.open.as_mut() else { return };
        if !open.pressed_inside {
            return;
        }
        open.pressed_inside = false;
        if let Some((level, Some(row))) = target {
            let before = open.nav.clone();
            let outcome = open.nav.click(&open.rows, level, row);
            self.after(outcome, before, cx);
        }
    }

    fn wheel(&mut self, ev: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        let target = self.hit(ev.position, window);
        let Some(open) = self.open.as_mut() else { return };
        let Some((l, _)) = target else { return };
        let dy = f32::from(ev.delta.pixel_delta(px(layout::ROW_H)).y);
        let (Some(s), Some(level)) = (open.scroll.get_mut(l), open.levels.get(l)) else { return };
        let to = (*s - dy).clamp(0.0, level.max_scroll());
        if to != *s {
            *s = to;
            // The row under the pointer changed: light the new one.
            open.last_pointer = None;
            self.refresh(cx);
            self.mouse_move(ev.position, window, cx);
        }
    }

    fn key(&mut self, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        let m = &ev.keystroke.modifiers;
        let Some(key) = Key::from_gpui(&ev.keystroke.key, ev.keystroke.key_char.as_deref(), m.control || m.alt || m.platform)
        else {
            return;
        };
        cx.stop_propagation();
        let Some(open) = self.open.as_mut() else { return };
        let before = open.nav.clone();
        let outcome = open.nav.key(&open.rows, key);
        // The keyboard's row in view.
        let l = open.nav.level;
        if let (Some(Some(hot)), Some(level), Some(s)) = (open.nav.hot.get(l), open.levels.get(l), open.scroll.get_mut(l)) {
            *s = level.reveal(*hot, *s);
        }
        self.after(outcome, before, cx);
    }
}

impl Render for MenuView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div()
            .id("menu")
            .size_full()
            .font_family(TEXT_FONT)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| this.key(ev, cx)))
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, window, cx| this.mouse_move(ev.position, window, cx)))
            .on_any_mouse_down(cx.listener(|this, ev: &MouseDownEvent, window, _| this.mouse_down(ev.position, window)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, ev: &MouseUpEvent, window, cx| this.mouse_up(ev.position, window, cx)))
            .on_mouse_up(MouseButton::Right, cx.listener(|this, ev: &MouseUpEvent, window, cx| this.mouse_up(ev.position, window, cx)))
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, window, cx| this.wheel(ev, window, cx)));
        let ppp = window.scale_factor();
        let Self { open, leaving, access, .. } = self;
        let Some(open) = open.as_mut().or(leaving.as_mut()) else {
            access.publish((0.0, 0.0), ppp);
            return root;
        };
        open.had_focus |= window.is_window_active();
        let p = Palette::current();
        let composed = PANEL.with(|panel| panel.borrow().as_ref().is_none_or(GlassPanel::composed));
        let pieces = layout::pieces(&open.laid, ppp);
        let mut root = root;
        for (l, (level, piece)) in open.levels.iter().zip(&pieces).enumerate() {
            let Some(rows) = nav::level_rows(&open.rows, &open.nav.chain, l) else { break };
            let lit = Lit { hot: open.nav.hot.get(l).copied().flatten(), open: open.nav.chain.get(l).copied() };
            let scroll = open.scroll.get(l).copied().unwrap_or(0.0);
            let drawn = draw_level(level, rows, lit, scroll, *piece, &p, composed);
            // A submenu's rows fade in on their glass; the menu itself comes with its window.
            root = match open.nav.chain.get(l.wrapping_sub(1)) {
                Some(&parent) if l > 0 => {
                    let id = gpui::ElementId::from(gpui::SharedString::from(format!("level-{}-{l}-{parent}", open.token)));
                    root.child(motion::fade_in(drawn, id))
                }
                _ => root.child(drawn),
            };
            if access.listening() {
                let focused = (l == open.nav.level).then_some(lit.hot).flatten();
                speak(access, level, rows, focused, scroll, *piece, l);
            }
        }
        let size = window.viewport_size();
        access.publish((f32::from(size.width), f32::from(size.height)), ppp);
        // Let it out once drawn at the monitor's scale.
        let mut uncloak = None;
        if let Some(n) = open.warm {
            let scaled = (ppp - open.scale).abs() < 0.01;
            if n + 1 >= WARM_FRAMES && (scaled || n >= WARM_CAP) {
                open.warm = None;
                uncloak = Some(open.token);
            } else {
                open.warm = Some(n + 1);
                window.request_animation_frame();
            }
        }
        if let Some(token) = uncloak {
            // From the side of the point it hangs from: down from above it, up from below it.
            let from = if open.anchor.up || open.laid.window.top < open.anchor.y - 1 {
                motion::From::Below
            } else {
                motion::From::Above
            };
            self.run(Op::Uncloak { token, from }, cx);
        }
        root
    }
}

/// What a level shows lit.
#[derive(Clone, Copy)]
struct Lit {
    hot: Option<usize>,
    /// The row whose submenu is open.
    open: Option<usize>,
}

/// Name one level's visible rows for screen readers, the lit row holding the focus (so moving
/// through the menu is read out). A reader's click lands on the row as a mouse click.
fn speak(access: &mut Access, level: &Level, rows: &[Row], focused: Option<usize>, scroll: f32, piece: [f32; 4], depth: usize) {
    let [x, y, w, _] = piece;
    let (view_top, view_bottom) = (y + PAD, y + level.size.1 - PAD);
    for (i, (r, &(top, h))) in rows.iter().zip(&level.rows).enumerate() {
        let (t, b) = ((y + top - scroll).max(view_top), (y + top - scroll + h).min(view_bottom));
        if b <= t {
            continue;
        }
        let Some((role, checked, name)) = layout::spoken(r) else { continue };
        let mut item = access::Item::new(access::id_of(("menu row", depth, i)), [x + PAD, t, w - 2.0 * PAD, b - t], role, name)
            .enabled(r.enabled || role == Role::Label)
            .focused(focused == Some(i));
        if let Some(on) = checked {
            item = item.toggled(on);
        }
        access.item(item);
    }
}

fn opaque(c: Rgba) -> Rgba {
    Rgba { a: 1.0, ..c }
}

/// One level: its island (painted here only when there is no glass under it), its rows clipped
/// to the space inside the padding, and a scroll bar when it scrolls.
fn draw_level(level: &Level, rows: &[Row], lit: Lit, scroll: f32, piece: [f32; 4], p: &Palette, composed: bool) -> Div {
    let [x, y, w, h] = piece;
    let mut el = div().absolute().left(px(x)).top(px(y)).w(px(w)).h(px(h)).rounded(px(layout::RADIUS));
    if !composed || p.high_contrast {
        // High contrast: the window colour, outlined in the text colour, as Windows' menus are.
        let (fill, line) = if p.high_contrast { (opaque(p.bg), p.text) } else { (opaque(p.card), p.border_strong) };
        el = el.bg(fill).border_1().border_color(line);
    }
    let mut view = div()
        .absolute()
        .left_0()
        .top(px(PAD))
        .w(px(w))
        .h(px((level.size.1 - 2.0 * PAD).max(0.0)))
        .overflow_hidden();
    let view_h = level.size.1 - 2.0 * PAD;
    for (i, (r, &(top, rh))) in rows.iter().zip(&level.rows).enumerate() {
        let row_top = top - PAD - scroll;
        if row_top + rh <= 0.0 || row_top >= view_h {
            continue;
        }
        let row = div().absolute().left(px(PAD)).top(px(row_top)).w(px(w - 2.0 * PAD)).h(px(rh));
        view = view.child(draw_row(row, level, r, lit, i, p));
    }
    el = el.child(view);
    // A level that scrolls: a thin bar in the right padding, as long as the share shown.
    let max = level.max_scroll();
    if max > 0.0 {
        let track_top = layout::RADIUS / 2.0;
        let track_h = level.size.1 - layout::RADIUS;
        let share = (level.size.1 / level.content).clamp(0.1, 1.0);
        let bar_h = track_h * share;
        let bar_top = track_top + (track_h - bar_h) * (scroll / max).clamp(0.0, 1.0);
        el = el.child(
            div()
                .absolute()
                .left(px(w - PAD / 2.0 - layout::BAR_W / 2.0))
                .top(px(bar_top))
                .w(px(layout::BAR_W))
                .h(px(bar_h))
                .rounded(px(layout::BAR_W / 2.0))
                .bg(p.border_strong),
        );
    }
    el
}

fn draw_row(row: Div, level: &Level, r: &Row, lit: Lit, i: usize, p: &Palette) -> AnyElement {
    let label_x = level.label_x();
    match &r.kind {
        RowKind::Separator => {
            return row
                .flex()
                .items_center()
                .px(px(layout::SIDE - 4.0))
                .child(div().flex_1().h(px(1.0)).bg(if p.high_contrast { p.text } else { p.border }))
                .into_any_element();
        }
        RowKind::Heading => {
            return row
                .flex()
                .items_end()
                .pb(px(5.0))
                .px(px(layout::SIDE))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(px(layout::HEADING_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(p.muted)
                        .child(r.label.clone()),
                )
                .into_any_element();
        }
        RowKind::Note => {
            return row
                .flex()
                .items_center()
                .pl(px(label_x))
                .pr(px(layout::SIDE))
                .child(div().flex_1().min_w_0().truncate().text_size(px(layout::HINT_SIZE)).text_color(p.muted).child(r.label.clone()))
                .into_any_element();
        }
        _ => {}
    }
    let open = lit.open == Some(i);
    let hot = lit.hot == Some(i) || open;
    // High contrast: the lit row is highlight under highlight text, as Windows' menus are.
    let hc_lit = p.high_contrast && hot && r.enabled;
    let mut row = row.rounded(px(layout::ROW_RADIUS)).flex().items_center();
    if hc_lit {
        row = row.bg(p.accent);
    } else if hot && r.enabled {
        // The quiet hover; the accent is for what is checked, not for where the pointer is.
        row = row.bg(p.row_hover);
    }
    if let RowKind::Picture(_, image, size) = &r.kind {
        let pic = img(image.clone()).w(px(size.0)).h(px(size.1)).flex_none();
        row = row.pl(px(layout::SIDE)).child(pic);
        if !r.enabled {
            row = row.opacity(0.45);
        }
        return row.into_any_element();
    }
    let fg = match () {
        _ if hc_lit => p.on_accent,
        _ if !r.enabled => p.muted,
        _ if r.danger => p.danger_text,
        _ => p.text,
    };
    let icon_fg = match () {
        _ if hc_lit || !r.enabled || r.danger => fg,
        _ if hot || p.high_contrast => p.text,
        _ => p.subtext,
    };
    row = row.pl(px(layout::SIDE)).pr(px(layout::SIDE));
    if !r.enabled && !p.high_contrast {
        // Muted alone is close to the text colour in the light palette.
        row = row.opacity(0.6);
    }
    if level.icons {
        let mut column = div().w(px(layout::ICON_W)).h_full().flex_none().flex().items_center().justify_center();
        let glyph_el = |g: char, size: f32, color: Rgba| {
            div().font_family(ICON_FONT).text_size(px(size)).text_color(color).child(g.to_string())
        };
        let inner: Option<AnyElement> = match (&r.image, r.icon, r.checked) {
            (Some(image), _, _) => {
                let pic = img(image.clone()).w(px(layout::IMAGE)).h(px(layout::IMAGE));
                Some(if r.enabled { pic.into_any_element() } else { pic.opacity(0.45).into_any_element() })
            }
            (None, Some(g), _) => Some(glyph_el(g, 14.0, icon_fg).into_any_element()),
            (None, None, true) => {
                let tick = if hc_lit || !r.enabled { fg } else { p.accent_text };
                Some(glyph_el(glyph::CHECK, 12.0, tick).into_any_element())
            }
            (None, None, false) => None,
        };
        if let Some(inner) = inner {
            if r.checked && (r.icon.is_some() || r.image.is_some()) {
                // A checked row with an icon: the icon sits in a small accent well.
                let mut well = div().size(px(24.0)).flex_none().flex().items_center().justify_center().rounded(px(6.0));
                well = if p.high_contrast { well.border_1().border_color(fg) } else { well.bg(p.accent_bg).border_1().border_color(p.accent_border) };
                column = column.child(well.child(inner));
            } else {
                column = column.child(inner);
            }
        }
        row = row.child(column).child(div().w(px(layout::GAP)).flex_none());
    }
    row = row.child(div().flex_1().min_w_0().truncate().text_size(px(layout::LABEL_SIZE)).text_color(fg).child(r.label.clone()));
    if let RowKind::Submenu(_) = r.kind {
        let col = if hc_lit {
            p.on_accent
        } else if open || hot {
            p.text
        } else {
            p.muted
        };
        row = row.child(
            div()
                .ml(px(layout::GAP))
                .flex_none()
                .font_family(ICON_FONT)
                .text_size(px(10.0))
                .text_color(col)
                .child(glyph::CHEVRON.to_string()),
        );
    } else if !r.hint.is_empty() {
        // A long hint (a folder's path) gets at most half the row, cut with an ellipsis.
        let room = ((level.size.0 - 2.0 * PAD - label_x - layout::SIDE) * 0.5).max(10.0);
        let col = if hc_lit { p.on_accent } else { p.muted };
        row = row.child(
            div()
                .ml(px(layout::GAP * 2.0))
                .flex_none()
                .max_w(px(room))
                .truncate()
                .text_size(px(layout::HINT_SIZE))
                .text_color(col)
                .child(r.hint.clone()),
        );
    }
    row.into_any_element()
}
