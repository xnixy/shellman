//! The snipping tool's life, in one model the windows share: the overlays (one per monitor),
//! the snip being chosen, what happens to a snip once taken (the clipboard, a file, the toast),
//! and delayed snips.
//!
//! A summon freezes the screen on the summon thread and wakes this model, which starts a
//! showing: each overlay draws its monitor's picture and uncloaks itself once drawn, and the one
//! the pointer is on takes the foreground. A snip (or Esc, or the foreground going elsewhere)
//! ends the showing: the overlays are cloaked at once and the foreground goes back to the window
//! that had it.

use crate::bitmap::Bitmap;
use crate::freeze::{Freezer, Frozen};
use crate::geom::{Rect, Screen};
use crate::overlay::Overlay;
use crate::targets::{self, Target};
use crate::toast::{Note, ToastView};
use gpui::{Context, Entity, WindowHandle};
use shellman_core::settings::snip::{Mode, SnipSettings};
use shellman_gpui::surface::{self, Backdrop, Layer, SurfaceOptions};
use shellman_gpui::wake::Waker;
use shellman_gpui::Palette;
use shellman_ui::appearance::Appearance;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow};

/// What was chosen on the overlay, in the desktop's pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Region {
    Rect(Rect),
    Window(isize),
    /// A free-form outline.
    Shape(Vec<(f32, f32)>),
}

/// A snip being chosen.
pub struct Session {
    pub frozen: Frozen,
    pub mode: Mode,
    /// Window mode: the window under the pointer.
    pub hover: Option<Target>,
    /// The screen the pointer is on now.
    pub pointer_screen: usize,
    /// The screen the toolbar is on: the pointer's when the snip began.
    pub toolbar_screen: usize,
    /// Counts showings, so each overlay notices a new one.
    pub generation: u64,
    /// One of the overlays has had the foreground.
    had_focus: bool,
}

/// One monitor's overlay window.
struct Slot {
    screen: Screen,
    hwnd: isize,
    view: Option<WindowHandle<Overlay>>,
}

/// A snip on its way out: copied, maybe saved, and its thumbnail made.
pub struct Delivered {
    pub snip: Arc<Bitmap>,
    pub note: Note,
}

pub struct Snip {
    freezer: Arc<Freezer>,
    pub settings: SnipSettings,
    look: Appearance,
    pub palette: Palette,
    slots: Vec<Slot>,
    pub session: Option<Session>,
    waker: Waker,
    generation: u64,
    /// Snips copied and saved off the UI thread, waiting for their toast.
    delivered: Arc<Mutex<Vec<Delivered>>>,
    toast: Option<(WindowHandle<ToastView>, isize)>,
    me: Option<Entity<Snip>>,
}

