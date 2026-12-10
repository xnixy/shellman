//! Motion: windows and shell surfaces that ease in and out instead of popping.
//!
//! A surface arrives with a short fade and a small slide from where it comes from (the launcher
//! rises, the control centre drops from the top bar, a menu from its anchor), and leaves the same
//! way, faster. An app window rises into place when it opens or is restored, and sinks away when
//! it closes or is minimised. Everything takes 100 to 220 ms and eases out on the way in and in on
//! the way out. Each motion can be turned round at any point: a surface summoned again while it is
//! leaving comes back from where it is, never from the start.
//!
//! How. A whole window moves and fades in DWM, not in GPUI: each window that
//! [`crate::surface::open_surface`] or [`crate::window::open_window`] makes is a layered window
//! ([`prepare`]), and a thread of this module steps every running motion once per composition
//! (`DwmFlush`): it sets the window's layered opacity (`SetLayeredWindowAttributes`, which DWM
//! applies to GPUI's DirectComposition content as a whole) and moves it a few pixels
//! (`SetWindowPos`). The window's glass is a window of its own (`shellman_ui::glass`), so the
//! same opacity goes to it, and it follows the move in the same message, as it always does: the
//! two never part. Nothing is drawn again for any of this, so a motion costs no GPUI frames, works
//! the same over glass, acrylic and solid windows, and never shows a frame of a passing size.
//!
//! Why not the alternatives:
//! - GPUI's own animation (`with_animation`) can fade and shift content, but not the glass under
//!   it (another window) or a window's acrylic, and it draws every frame of the motion. It is used
//!   for content changing inside a surface that shows (see [`fade_in`]), where both are fine.
//! - DirectComposition visuals of our own cannot reach GPUI's: its renderer keeps its device and
//!   visual tree to itself.
//! - DWM's own transitions (`DWMWA_TRANSITIONS_FORCEDISABLED` left off) only run for windows with
//!   a caption, never for the shell's pop-ups, and an app window's glass would not take part:
//!   content would zoom while its glass popped. So they are turned off on app windows, where this
//!   module runs instead.
//!
//! Turned off by Windows' "Animation effects" (`SPI_GETCLIENTAREAANIMATION`, Settings,
//! Accessibility, Visual effects): then everything shows and hides at once, as before. For tests,
//! `SHELLMAN_MOTION=0` or `1` overrides it.
//!
//! Moving and showing a GPUI window must happen outside GPUI's updates (see `surface`): the
//! motion thread's moves are messages GPUI handles in its own loop, and what runs after a window
//! has left ([`conceal`]'s `then`) runs on the window's thread from a message of its own.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};
use windows::core::{w, BOOL};
use windows::Win32::Foundation::{COLORREF, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_TRANSITIONS_FORCEDISABLED,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetPropW, GetWindowLongPtrW, GetWindowRect, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible,
    PostMessageW, RegisterWindowMessageW, RemovePropW, SetLayeredWindowAttributes, SetPropW, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, SystemParametersInfoW, GWL_EXSTYLE, LWA_ALPHA, SC_MINIMIZE,
    SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SW_MINIMIZE,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WM_NCDESTROY, WM_PAINT, WM_SYSCOMMAND, WS_EX_LAYERED,
};

/// Where a window comes from as it arrives, and goes back to as it leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum From {
    /// Nowhere: it only fades (an overlay over a whole monitor).
    Nowhere,
    /// From below: it rises into place.
    Below,
    /// From above: it drops into place (a panel under the top bar, a menu under its anchor).
    Above,
    /// From the left.
    Left,
    /// From the right.
    Right,
}

/// How a window moves: where from, how far, and how long it takes to arrive and to leave.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub from: From,
    /// How far it travels, in logical pixels.
    pub distance: f32,
    /// How long arriving takes, from out of sight to in place.
    pub enter: Duration,
    /// How long leaving takes, from in place to out of sight.
    pub leave: Duration,
}

impl Motion {
    pub const fn new(from: From, distance: f32, enter_ms: u64, leave_ms: u64) -> Self {
        Self { from, distance, enter: Duration::from_millis(enter_ms), leave: Duration::from_millis(leave_ms) }
    }

    /// The same motion from another side.
    pub const fn from(self, from: From) -> Self {
        Self { from, ..self }
    }
}

