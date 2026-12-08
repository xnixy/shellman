//! One widget's window on one monitor: a transparent surface of its own with the shelf windows'
//! manners (desktop level, never activated, not in Alt+Tab, steps aside for a fullscreen app).
//! Each widget has its own window, so each can be put anywhere on its monitor (arrange mode)
//! without a window growing towards the monitor's size. Its glass is attached once, when it is
//! made; it goes (glass first) when its monitor or its widget does.
//!
//! It draws when the widgets wake it (new data, the settings, the look, a fullscreen app), when
//! the pointer moves over it, and by its own timer: once a minute, or once a second while
//! something plays.

use super::paint::{self, Paint};
use super::{place, Widgets};
use crate::arrange::{self, Item};
use shellman_gpui::surface::solid_islands;
use gpui::{div, Context, Entity, IntoElement, ParentElement, Render, Styled, Subscription, Task, Window};
use shellman_gpui::access::Access;
use shellman_gpui::surface::{glass_style, GlassPanel};
use shellman_gpui::wake;
use shellman_ui::glass::Island;
use std::time::{Duration, Instant};

pub struct WidgetView {
    widgets: Entity<Widgets>,
    hwnd: isize,
    panel: Option<GlassPanel>,
    access: Access,
    /// The next frame the widget asked for by itself, and when it is due.
    tick: Option<(Instant, Task<()>)>,
    _subs: Vec<Subscription>,
}

impl WidgetView {
    pub fn new(widgets: Entity<Widgets>, hwnd: isize, kind: Item, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let panel = (hwnd != 0).then(|| {
            let panel = GlassPanel::attach(hwnd, glass_style(place::RADIUS));
            panel.set_islands_only(&[], 1.0, None);
            panel
        });
        let waker = wake::waker(cx, |_: &mut Self, cx| cx.notify());
        let access = Access::attach(hwnd, kind.label(), waker);
        let subs = vec![cx.observe(&widgets, |_, _, cx| cx.notify())];
        Self { widgets, hwnd, panel, access, tick: None, _subs: subs }
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    /// The window is about to close: its glass goes first.
    pub fn close(&mut self) {
        self.panel = None;
        self.tick = None;
    }

    /// Draw again after `after`, unless a frame is already due sooner.
    fn tick_in(&mut self, after: Duration, cx: &mut Context<Self>) {
        let due = Instant::now() + after;
        if self.tick.as_ref().is_some_and(|(at, _)| *at <= due + Duration::from_millis(50) && *at > Instant::now()) {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |v, cx| {
                v.tick = None;
                cx.notify();
            });
        });
        self.tick = Some((due, task));
    }
}

impl Render for WidgetView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let vs = window.viewport_size();
        let size = (f32::from(vs.width), f32::from(vs.height));
        let hwnd = self.hwnd;
        let out = self.widgets.update(cx, |w, _| w.frame_of(hwnd, scale));
        if out.again {
            window.request_animation_frame();
        }
        if let Some(t) = out.tick {
            self.tick_in(t, cx);
        }
        let style = glass_style(place::RADIUS);
        let islands: Vec<Island> = out.frame.iter().map(|f| Island::at(f.island.ltwh(), place::RADIUS)).collect();
        let composed = match &self.panel {
            Some(panel) => {
                panel.set_style(style);
                // Only the island shows and takes clicks; the rest lets the desktop through.
                panel.set_islands_only(&islands, scale, None);
                panel.composed()
            }
            None => false,
        };
        let mut root = div().size_full().relative().font_family(crate::ui::FONT);
        if !composed {
            root = root.children(solid_islands(&islands, &style));
        }
        let Some(f) = out.frame else {
            self.access.publish(size, scale);
            return root;
        };
        let mut d = Paint { window, access: &mut self.access, widgets: self.widgets.clone(), arranging: f.arranging, out: Vec::new() };
        match (f.kind, &f.today, &f.playing) {
            (Item::Today, Some(m), _) => paint::today(&mut d, f.island, m),
            (Item::Playing, _, Some(m)) => paint::playing(&mut d, f.island, m, f.art.clone()),
            (Item::Playing, _, None) => paint::playing_stand_in(&mut d, f.island),
            _ => {}
        }
        let mut children = d.out;
        if f.arranging {
            // A piece to drag, on top of its buttons (which do nothing now).
            let (key, kind, on_monitor, mon_scale) = (f.key.clone(), f.kind, f.on_monitor, f.scale);
            let widgets = self.widgets.clone();
            children.push(paint::arrange_cover(f.island, place::RADIUS, f.selected, move |_, window, cx| {
                arrange::start_drag(&key, kind, on_monitor, mon_scale);
                window.request_animation_frame();
                widgets.read(cx).shelf.wake();
            }));
        }
        self.access.publish(size, scale);
        root.children(children)
    }
}
