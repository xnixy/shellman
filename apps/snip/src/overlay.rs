//! One monitor's overlay: its frozen picture, dimmed except for what is being chosen, the
//! toolbar (on the monitor the pointer was on), and the pointer and keys that choose a snip.
//!
//! Each monitor has its own window, so each draws at its own scale. The windows stay open (and
//! cloaked) between snips, the size of their monitors, so a summon only hands them a picture
//! and uncloaks each once it has drawn it.

use crate::app::{Region, Snip};
use crate::geom::{Rect, Screen};
use crate::targets;
use crate::toolbar::{self, Button};
use gpui::{
    canvas, div, img, point, px, App, Context, CursorStyle, Entity, FocusHandle, FontWeight, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder,
    Render, RenderImage, Rgba, Styled, Subscription, Window,
};
use shellman_core::settings::snip::Mode;
use shellman_gpui::access::{self, Access, Item, Role};
use shellman_gpui::Palette;
use std::sync::Arc;

/// How dark the frozen picture is outside the snip.
const DIM: Rgba = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.45 };
/// A free-form drag shorter than this (pixels around its bounds) is a click, not a shape.
const MIN_SHAPE: i32 = 4;

pub struct Overlay {
    snip: Entity<Snip>,
    device: String,
    hwnd: isize,
    focus: FocusHandle,
    access: Access,
    /// The showing last drawn (the session's generation), to notice a new one.
    shown: Option<u64>,
    /// The picture handed to GPUI, dropped from its atlas when the showing ends.
    drawn: Option<Arc<RenderImage>>,
    drag: Option<Drag>,
    /// The toolbar button the keyboard is on.
    key_focus: Option<usize>,
    _subs: Vec<Subscription>,
}

/// A press being dragged, in this overlay's points.
struct Drag {
    start: (f32, f32),
    now: (f32, f32),
    /// Free-form: every point the pointer passed.
    path: Vec<(f32, f32)>,
}

/// What this overlay shows, read from the session at each render.
struct Scene {
    index: usize,
    screen: Screen,
    image: Arc<RenderImage>,
    mode: Mode,
    hover: Option<Rect>,
    toolbar_here: bool,
    generation: u64,
}

impl Overlay {
    pub fn new(snip: Entity<Snip>, device: String, hwnd: isize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let waker = shellman_gpui::wake::waker(cx, |_, cx| cx.notify());
        let subs = vec![
            cx.observe(&snip, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, cx| {
                let active = window.is_window_active();
                this.snip.update(cx, |s, cx| s.activation(active, cx));
            }),
        ];
        Self {
            snip,
            device,
            hwnd,
            focus: cx.focus_handle(),
            access: Access::attach(hwnd, "Snip", waker),
            shown: None,
            drawn: None,
            drag: None,
            key_focus: None,
            _subs: subs,
        }
    }

    pub fn device(&self) -> &str {
        &self.device
    }

    fn scene(&self, cx: &App) -> Option<Scene> {
        let snip = self.snip.read(cx);
        let s = snip.session.as_ref()?;
        let index = s.frozen.screens.iter().position(|x| x.device == self.device)?;
        let screen = s.frozen.screens[index].clone();
        let hover = match s.mode {
            Mode::Window => s.hover.map(|t| t.rect),
            Mode::FullScreen => s.frozen.screens.get(s.pointer_screen).map(|x| x.rect),
            _ => None,
        };
        Some(Scene {
            index,
            image: s.frozen.images[index].clone(),
            mode: s.mode,
            hover,
            toolbar_here: s.toolbar_screen == index,
            generation: s.generation,
            screen,
        })
    }

    fn down(&mut self, p: (f32, f32), cx: &mut Context<Self>) {
        let Some(scene) = self.scene(cx) else { return };
        let width = scene.screen.size_points().0;
        if scene.toolbar_here && toolbar::on_pill(width, p) {
            if let Some(b) = toolbar::button_at(width, p) {
                self.press(b, cx);
            }
            return;
        }
        match scene.mode {
            Mode::Rectangle | Mode::FreeForm => {
                self.drag = Some(Drag { start: p, now: p, path: vec![p] });
                cx.notify();
            }
            Mode::Window => {
                let px = scene.screen.pixel(p.0, p.1);
                let target = self.snip.read(cx).session.as_ref().and_then(|s| targets::at(&s.frozen.targets, px));
                if let Some(t) = target {
                    self.snip.update(cx, |s, cx| s.finish(Region::Window(t.hwnd), cx));
                }
            }
            Mode::FullScreen => {
                let rect = scene.screen.rect;
                self.snip.update(cx, |s, cx| s.finish(Region::Rect(rect), cx));
            }
        }
    }