/// A menu: quick, a few pixels from its anchor's side.
pub const MENU: Motion = Motion::new(From::Above, 6.0, 150, 100);
/// A panel in the middle of a screen (the launcher): it rises a little.
pub const PANEL: Motion = Motion::new(From::Below, 14.0, 190, 120);
/// A panel hanging from the top bar (the control centre, the calendar, notifications).
pub const FLYOUT: Motion = Motion::new(From::Above, 10.0, 180, 120);
/// A panel at a screen's edge (the shelf): it comes in from that edge.
pub const EDGE: Motion = Motion::new(From::Right, 16.0, 190, 130);
/// The window switcher: shown while keys are held, so the quickest of all.
pub const SWITCHER: Motion = Motion::new(From::Below, 6.0, 130, 90);
/// An overlay over a whole monitor (Task View): a fade alone.
pub const OVERLAY: Motion = Motion::new(From::Nowhere, 0.0, 160, 110);
/// An app window opening or closing.
pub const WINDOW: Motion = Motion::new(From::Below, 16.0, 200, 140);
/// An app window minimised to the dock, or restored from it.
pub const MINIMISE: Motion = Motion::new(From::Below, 48.0, 200, 170);

/// Whether windows move: Windows' "Animation effects", unless `SHELLMAN_MOTION` says otherwise.
pub fn enabled() -> bool {
    static FORCED: OnceLock<Option<bool>> = OnceLock::new();
    let forced = *FORCED.get_or_init(|| match std::env::var("SHELLMAN_MOTION").as_deref() {
        Ok("0") => Some(false),
        Ok("1") => Some(true),
        _ => None,
    });
    if let Some(on) = forced {
        return on;
    }
    let mut on = BOOL(1);
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut on).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_err() || on.as_bool()
}

/// Tells GPUI whether to keep its own animations still (`with_animation` reads it): the
/// opposite of [`enabled`]. Free when nothing changed.
pub fn sync_gpui(cx: &mut gpui::App) {
    cx.set_reduce_motion(!enabled());
}

/// How long after a leave's end [`after_leave`] waits: a frame or two, for the window to be out of
/// sight (its `then` runs on the window's thread once the motion thread says it has left).
pub(crate) const LEAVE_SETTLED: Duration = Duration::from_millis(40);

/// Runs `f` once a surface leaving with `motion` is out of sight (at once, on GPUI's next turn,
/// with motion off): for what a view resets when it hides (its search text, open menus), which
/// would otherwise change before the eyes as the surface fades.
pub fn after_leave<V: 'static>(
    cx: &mut gpui::Context<V>,
    motion: Motion,
    f: impl FnOnce(&mut V, &mut gpui::Context<V>) + 'static,
) {
    let wait = if enabled() { motion.leave + LEAVE_SETTLED } else { Duration::ZERO };
    cx.spawn(async move |this, cx| {
        if !wait.is_zero() {
            cx.background_executor().timer(wait).await;
        }
        let _ = this.update(cx, f);
    })
    .detach();
}

/// Content that fades in as it first appears (each time `id` is new), with GPUI's animation: for
/// motion inside a surface that is already showing (a submenu's rows). Still when motion is off
/// (see [`sync_gpui`]).
pub fn fade_in<E: gpui::Styled + gpui::IntoElement + 'static>(
    element: E,
    id: impl Into<gpui::ElementId>,
) -> gpui::AnimationElement<E> {
    use gpui::{Animation, AnimationExt};
    element.with_animation(
        id,
        Animation::new(Duration::from_millis(140)).with_easing(gpui::ease_out_quint()),
        |e, t| e.opacity(t),
    )
}

/// Makes `hwnd` a window that can move: layered at full opacity, and able to hear when one of its
/// motions is over. Call once, on its thread, outside GPUI's updates, before it is first shown;
/// `open_surface` and `open_window` do. `app` also turns off DWM's own transitions for it.
pub fn prepare(hwnd: isize, app: bool) {
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut _);
    unsafe {
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        if ex & WS_EX_LAYERED.0 == 0 {
            SetWindowLongPtrW(h, GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as isize);
        }
        // A layered window shows nothing until it is given an opacity.
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA);
        if app {
            let off = BOOL(1);
            let _ = DwmSetWindowAttribute(h, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const off).cast(), 4);
            // Found by other processes (the dock), which minimise it through its own window.
            let _ = SetPropW(h, APP_PROP, Some(HANDLE(1 as *mut _)));
        }
        let _ = SetWindowSubclass(h, Some(motion_proc), SUBCLASS, 0);
    }
    let mut tracks = engine().tracks.lock().unwrap_or_else(|e| e.into_inner());
    tracks.entry(hwnd).or_insert_with(|| Track { p: 1.0, ..Default::default() }).prepared = true;
}