impl Snip {
    pub fn new(freezer: Arc<Freezer>, look: Appearance, cx: &mut Context<Self>) -> Self {
        let waker = shellman_gpui::wake::waker(cx, |this: &mut Snip, cx| this.on_wake(cx));
        Self {
            freezer,
            settings: SnipSettings::load(),
            look,
            palette: Palette::current(),
            slots: Vec::new(),
            session: None,
            waker,
            generation: 0,
            delivered: Arc::default(),
            toast: None,
            me: None,
        }
    }

    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }

    /// Opens the overlays for the monitors there are now, cloaked, so the first snip only has to
    /// show them.
    pub fn prepare(&mut self, cx: &mut Context<Self>) {
        self.me = Some(cx.entity());
        let screens: Vec<Screen> = crate::capture::screens().into_iter().map(|(s, _)| s).collect();
        self.fit_slots(&screens, cx);
    }

    /// Something happened off the UI thread: a frozen screen, or a delivered snip.
    fn on_wake(&mut self, cx: &mut Context<Self>) {
        if self.freezer.take_cancel() {
            shellman_core::timing::mark("given up: summoned again");
            if self.end(true, cx).is_none() {
                // Frozen but not yet shown: nothing to hide, only the next summon to allow.
                drop(self.freezer.take());
                self.freezer.done();
            }
        }
        if let Some(frozen) = self.freezer.take() {
            self.begin(frozen, cx);
        }
        let done: Vec<Delivered> = self.delivered.lock().map(|mut d| d.drain(..).collect()).unwrap_or_default();
        for d in done {
            self.show_toast(d, cx);
        }
    }

    /// The theme as the user has it now.
    fn restyle(&mut self) {
        let look = Appearance::load_or(self.look);
        self.look = look;
        shellman_gpui::apply_look(&look);
        self.palette = Palette::current();
    }

    /// A showing begins with the screen just frozen.
    fn begin(&mut self, frozen: Frozen, cx: &mut Context<Self>) {
        shellman_core::timing::mark("showing");
        self.settings = SnipSettings::load();
        self.restyle();
        self.hide_toast(cx);
        self.generation += 1;
        let toolbar_screen = frozen.pointer_screen();
        let hover = targets::at(&frozen.targets, frozen.pointer);
        self.fit_slots(&frozen.screens, cx);
        self.session = Some(Session {
            mode: self.settings.mode,
            hover,
            pointer_screen: toolbar_screen,
            toolbar_screen,
            generation: self.generation,
            had_focus: false,
            frozen,
        });
        cx.notify();
    }

    /// One overlay per monitor of `screens`: kept where a monitor is unchanged, else opened anew.
    fn fit_slots(&mut self, screens: &[Screen], cx: &mut Context<Self>) {
        if self.slots.len() == screens.len() && self.slots.iter().zip(screens).all(|(s, x)| s.screen == *x) {
            return;
        }
        for slot in self.slots.drain(..) {
            if let Some(view) = slot.view {
                let _ = view.update(cx, |_, window, _| window.remove_window());
            }
        }
        let Some(me) = self.me.clone() else { return };
        for (i, screen) in screens.iter().enumerate() {
            self.slots.push(Slot { screen: screen.clone(), hwnd: 0, view: None });
            let r = screen.rect;
            let opts = SurfaceOptions {
                title: "shellman snip",
                rect: [r.left, r.top, r.width(), r.height()],
                layer: Layer::Top,
                no_activate: false,
                show: false,
                backdrop: Backdrop::Opaque,
            };
            let (me_build, me_then, device) = (me.clone(), me.clone(), screen.device.clone());
            let generation = self.generation;
            surface::open_surface(
                cx,
                opts,
                move |window, cx, hwnd| {
                    if hwnd != 0 {
                        // Out of sight until a snip is shown on it.
                        shellman_ui::glass::cloak(hwnd, true);
                    }
                    Overlay::new(me_build, device, hwnd, window, cx)
                },
                move |opened, cx| {
                    let Ok(handle) = opened else { return };
                    let hwnd = handle.update(cx, |v, w, _| (v.device().to_owned(), shellman_gpui::window::win32_hwnd(w).unwrap_or(0)));
                    me_then.update(cx, |this, cx| {
                        // A newer set of monitors may have replaced this one meanwhile.
                        let Some(slot) = this.slots.get_mut(i) else { return };
                        if let Ok((device, hwnd)) = hwnd {
                            if slot.screen.device == device && this.generation >= generation {
                                slot.hwnd = hwnd;
                                slot.view = Some(handle);
                                let rect = slot.screen.rect;
                                // Opened for a snip already under way: it reveals itself once
                                // drawn, and parking it now could hide it again.
                                if this.session.is_none() {
                                    surface::later(cx, move || park(hwnd, rect));
                                }
                                cx.notify();
                                return;
                            }
                        }
                        let _ = handle.update(cx, |_, window, _| window.remove_window());
                    });
                },
            );
        }
    }

    /// The pointer is over pixel `p` of screen `index`.
    pub fn pointer(&mut self, index: usize, p: (i32, i32), cx: &mut Context<Self>) {
        let Some(s) = &mut self.session else { return };
        let hover = if s.mode == Mode::Window { targets::at(&s.frozen.targets, p) } else { None };
        if hover != s.hover || index != s.pointer_screen {
            s.hover = hover;
            s.pointer_screen = index;
            cx.notify();
        }
    }

    pub fn set_mode(&mut self, mode: Mode, cx: &mut Context<Self>) {
        let Some(s) = &mut self.session else { return };
        s.mode = mode;
        let p = s.frozen.pointer;
        s.hover = if mode == Mode::Window { targets::at(&s.frozen.targets, p) } else { None };
        cx.notify();
    }

    /// An overlay gained or lost the foreground. Lost to another program after having had it,
    /// the snip is given up (the overlays sit above everything, so nothing else could be used).
    pub fn activation(&mut self, active: bool, cx: &mut Context<Self>) {
        let Some(s) = &mut self.session else { return };
        if active {
            s.had_focus = true;
            return;
        }
        if !s.had_focus {
            return;
        }
        // Moving between overlays deactivates one before the next is active: look a moment later.
        let generation = s.generation;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(150)).await;
            let _ = this.update(cx, |this, cx| {
                if this.session.as_ref().is_some_and(|s| s.generation == generation) && !front_is_ours() {
                    shellman_core::timing::mark("given up: the foreground went elsewhere");
                    this.end(false, cx);
                }
            });
        })
        .detach();
    }

    /// Esc, or the close button.
    pub fn cancel(&mut self, cx: &mut Context<Self>) {
        shellman_core::timing::mark("cancelled");
        self.end(true, cx);
    }

    /// The showing is over: cloak the overlays now, give the foreground back (`back`), and let
    /// the next summon freeze again.
    fn end(&mut self, back: bool, cx: &mut Context<Self>) -> Option<Session> {
        let session = self.session.take()?;
        for slot in &self.slots {
            if slot.hwnd != 0 {
                shellman_ui::glass::cloak(slot.hwnd, true);
            }
        }
        let front = session.frozen.front;
        if back {
            surface::later(cx, move || {
                if let Some(f) = front {
                    unsafe {
                        let _ = SetForegroundWindow(HWND(f as *mut _));
                    }
                }
            });
        }
        if session.mode != self.settings.mode {
            self.settings.mode = session.mode;
            let s = self.settings.clone();
            std::thread::spawn(move || s.save());
        }
        self.freezer.done();
        cx.notify();
        Some(session)
    }

    /// A snip was chosen: cut it from the frozen screen, end the showing, and send it on.
    pub fn finish(&mut self, region: Region, cx: &mut Context<Self>) {
        shellman_core::timing::mark_with("snipped", || format!("{region:?}").chars().take(80).collect());
        let Some(session) = self.end(true, cx) else { return };
        let f = &session.frozen;
        let cut = match &region {
            Region::Rect(r) => f.cut(r),
            Region::Window(h) => f.window(*h),
            Region::Shape(points) => {
                let pixels: Vec<(i32, i32)> = points.iter().map(|&(x, y)| (x as i32, y as i32)).collect();
                Rect::around(&pixels).and_then(|r| f.cut(&r)).map(|(r, mut b)| {
                    let local: Vec<(f32, f32)> = points.iter().map(|&(x, y)| (x - r.left as f32, y - r.top as f32)).collect();
                    b.keep_inside(&local);
                    (r, b)
                })
            }
        };
        let Some((rect, bitmap)) = cut else { return };
        let screen = f.screens.iter().find(|s| s.rect.intersect(&rect).is_some()).cloned();
        self.deliver(bitmap, screen, cx);
    }

    /// Copies the snip, saves it when auto-save is on, makes its thumbnail; all off the UI
    /// thread, then the toast shows.
    pub fn deliver(&mut self, bitmap: Bitmap, screen: Option<Screen>, _cx: &mut Context<Self>) {
        let snip = Arc::new(bitmap);
        let settings = self.settings.clone();
        let out = self.delivered.clone();
        let waker = self.waker.clone();
        std::thread::spawn(move || {
            let copied = crate::output::copy(&snip);
            let saved = settings
                .auto_save
                .then(|| crate::output::save_new(&snip, settings.folder.as_deref(), settings.format))
                .transpose();
            let thumb = snip.thumbnail(crate::toast::THUMB_W, crate::toast::THUMB_H);
            let note = Note::new(&thumb, copied.err(), saved, screen);
            if let Ok(mut d) = out.lock() {
                d.push(Delivered { snip, note });
            }
            waker.wake();
        });
    }

    fn show_toast(&mut self, d: Delivered, cx: &mut Context<Self>) {
        let Some(me) = self.me.clone() else { return };
        let rect = crate::toast::place(d.note.screen.as_ref());
        if let Some((handle, hwnd)) = &self.toast {
            let (handle, hwnd) = (*handle, *hwnd);
            let ok = handle
                .update(cx, |t, _, cx| {
                    t.set(d.snip.clone(), d.note.clone(), cx);
                })
                .is_ok();
            if ok {
                surface::later(cx, move || crate::toast::show(hwnd, rect));
                return;
            }
        }
        let opts = SurfaceOptions { title: "shellman snip toast", rect, layer: Layer::Top, no_activate: true, show: true, backdrop: Backdrop::Transparent };
        let (snip, note) = (d.snip, d.note);
        let me_then = me.clone();
        surface::open_surface(
            cx,
            opts,
            move |window, cx, hwnd| ToastView::new(me, snip, note, hwnd, window, cx),
            move |opened, cx| {
                if let Ok(handle) = opened {
                    let hwnd = handle.update(cx, |t, _, _| t.hwnd()).unwrap_or(0);
                    me_then.update(cx, |this, _| this.toast = Some((handle, hwnd)));
                }
            },
        );
    }

    pub fn hide_toast(&mut self, cx: &mut Context<Self>) {
        if let Some((_, hwnd)) = &self.toast {
            let hwnd = *hwnd;
            surface::later(cx, move || surface::hide(hwnd));
        }
    }

    /// Opens the editor on a snip.
    pub fn edit(&mut self, snip: Arc<Bitmap>, cx: &mut Context<Self>) {
        self.hide_toast(cx);
        let Some(me) = self.me.clone() else { return };
        crate::editor::warm_fonts();
        crate::editor::open(cx, me, snip, self.palette, self.look);
    }

    /// A new snip in `ms` milliseconds (the toast's and the editor's delayed snips).
    pub fn snip_after_ms(&mut self, ms: u64, cx: &mut Context<Self>) {
        self.hide_toast(cx);
        let (freezer, waker) = (self.freezer.clone(), self.waker.clone());
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(ms));
            if freezer.freeze(shellman_core::timing::now()) {
                waker.wake();
            }
        });
    }
}