    fn moved(&mut self, p: (f32, f32), cx: &mut Context<Self>) {
        let Some(scene) = self.scene(cx) else { return };
        if let Some(d) = &mut self.drag {
            d.now = p;
            if scene.mode == Mode::FreeForm && d.path.last().is_none_or(|l| (l.0 - p.0).abs() + (l.1 - p.1).abs() >= 1.0) {
                d.path.push(p);
            }
            cx.notify();
            return;
        }
        let px = scene.screen.pixel(p.0, p.1);
        let index = scene.index;
        self.snip.update(cx, |s, cx| s.pointer(index, px, cx));
    }

    fn up(&mut self, p: (f32, f32), cx: &mut Context<Self>) {
        let Some(mut d) = self.drag.take() else { return };
        d.now = p;
        cx.notify();
        let Some(scene) = self.scene(cx) else { return };
        let s = &scene.screen;
        let region = match scene.mode {
            Mode::Rectangle => {
                let r = Rect::spanning(s.pixel(d.start.0, d.start.1), s.pixel(p.0, p.1));
                (r.width() >= 2 && r.height() >= 2).then_some(Region::Rect(r))
            }
            Mode::FreeForm => {
                d.path.push(p);
                // In the desktop's pixels, kept on this monitor.
                let shape: Vec<(f32, f32)> = d
                    .path
                    .iter()
                    .map(|&(x, y)| {
                        let (w, h) = s.size_points();
                        (s.rect.left as f32 + x.clamp(0.0, w) * s.scale, s.rect.top as f32 + y.clamp(0.0, h) * s.scale)
                    })
                    .collect();
                let pixels: Vec<(i32, i32)> = shape.iter().map(|&(x, y)| (x as i32, y as i32)).collect();
                Rect::around(&pixels)
                    .filter(|r| r.width() >= MIN_SHAPE && r.height() >= MIN_SHAPE)
                    .map(|_| Region::Shape(shape))
            }
            _ => None,
        };
        if let Some(region) = region {
            self.snip.update(cx, |s, cx| s.finish(region, cx));
        }
    }

    /// A toolbar button, clicked or pressed from the keyboard.
    fn press(&mut self, b: Button, cx: &mut Context<Self>) {
        match b {
            Button::Mode(m) => self.snip.update(cx, |s, cx| s.set_mode(m, cx)),
            Button::Close => self.snip.update(cx, |s, cx| s.cancel(cx)),
        }
    }

    fn key(&mut self, e: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let Some(scene) = self.scene(cx) else { return };
        let m = e.keystroke.modifiers;
        if m.control || m.alt || m.platform {
            return;
        }
        let key = e.keystroke.key.as_str();
        match key {
            "escape" => self.snip.update(cx, |s, cx| s.cancel(cx)),
            "tab" => {
                let n = Button::ALL.len();
                self.key_focus = Some(match (self.key_focus, m.shift) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                });
                cx.notify();
            }
            "left" | "right" => {
                let mode = toolbar::step(scene.mode, key == "left");
                self.key_focus = Button::ALL.iter().position(|b| *b == Button::Mode(mode));
                self.snip.update(cx, |s, cx| s.set_mode(mode, cx));
            }
            "1" | "2" | "3" | "4" => {
                let mode = Mode::ALL[key.parse::<usize>().unwrap_or(1) - 1];
                self.snip.update(cx, |s, cx| s.set_mode(mode, cx));
            }
            "space" | "enter" if self.key_focus.is_some() => {
                let b = Button::ALL[self.key_focus.unwrap_or(0)];
                self.press(b, cx);
            }
            "enter" => {
                let region = self.snip.read(cx).session.as_ref().and_then(|s| match s.mode {
                    Mode::Window => s.frozen.front.filter(|f| s.frozen.targets.iter().any(|t| t.hwnd == *f)).map(Region::Window),
                    Mode::FullScreen => s.frozen.screens.get(s.pointer_screen).map(|x| Region::Rect(x.rect)),
                    _ => None,
                });
                if let Some(r) = region {
                    self.snip.update(cx, |s, cx| s.finish(r, cx));
                }
            }
            _ => {}
        }
    }

    /// A new showing (or its end): focus, and once this frame is drawn, uncloak; or let the
    /// picture go.
    fn follow_showing(&mut self, scene: Option<&Scene>, window: &mut Window, cx: &mut Context<Self>) {
        let generation = scene.map(|s| s.generation);
        if generation == self.shown {
            return;
        }
        self.shown = generation;
        self.drag = None;
        self.key_focus = None;
        if let Some(old) = self.drawn.take() {
            if scene.is_none_or(|s| !Arc::ptr_eq(&s.image, &old)) {
                let _ = window.drop_image(old);
            }
        }
        let Some(scene) = scene else { return };
        self.drawn = Some(scene.image.clone());
        window.focus(&self.focus, cx);
        let (hwnd, rect, front) = (self.hwnd, scene.screen.rect, scene.toolbar_here);
        let snip = self.snip.clone();
        window.on_next_frame(move |_, cx| {
            let asked = snip.read(cx).session.as_ref().map(|s| s.frozen.asked);
            shellman_gpui::surface::later(cx, move || crate::app::reveal(hwnd, rect, front, asked));
        });
    }
}