/// The property on an app window made ready by [`prepare`].
const APP_PROP: windows::core::PCWSTR = w!("ShellmanMotionApp");

/// Minimises any window, from any process. One of shellman's own app windows is asked through
/// its window menu's command, so it sinks away first (DWM's own animation is off for it, see
/// [`prepare`]); any other, or one that does not answer, is minimised at once, as before, with
/// whatever animation Windows gives it.
pub fn minimise(hwnd: isize) {
    let h = HWND(hwnd as *mut _);
    unsafe {
        let ours = !GetPropW(h, APP_PROP).is_invalid();
        if ours && !IsHungAppWindow(h).as_bool() {
            let _ = PostMessageW(Some(h), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
        } else {
            let _ = ShowWindow(h, SW_MINIMIZE);
        }
    }
}

/// Whether `hwnd` was made ready by [`prepare`] (and so stays layered).
pub fn is_prepared(hwnd: isize) -> bool {
    let tracks = engine().tracks.lock().unwrap_or_else(|e| e.into_inner());
    tracks.get(&hwnd).is_some_and(|t| t.prepared)
}

/// Uncloaks `hwnd` and its glass (`shellman_ui::glass::cloak`) with `motion`: in place of
/// `cloak(hwnd, false)`. Call it once the window is placed where it belongs. From any thread;
/// sends the window no message. Leaving is turned round where it is.
pub fn reveal(hwnd: isize, motion: Motion) {
    let from_nothing = !on_screen(hwnd);
    if !arrive(hwnd, motion, Duration::ZERO, from_nothing) {
        set_alpha(hwnd, 255);
    }
    shellman_ui::glass::cloak(hwnd, false);
}

/// Brings in a window about to be shown, or just shown and not yet drawn (an app window opening
/// or being restored): it starts out of sight, waits `delay` (for its first frame), and arrives.
pub fn appear(hwnd: isize, motion: Motion, delay: Duration) {
    if !arrive(hwnd, motion, delay, true) {
        set_alpha(hwnd, 255);
    }
}

/// Keeps `hwnd` out of sight (fully transparent) until [`release`]: for a window about to be
/// shown or restored whose next frame is not drawn yet. Does nothing with motion off.
pub fn hold(hwnd: isize) {
    if hwnd == 0 || !enabled() {
        return;
    }
    {
        let mut tracks = engine().tracks.lock().unwrap_or_else(|e| e.into_inner());
        let Some(t) = tracks.get_mut(&hwnd).filter(|t| t.prepared) else { return };
        t.seg = None;
        t.then = None;
        t.generation += 1;
        t.p = 0.0;
    }
    set_alpha(hwnd, 0);
}

/// Brings in a window held by [`hold`] (from where it is, if it is moving already held). Does
/// nothing to a window that is not held, so it can be called more than once.
pub fn release(hwnd: isize, motion: Motion) {
    let held = {
        let tracks = engine().tracks.lock().unwrap_or_else(|e| e.into_inner());
        tracks.get(&hwnd).is_some_and(|t| t.seg.is_none() && t.p < 1.0)
    };
    if held && !arrive(hwnd, motion, Duration::ZERO, false) {
        set_alpha(hwnd, 255);
    }
}

/// Takes `hwnd` out of sight with `motion`, then runs `then` (which hides, cloaks, minimises or
/// closes it) on the window's thread, outside GPUI's updates; the window is then back in its place
/// at full opacity, for the next showing. With motion off, or the window not on screen, `then`
/// runs at once. Revealed again meanwhile, the window turns round and `then` never runs.
pub fn conceal(hwnd: isize, motion: Motion, then: impl FnOnce() + Send + 'static) {
    if hwnd == 0 || !enabled() || !on_screen(hwnd) {
        cancel(hwnd);
        then();
        return;
    }
    let cur = origin(hwnd);
    let scale = scale_of(hwnd);
    let e = engine();
    {
        let mut tracks = e.tracks.lock().unwrap_or_else(|e| e.into_inner());
        let Some(t) = tracks.get_mut(&hwnd).filter(|t| t.prepared) else {
            drop(tracks);
            then();
            return;
        };
        // Already leaving, or left with its `then` still to come: it carries on as it was, to the
        // new `then`.
        let left = t.seg.is_none() && t.p <= 0.0 && t.then.is_some();
        if t.seg.is_some_and(|s| !s.arriving()) || left {
            t.then = Some(Box::new(then));
            return;
        }
        let p0 = t.p;
        t.retarget(cur, offset(motion, scale));
        t.generation += 1;
        t.then = Some(Box::new(then));
        t.seg = Some(Seg { p0, p1: 0.0, start: Instant::now(), dur: motion.leave.mul_f32(p0.clamp(0.0, 1.0)) });
    }
    e.wake.notify_one();
}

/// Whether a motion of `hwnd` is running.
pub fn moving(hwnd: isize) -> bool {
    let tracks = engine().tracks.lock().unwrap_or_else(|e| e.into_inner());
    tracks.get(&hwnd).is_some_and(|t| t.seg.is_some())
}

/// Stops any motion of `hwnd` where it is and puts it back in place at full opacity (its pending
/// `then` is dropped).
pub fn cancel(hwnd: isize) {
    let back = {
        let mut tracks = engine().tracks.lock().unwrap_or_else(|e| e.into_inner());
        let Some(t) = tracks.get_mut(&hwnd) else { return };
        if t.seg.take().is_none() && t.p >= 1.0 {
            return;
        }
        t.then = None;
        t.generation += 1;
        t.p = 1.0;
        let back = t.at.filter(|at| *at != t.rest).map(|_| t.rest);
        t.at = Some(t.rest);
        back
    };
    if let Some((x, y)) = back {
        put(hwnd, x, y);
    }
    set_alpha(hwnd, 255);
}

/// Starts arriving, `from_nothing` (out of sight) unless a motion is running; false when there is
/// nothing to do (motion off, not prepared, already there).
fn arrive(hwnd: isize, motion: Motion, delay: Duration, from_nothing: bool) -> bool {
    if hwnd == 0 || !enabled() {
        cancel(hwnd);
        return false;
    }
    let cur = origin(hwnd);
    let scale = scale_of(hwnd);
    let e = engine();
    let p0 = {
        let mut tracks = e.tracks.lock().unwrap_or_else(|e| e.into_inner());
        let Some(t) = tracks.get_mut(&hwnd).filter(|t| t.prepared) else { return false };
        // Mid-motion it turns round where it is; otherwise it starts from nothing, or from
        // where it is (on screen and still, already there).
        let p0 = if t.seg.is_some() || !from_nothing { t.p } else { 0.0 };
        if p0 >= 1.0 && t.seg.is_none() {
            return false;
        }
        // Already arriving: it carries on as it was.
        if t.seg.is_some_and(|s| s.arriving()) {
            return true;
        }
        t.retarget(cur, offset(motion, scale));
        t.p = p0;
        t.generation += 1;
        t.then = None;
        t.seg = Some(Seg {
            p0,
            p1: 1.0,
            start: Instant::now() + delay,
            dur: motion.enter.mul_f32((1.0 - p0).clamp(0.0, 1.0)),
        });
        p0
    };
    // Faded to where it starts before anything of it can show.
    set_alpha(hwnd, alpha(p0));
    e.wake.notify_one();
    true
}

/// One window's motion.
#[derive(Default)]
struct Track {
    /// Made ready by [`prepare`].
    prepared: bool,
    /// Where the window belongs (its top-left, in physical pixels).
    rest: (i32, i32),
    /// Where this module last put it.
    at: Option<(i32, i32)>,
    /// How far from `rest` it is when out of sight, in physical pixels.
    offset: (f32, f32),
    /// How much of it shows: 0 out of sight, 1 in place.
    p: f32,
    /// The motion running, if any.
    seg: Option<Seg>,
    /// What to run once it has left.
    then: Option<Box<dyn FnOnce() + Send>>,
    /// Counts motions, so a stale "done" is ignored.
    generation: u64,
}

impl Track {
    /// A new motion from where the window is now (`cur`). Mid-motion, a window found on its path
    /// keeps its place and path; one found elsewhere was placed anew by its owner, and that is
    /// where it belongs now.
    fn retarget(&mut self, cur: (i32, i32), offset: (f32, f32)) {
        if self.seg.is_some() && on_path(cur, self.rest, self.offset) {
            return;
        }
        self.rest = cur;
        self.at = Some(cur);
        self.offset = offset;
    }

    /// Where the window goes at `p`.
    fn place(&self) -> (i32, i32) {
        let k = 1.0 - self.p;
        (self.rest.0 + (self.offset.0 * k).round() as i32, self.rest.1 + (self.offset.1 * k).round() as i32)
    }
}

/// Whether `cur` lies on the way from `rest` to `rest + offset` (to the pixel).
fn on_path(cur: (i32, i32), rest: (i32, i32), offset: (f32, f32)) -> bool {
    let (dx, dy) = ((cur.0 - rest.0) as f32, (cur.1 - rest.1) as f32);
    let within = |d: f32, o: f32| d >= o.min(0.0) - 1.0 && d <= o.max(0.0) + 1.0;
    within(dx, offset.0) && within(dy, offset.1)
}

#[derive(Clone, Copy)]
struct Seg {
    p0: f32,
    p1: f32,
    start: Instant,
    dur: Duration,
}

impl Seg {
    /// Towards full sight (1), not out of it (0). Asked of the end, not of the way there: a leave
    /// may start where it ends (from nothing, held), and is still a leave.
    fn arriving(&self) -> bool {
        self.p1 > 0.5
    }
}

/// Arriving decelerates (ease-out cubic); leaving accelerates (ease-in quadratic).
fn eased(x: f32, arriving: bool) -> f32 {
    if arriving {
        1.0 - (1.0 - x).powi(3)
    } else {
        x * x
    }
}

fn alpha(p: f32) -> u8 {
    (p.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The offset of a window out of sight, in physical pixels, at `scale` pixels per point.
fn offset(motion: Motion, scale: f32) -> (f32, f32) {
    let d = motion.distance * scale;
    match motion.from {
        From::Nowhere => (0.0, 0.0),
        From::Below => (0.0, d),
        From::Above => (0.0, -d),
        From::Left => (-d, 0.0),
        From::Right => (d, 0.0),
    }
}

struct Engine {
    tracks: Mutex<HashMap<isize, Track>>,
    wake: Condvar,
}

fn engine() -> &'static Engine {
    static ENGINE: OnceLock<Engine> = OnceLock::new();
    static STARTED: std::sync::Once = std::sync::Once::new();
    let e = ENGINE.get_or_init(|| Engine { tracks: Mutex::new(HashMap::new()), wake: Condvar::new() });
    STARTED.call_once(|| {
        let _ = std::thread::Builder::new().name("shellman motion".into()).spawn(run);
    });
    e
}

/// One step of one window, worked out under the lock and done after it.
struct Step {
    hwnd: isize,
    alpha: u8,
    /// Where to move it, and where it should be now (to notice its owner moving it).
    to: Option<((i32, i32), Option<(i32, i32)>)>,
    /// It has left: post the "done" of this generation.
    left: Option<u64>,
    arrived: bool,
}

/// The motion thread: idle until a motion starts, then one step per composition.
fn run() {
    let e = engine();
    let mut steps: Vec<Step> = Vec::new();
    loop {
        {
            let mut tracks = e.tracks.lock().unwrap_or_else(|e| e.into_inner());
            while !tracks.values().any(|t| t.seg.is_some()) {
                tracks = e.wake.wait(tracks).unwrap_or_else(|e| e.into_inner());
            }
        }
        pace();
        let now = Instant::now();
        {
            let mut tracks = e.tracks.lock().unwrap_or_else(|e| e.into_inner());
            for (&hwnd, t) in tracks.iter_mut() {
                let Some(seg) = t.seg else { continue };
                let arriving = seg.arriving();
                let x = if now <= seg.start {
                    0.0
                } else if seg.dur.is_zero() {
                    1.0
                } else {
                    ((now - seg.start).as_secs_f32() / seg.dur.as_secs_f32()).min(1.0)
                };
                t.p = seg.p0 + (seg.p1 - seg.p0) * eased(x, arriving);
                let done = x >= 1.0;
                if done {
                    t.p = seg.p1;
                    t.seg = None;
                }
                let slides = t.offset != (0.0, 0.0);
                let to = slides.then(|| {
                    let expected = t.at;
                    let place = t.place();
                    t.at = Some(place);
                    (place, expected)
                });
                steps.push(Step {
                    hwnd,
                    alpha: alpha(t.p),
                    to,
                    left: (done && !arriving).then_some(t.generation),
                    arrived: done && arriving,
                });
            }
        }
        for step in steps.drain(..) {
            apply(e, step);
        }
    }
}

/// Waits for the next composition; where DWM cannot say (no composition, a monitor asleep), about
/// one frame at 120 Hz.
fn pace() {
    let before = Instant::now();
    let flushed = unsafe { DwmFlush() }.is_ok();
    if !flushed || before.elapsed() < Duration::from_millis(1) {
        std::thread::sleep(Duration::from_millis(8));
    }
}

fn apply(e: &Engine, step: Step) {
    let hwnd = step.hwnd;
    if unsafe { !IsWindow(Some(HWND(hwnd as *mut _))).as_bool() } {
        e.tracks.lock().unwrap_or_else(|e| e.into_inner()).remove(&hwnd);
        return;
    }
    if let Some((mut to, expected)) = step.to {
        // Placed anew by its owner meanwhile (a panel that grew, a menu placed again): that is
        // where it belongs now, and the motion carries on from there.
        let cur = origin(hwnd);
        if expected.is_some_and(|x| x != cur) {
            let mut tracks = e.tracks.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(t) = tracks.get_mut(&hwnd) {
                t.rest = cur;
                to = t.place();
                t.at = Some(to);
            }
        }
        put(hwnd, to.0, to.1);
    }
    set_alpha(hwnd, step.alpha);
    if let Some(generation) = step.left {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), done_message(), WPARAM(generation as usize), LPARAM(0));
        }
    }
    if step.arrived {
        shellman_core::timing::mark("motion arrived");
    }
}