/// Whether the window in front is one of this process's.
fn front_is_ours() -> bool {
    let front = unsafe { GetForegroundWindow() };
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(front, Some(&mut pid)) };
    pid == std::process::id()
}

/// Where an overlay goes on its monitor: all of it but the bottom row of pixels. Covering a
/// monitor exactly, this Windows (26300) drew a light title strip over Task View's top on its
/// first showing (see `apps/taskview`'s `summon::show`); it also keeps the overlay off the bar's
/// full-screen check. The last row stays in the picture and in what can be snipped.
fn cover(r: Rect) -> [i32; 4] {
    [r.left, r.top, r.width(), (r.height() - 1).max(1)]
}

/// An overlay between showings: cloaked, and the size of its monitor (which a monitor of
/// another scale can change once it opens: placed twice).
fn park(hwnd: isize, r: Rect) {
    surface::place(hwnd, cover(r));
    shellman_ui::glass::cloak(hwnd, true);
    surface::show(hwnd, Layer::Top);
    surface::place(hwnd, cover(r));
}

/// An overlay has drawn the new picture: cover its monitor, above everything, and show it; the
/// toolbar's one (`front`) takes the foreground. Called out of GPUI's own updates.
pub fn reveal(hwnd: isize, r: Rect, front: bool, asked: Option<u64>) {
    use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_SHOWWINDOW};
    if hwnd == 0 {
        return;
    }
    let h = HWND(hwnd as *mut _);
    let [x, y, w, height] = cover(r);
    unsafe {
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), x, y, w, height, SWP_SHOWWINDOW | SWP_NOACTIVATE);
    }
    shellman_ui::glass::cloak(hwnd, false);
    if front {
        unsafe {
            if !SetForegroundWindow(h).as_bool() || GetForegroundWindow() != h {
                shellman_core::foreground::send_mask();
                let _ = SetForegroundWindow(h);
            }
        }
        if let Some(asked) = asked {
            shellman_core::timing::mark_with("revealed", || format!("{:.1} ms after the summon", (shellman_core::timing::now() - asked) as f64 / 10_000.0));
            shellman_core::timing::mark_presented("overlay");
        }
    }
}