impl Render for Overlay {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scene = self.scene(cx);
        self.follow_showing(scene.as_ref(), window, cx);
        let palette = self.snip.read(cx).palette;
        let root = div().id("snip-overlay").size_full().relative().track_focus(&self.focus);
        let Some(scene) = scene else {
            self.access.publish((0.0, 0.0), window.scale_factor());
            return root;
        };
        let (w, h) = scene.screen.size_points();
        let mut root = root
            .cursor(CursorStyle::Crosshair)
            .on_key_down(cx.listener(Self::key))
            .child(img(scene.image.clone()).absolute().left_0().top_0().w(px(w)).h(px(h)));

        // What stays bright: the drag's rectangle, the window or screen under the pointer.
        let bright: Option<[f32; 4]> = match (&self.drag, scene.mode) {
            (Some(d), Mode::Rectangle) => {
                let s = &scene.screen;
                let r = Rect::spanning(s.pixel(d.start.0, d.start.1), s.pixel(d.now.0, d.now.1));
                s.points(&r)
            }
            (None, Mode::Window | Mode::FullScreen) => scene.hover.and_then(|r| scene.screen.points(&r)),
            _ => None,
        };
        root = root.children(dim_around(bright, w, h));
        if let Some([l, t, bw, bh]) = bright {
            root = root.child(div().absolute().left(px(l)).top(px(t)).w(px(bw)).h(px(bh)).border_2().border_color(palette.accent));
            if let (Some(d), Mode::Rectangle) = (&self.drag, scene.mode) {
                let s = &scene.screen;
                let r = Rect::spanning(s.pixel(d.start.0, d.start.1), s.pixel(d.now.0, d.now.1));
                root = root.child(size_label(r, [l, t, bw, bh], h, &palette));
            }
        }
        if let (Some(d), Mode::FreeForm) = (&self.drag, scene.mode) {
            let path = d.path.clone();
            let colour = palette.accent;
            root = root.child(canvas(|_, _, _| {}, move |_, _, window, _| {
                if path.len() < 2 {
                    return;
                }
                let mut b = PathBuilder::stroke(px(2.0));
                b.move_to(point(px(path[0].0), px(path[0].1)));
                for &(x, y) in &path[1..] {
                    b.line_to(point(px(x), px(y)));
                }
                if let Ok(p) = b.build() {
                    window.paint_path(p, colour);
                }
            }).absolute().size_full());
        }
        // The pointer and its drags, wherever they go (a drag may leave the window).
        let me = cx.entity();
        root = root.child(
            canvas(|_, _, _| {}, move |_, _, window, _| {
                let at = |p: gpui::Point<gpui::Pixels>| (f32::from(p.x), f32::from(p.y));
                let m = me.clone();
                window.on_mouse_event(move |e: &MouseDownEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble && e.button == MouseButton::Left {
                        m.update(cx, |this, cx| this.down(at(e.position), cx));
                    }
                });
                let m = me.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble {
                        m.update(cx, |this, cx| this.moved(at(e.position), cx));
                    }
                });
                let m = me.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == gpui::DispatchPhase::Bubble && e.button == MouseButton::Left {
                        m.update(cx, |this, cx| this.up(at(e.position), cx));
                    }
                });
            })
            .absolute()
            .size_full(),
        );
        if scene.toolbar_here {
            root = root.children(self.toolbar(&scene, w, &palette));
        }
        self.publish(&scene, w, h, window);
        root
    }
}