/// The window's top-left on screen, in physical pixels.
fn origin(hwnd: isize) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = unsafe { GetWindowRect(HWND(hwnd as *mut _), &mut r) };
    (r.left, r.top)
}

fn scale_of(hwnd: isize) -> f32 {
    let dpi = unsafe { GetDpiForWindow(HWND(hwnd as *mut _)) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

fn put(hwnd: isize, x: i32, y: i32) {
    let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    unsafe {
        let _ = SetWindowPos(HWND(hwnd as *mut _), None, x, y, 0, 0, flags);
    }
}

/// Sets the opacity of `hwnd` and of its glass, if it has one (and is a layered window).
fn set_alpha(hwnd: isize, a: u8) {
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut _);
    unsafe {
        if GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_LAYERED.0 == 0 {
            return;
        }
        let _ = SetLayeredWindowAttributes(h, COLORREF(0), a, LWA_ALPHA);
        let glass = GetPropW(h, w!("ShellmanGlassBackdrop"));
        if !glass.is_invalid() {
            let _ = SetLayeredWindowAttributes(HWND(glass.0), COLORREF(0), a, LWA_ALPHA);
        }
    }
}

/// Whether the window shows: visible, not minimised and not cloaked.
fn on_screen(hwnd: isize) -> bool {
    let h = HWND(hwnd as *mut _);
    let mut cloaked = 0u32;
    unsafe {
        IsWindowVisible(h).as_bool()
            && !IsIconic(h).as_bool()
            && (DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4).is_err() || cloaked == 0)
    }
}

