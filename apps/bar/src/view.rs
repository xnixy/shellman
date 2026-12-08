//! One bar window's GPUI view: it keeps the window's pointer state and memory (`ui::Memory`),
//! hears GPUI's mouse events for the whole window (also outside the drawn islands, and while a
//! button holds the mouse), and draws by asking the shell for its part of the frame.

use crate::app::Shell;
use crate::geom::{pos2, Pos2};
use crate::ui::{self, Button, Memory, Ui};
use gpui::{
    canvas, div, App, Context, DispatchPhase, InteractiveElement, IntoElement, MouseDownEvent, MouseExitEvent,
    MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, ScrollDelta, ScrollWheelEvent, Styled,
    WeakEntity, Window,
};
use shellman_gpui::access::Access;
use std::time::{Duration, Instant};

/// What a window shows.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// A monitor's top bar (by device name).
    Top(String),
    Dock(String),
    /// A dock's preview panel.
    Preview(String),
    Notify,
    Calendar,
}

pub struct SurfaceView {
    shell: WeakEntity<Shell>,
    key: Key,
    hwnd: isize,
    mem: Memory,
    /// When a frame asked to be drawn again.
    due: Option<Instant>,
}

/// One wheel line in points: a notch (three lines) is 50 points, as the bar's scrolling expects.
const LINE: f32 = 50.0 / 3.0;

fn at(p: Point<Pixels>) -> Pos2 {
    pos2(f32::from(p.x), f32::from(p.y))
}

impl SurfaceView {
    pub fn new(shell: WeakEntity<Shell>, key: Key, hwnd: isize, title: &str, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut mem = Memory::default();
        if hwnd != 0 {
            let waker = shellman_gpui::wake::waker(cx, |_, cx| cx.notify());
            mem.access = Some(Access::attach(hwnd, title, waker));
        }
        Self { shell, key, hwnd, mem, due: None }
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    /// Draw again in `after` (the earliest ask wins).
    fn schedule(&mut self, after: Duration, cx: &mut Context<Self>) {
        let at = Instant::now() + after;
        if self.due.is_some_and(|d| d <= at && d > Instant::now()) {
            return;
        }
        self.due = Some(at);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |v, cx| {
                if v.due.is_some_and(|d| d <= Instant::now()) {
                    v.due = None;
                }
                cx.notify();
            });
        })
        .detach();
    }
}

/// Pass a mouse event to the view and draw it again.
fn input(view: &WeakEntity<SurfaceView>, cx: &mut App, f: impl FnOnce(&mut ui::Input)) {
    let _ = view.update(cx, |v, cx| {
        f(&mut v.mem.input);
        cx.notify();
    });
}

impl Render for SurfaceView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let key = self.key.clone();
        let mut ui = Ui::begin(window, &mut self.mem);
        if let Some(shell) = self.shell.upgrade() {
            shell.update(cx, |shell, cx| shell.frame(&key, &mut ui, cx));
        }
        let done = ui.finish();
        crate::app::run_soon(cx);
        if done.animate {
            window.request_animation_frame();
        }
        if let Some(after) = done.after {
            self.schedule(after, cx);
        }
        let view = cx.entity().downgrade();
        div()
            .id("surface")
            .size_full()
            .relative()
            .font_family(ui::paint::TEXT_FAMILY)
            .children(ui::paint::elements(done.ops, Pos2::ZERO))
            .child(
                canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let v = view.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                input(&v, cx, |i| i.moved(at(e.position)));
                            }
                        });
                        let v = view.clone();
                        window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                            if let (DispatchPhase::Bubble, Some(b)) = (phase, Button::of(e.button)) {
                                input(&v, cx, |i| i.press(b, at(e.position), e.click_count));
                            }
                        });
                        let v = view.clone();
                        window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                            if let (DispatchPhase::Bubble, Some(b)) = (phase, Button::of(e.button)) {
                                input(&v, cx, |i| i.release(b, at(e.position), e.click_count));
                            }
                        });
                        let v = view.clone();
                        window.on_mouse_event(move |e: &ScrollWheelEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                let dy = match e.delta {
                                    ScrollDelta::Lines(l) => l.y * LINE,
                                    ScrollDelta::Pixels(p) => f32::from(p.y),
                                };
                                input(&v, cx, |i| {
                                    i.moved(at(e.position));
                                    i.scroll(dy);
                                });
                            }
                        });
                        let v = view.clone();
                        window.on_mouse_event(move |_: &MouseExitEvent, phase, _, cx| {
                            if phase == DispatchPhase::Bubble {
                                input(&v, cx, |i| i.left());
                            }
                        });
                    },
                )
                .absolute()
                .left_0()
                .top_0()
                .size_full(),
            )
    }
}