impl Overlay {
    /// The pill and the hint under it.
    fn toolbar(&self, scene: &Scene, width: f32, p: &Palette) -> Vec<gpui::AnyElement> {
        let [l, t, pw, ph] = toolbar::pill(width);
        let pill = div()
            .absolute()
            .left(px(l))
            .top(px(t))
            .w(px(pw))
            .h(px(ph))
            .rounded(px(ph / 2.0))
            .bg(p.popup)
            .border_1()
            .border_color(p.border_strong)
            .shadow_lg();
        let divider_x = toolbar::buttons(width)[3][0] + toolbar::BUTTON + (toolbar::DIVIDER + toolbar::GAP) / 2.0 - 0.5;
        let mut out = vec![
            pill.into_any_element(),
            div().absolute().left(px(divider_x)).top(px(t + 14.0)).w(px(1.0)).h(px(ph - 28.0)).bg(p.border).into_any_element(),
        ];
        for (i, (b, [x, y, bw, bh])) in Button::ALL.iter().zip(toolbar::buttons(width)).enumerate() {
            let chosen = matches!(b, Button::Mode(m) if *m == scene.mode);
            let hover = shellman_gpui::theme::field(p, true);
            let mut el = div()
                .id(("snip-tool", i))
                .absolute()
                .left(px(x))
                .top(px(y))
                .w(px(bw))
                .h(px(bh))
                .rounded(px(bh / 2.0))
                .flex()
                .items_center()
                .justify_center()
                .cursor(CursorStyle::PointingHand)
                .font_family("Segoe Fluent Icons")
                .text_size(px(16.0))
                .child(b.glyph().to_string());
            el = if chosen {
                el.bg(p.accent).text_color(p.on_accent)
            } else {
                el.text_color(p.text).hover(move |s| s.bg(hover))
            };
            if self.key_focus == Some(i) {
                el = el.border_2().border_color(p.accent_text);
            }
            out.push(el.into_any_element());
        }
        let text = toolbar::hint_text(scene.mode);
        // Segoe UI at 12 is about 6.2 points a character.
        let [hl, ht, hw, hh] = toolbar::hint(width, text.len() as f32 * 6.2);
        out.push(
            div()
                .absolute()
                .left(px(hl))
                .top(px(ht))
                .w(px(hw))
                .h(px(hh))
                .rounded(px(hh / 2.0))
                .bg(p.popup)
                .border_1()
                .border_color(p.border)
                .flex()
                .items_center()
                .justify_center()
                .font_family("Segoe UI")
                .text_size(px(12.0))
                .text_color(p.subtext)
                .child(text)
                .into_any_element(),
        );
        out
    }

    /// What a screen reader is told: the frozen screen and the toolbar.
    fn publish(&mut self, scene: &Scene, w: f32, h: f32, window: &Window) {
        if self.access.listening() {
            let what = format!("Frozen screen {}. {}", scene.index + 1, toolbar::hint_text(scene.mode));
            self.access.item(Item::new(access::id_of("snip-screen"), [0.0, 0.0, w, h], Role::Image, what));
            if scene.toolbar_here {
                for (i, (b, r)) in Button::ALL.iter().zip(toolbar::buttons(w)).enumerate() {
                    let item = match b {
                        Button::Mode(m) => Item::new(access::id_of(("snip-tool", i)), r, Role::RadioButton, b.name()).selected(*m == scene.mode),
                        Button::Close => Item::new(access::id_of(("snip-tool", i)), r, Role::Button, b.name()),
                    };
                    self.access.item(item.focused(self.key_focus == Some(i)));
                }
            }
        }
        self.access.publish((w, h), window.scale_factor());
    }
}

/// The dimming: everything when nothing is chosen, else four bands around what is.
fn dim_around(bright: Option<[f32; 4]>, w: f32, h: f32) -> Vec<gpui::AnyElement> {
    let band = |l: f32, t: f32, bw: f32, bh: f32| div().absolute().left(px(l)).top(px(t)).w(px(bw.max(0.0))).h(px(bh.max(0.0))).bg(DIM).into_any_element();
    match bright {
        None => vec![band(0.0, 0.0, w, h)],
        Some([l, t, bw, bh]) => vec![
            band(0.0, 0.0, w, t),
            band(0.0, t + bh, w, h - t - bh),
            band(0.0, t, l, bh),
            band(l + bw, t, w - l - bw, bh),
        ],
    }
}

/// The size of the drag in pixels, under its rectangle (above it near the bottom of the screen).
fn size_label(r: Rect, [l, t, _, bh]: [f32; 4], screen_h: f32, p: &Palette) -> gpui::AnyElement {
    let below = t + bh + 6.0;
    let top = if below + 22.0 > screen_h { (t - 28.0).max(0.0) } else { below };
    div()
        .absolute()
        .left(px(l))
        .top(px(top))
        .h(px(22.0))
        .px(px(8.0))
        .rounded(px(11.0))
        .bg(p.popup)
        .flex()
        .items_center()
        .font_family("Segoe UI")
        .text_size(px(11.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(p.text)
        .child(format!("{} × {}", r.width(), r.height()))
        .into_any_element()
}