/// The subclass id on a prepared window.
const SUBCLASS: usize = 0x6d6f_7469;

/// The message a prepared window gets when it has left: `wparam` is the motion's generation.
fn done_message() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| unsafe { RegisterWindowMessageW(w!("shellman-motion-done")) })
}

unsafe extern "system" fn motion_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _data: usize,
) -> LRESULT {
    if msg == done_message() {
        left(hwnd.0 as isize, wparam.0 as u64);
        return LRESULT(0);
    }
    if msg == WM_PAINT && !unsafe { IsWindowVisible(hwnd) }.as_bool() {
        // A hidden layered window is painted again and again for as long as it is answered with
        // `ValidateRect`, as GPUI does: invalidated once (GPUI invalidates every window on each
        // vsync), it takes thousands of WM_PAINT a second, a busy main thread in every hidden
        // panel. Hidden, there is nothing to draw: the paint ends here, properly.
        let mut ps = PAINTSTRUCT::default();
        unsafe {
            BeginPaint(hwnd, &mut ps);
            let _ = EndPaint(hwnd, &ps);
        }
        return LRESULT(0);
    }
    if msg == WM_NCDESTROY {
        engine().tracks.lock().unwrap_or_else(|e| e.into_inner()).remove(&(hwnd.0 as isize));
        let _ = unsafe { RemovePropW(hwnd, APP_PROP) };
        let _ = unsafe { RemoveWindowSubclass(hwnd, Some(motion_proc), id) };
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

/// A window has left: back in its place (still out of sight), its `then`, and full opacity again.
fn left(hwnd: isize, generation: u64) {
    let (then, back) = {
        let mut tracks = engine().tracks.lock().unwrap_or_else(|e| e.into_inner());
        let Some(t) = tracks.get_mut(&hwnd) else { return };
        if t.generation != generation || t.seg.is_some() {
            return;
        }
        let back = (t.at.is_some_and(|at| at != t.rest)).then_some(t.rest);
        t.at = Some(t.rest);
        (t.then.take(), back)
    };
    if let Some((x, y)) = back {
        put(hwnd, x, y);
    }
    if let Some(then) = then {
        then();
    }
    // Unless `then` started another motion (a close that was refused, say).
    let restore = {
        let mut tracks = engine().tracks.lock().unwrap_or_else(|e| e.into_inner());
        match tracks.get_mut(&hwnd) {
            Some(t) if t.generation == generation => {
                t.p = 1.0;
                true
            }
            _ => false,
        }
    };
    if restore {
        set_alpha(hwnd, 255);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn easing_starts_at_zero_and_ends_at_one() {
        for arriving in [true, false] {
            assert_eq!(eased(0.0, arriving), 0.0);
            assert_eq!(eased(1.0, arriving), 1.0);
            let mut last = 0.0;
            for i in 1..=20 {
                let v = eased(i as f32 / 20.0, arriving);
                assert!(v >= last, "easing goes one way");
                last = v;
            }
        }
        // Arriving is mostly done early; leaving starts gently.
        assert!(eased(0.3, true) > 0.6);
        assert!(eased(0.3, false) < 0.1);
    }

    #[test]
    fn offsets_point_where_the_window_comes_from() {
        assert_eq!(offset(PANEL, 1.5), (0.0, 21.0));
        assert_eq!(offset(FLYOUT, 2.0), (0.0, -20.0));
        assert_eq!(offset(EDGE.from(From::Left), 1.0), (-16.0, 0.0));
        assert_eq!(offset(OVERLAY, 3.0), (0.0, 0.0));
    }

    #[test]
    fn a_track_places_along_its_path() {
        let mut t = Track { rest: (100, 200), offset: (0.0, 20.0), p: 0.0, ..Default::default() };
        assert_eq!(t.place(), (100, 220));
        t.p = 0.5;
        assert_eq!(t.place(), (100, 210));
        t.p = 1.0;
        assert_eq!(t.place(), (100, 200));
    }

    #[test]
    fn a_window_placed_anew_mid_motion_belongs_there() {
        let seg = Some(Seg { p0: 1.0, p1: 0.0, start: Instant::now(), dur: Duration::from_millis(100) });
        let mut t = Track { rest: (100, 200), at: Some((100, 210)), offset: (0.0, 20.0), p: 0.5, seg, ..Default::default() };
        // Found on its path: keeps its place and path.
        t.retarget((100, 210), (0.0, 20.0));
        assert_eq!(t.rest, (100, 200));
        // Found elsewhere: placed there by its owner.
        t.retarget((500, 600), (0.0, -10.0));
        assert_eq!((t.rest, t.offset), ((500, 600), (0.0, -10.0)));
    }

    #[test]
    fn a_leave_from_nothing_is_still_a_leave() {
        let at = Instant::now();
        assert!(!Seg { p0: 0.0, p1: 0.0, start: at, dur: Duration::ZERO }.arriving());
        assert!(!Seg { p0: 0.4, p1: 0.0, start: at, dur: Duration::ZERO }.arriving());
        assert!(Seg { p0: 1.0, p1: 1.0, start: at, dur: Duration::ZERO }.arriving());
        assert!(Seg { p0: 0.0, p1: 1.0, start: at, dur: Duration::ZERO }.arriving());
    }

    #[test]
    fn durations_stay_quick() {
        for m in [MENU, PANEL, FLYOUT, EDGE, SWITCHER, OVERLAY, WINDOW, MINIMISE] {
            assert!(m.enter >= Duration::from_millis(120) && m.enter <= Duration::from_millis(220));
            assert!(m.leave >= Duration::from_millis(80) && m.leave <= m.enter);
        }
    }
}
