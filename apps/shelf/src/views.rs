//! One shelf window: the primary monitor's (the process's first window) or another monitor's,
//! all showing the same stacks (`app::Shelf`). The window is a transparent surface at desktop
//! level; only its islands of glass show and take clicks (`GlassPanel::set_islands_only`).
//!
//! Each window keeps what is its own: its glass, its screen reader adapter, the cards it drew,
//! its fan's easing, and the press of the pointer (a click is a press and a release on the same
//! thing; a press on a fan item that moves past the drag distance starts a drag out instead).

use crate::app::Shelf;
use crate::cards::{Cards, Placed};
use crate::draw::{self, Anim, Event, Frame};
use crate::geom::{pos2, Pos2, Rect};
use crate::{arrange, geometry, text};
use gpui::prelude::FluentBuilder;
use crate::ui::{at, centred, glyph_at, line, rgba, wash, FONT};
use shellman_gpui::surface::solid_islands;
use gpui::{
    canvas, div, px, Context, CursorStyle, DispatchPhase, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Render, Styled, Subscription, Window,
};
use shellman_core::settings::desktop::Stack;
use shellman_gpui::access::{self, Access, Item as AccessItem, Role};
use shellman_gpui::surface::{glass_style, GlassPanel};
use shellman_gpui::theme::Palette;
use shellman_gpui::wake;
use shellman_ui::theme::{colors, glyph, with_alpha};
use std::path::PathBuf;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXDRAG, SM_CYDRAG};

/// What the pointer went down on.
#[derive(Clone, Debug, PartialEq)]
enum Press {
    Stack(Stack),
    /// A fan item, by its path.
    Item(usize, PathBuf),
    /// The fan's last pill.
    Folder(Stack),
}

pub struct ShelfView {
    shelf: Entity<Shelf>,
    hwnd: isize,
    panel: Option<GlassPanel>,
    access: Access,
    cards: Cards,
    anim: Anim,
    /// What the last frame showed, for the pointer and the keyboard.
    last: Option<Frame>,
    press: Option<(Press, Pos2)>,
    root: FocusHandle,
    stack_focus: Vec<FocusHandle>,
    pill_focus: Vec<FocusHandle>,
    _subs: Vec<Subscription>,
}

impl ShelfView {
    pub fn new(shelf: Entity<Shelf>, hwnd: isize, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let panel = (hwnd != 0).then(|| {
            let panel = GlassPanel::attach(hwnd, glass_style(geometry::RADIUS));
            // Nothing shows or takes clicks until the first frame has laid the shelf out.
            panel.set_islands_only(&[], 1.0, None);
            panel
        });
        let waker = wake::waker(cx, |_: &mut Self, cx| cx.notify());
        let access = Access::attach(hwnd, shellman_core::desktop_menu::shelf_title(), waker);
        let subs = vec![cx.observe(&shelf, |_, _, cx| cx.notify()), cx.observe_window_activation(window, |_, _, cx| cx.notify())];
        let handle = |cx: &mut Context<Self>, i: usize| cx.focus_handle().tab_stop(true).tab_index(i as isize);
        let stack_focus = (0..3).map(|i| handle(cx, i)).collect();
        let pill_focus = (0..=geometry::FAN_ITEMS).map(|i| handle(cx, 10 + i)).collect();
        Self {
            shelf,
            hwnd,
            panel,
            access,
            cards: Cards::default(),
            anim: Anim::default(),
            last: None,
            press: None,
            root: cx.focus_handle(),
            stack_focus,
            pill_focus,
            _subs: subs,
        }
    }

    pub fn hwnd(&self) -> isize {
        self.hwnd
    }

    /// The window is about to close: its glass goes first.
    pub fn close(&mut self) {
        self.panel = None;
    }

    fn act(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        let (hwnd, scale) = (self.hwnd, window.scale_factor());
        let opened = self.shelf.update(cx, |s, cx| {
            s.act(event, hwnd, scale);
            s.refresh_all(cx);
            s.open.is_some() && s.fan_on == Some(hwnd)
        });
        if opened {
            window.focus(&self.root, cx);
        }
    }

    fn down(&mut self, e: &MouseDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let at = pos2(f32::from(e.position.x), f32::from(e.position.y));
        let Some(frame) = &self.last else { return };
        if frame.arranging {
            if frame.layout.shelf.contains(at) {
                let hwnd = self.hwnd;
                self.shelf.update(cx, |s, cx| s.start_shelf_drag(hwnd, cx));
            }
            return;
        }
        self.press = hit(frame, at).map(|p| (p, at));
    }

    fn moved(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((Press::Item(_, path), from)) = &self.press else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let at = pos2(f32::from(e.position.x), f32::from(e.position.y));
        let scale = window.scale_factor();
        let (dx, dy) = unsafe { (GetSystemMetrics(SM_CXDRAG), GetSystemMetrics(SM_CYDRAG)) };
        if ((at.x - from.x) * scale).abs() > dx.max(4) as f32 || ((at.y - from.y) * scale).abs() > dy.max(4) as f32 {
            let path = path.clone();
            self.press = None;
            self.act(Event::DragOut(path), window, cx);
        }
    }

    fn up(&mut self, e: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((press, _)) = self.press.take() else { return };
        let at = pos2(f32::from(e.position.x), f32::from(e.position.y));
        let Some(frame) = &self.last else { return };
        if hit(frame, at).as_ref() != Some(&press) {
            return;
        }
        self.act(event_of(press), window, cx);
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match e.keystroke.key.as_str() {
            "escape" => {
                self.shelf.update(cx, |s, cx| {
                    s.close_fan(true);
                    s.refresh_all(cx);
                });
            }
            "tab" if e.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "enter" | "space" => {
                let Some(frame) = &self.last else { return };
                let press = if let Some(i) = self.stack_focus.iter().position(|h| h.is_focused(window)) {
                    frame.stacks.get(i).map(|s| Press::Stack(s.kind))
                } else if let Some(i) = self.pill_focus.iter().position(|h| h.is_focused(window)) {
                    frame.fan.as_ref().and_then(|f| match f.items.get(i) {
                        Some(item) => Some(Press::Item(i, item.path.clone())),
                        None => (i == f.items.len()).then_some(Press::Folder(f.kind)),
                    })
                } else {
                    None
                };
                if let Some(p) = press {
                    self.act(event_of(p), window, cx);
                }
            }
            _ => {}
        }
    }
}

/// What a press on `at` lands on: a settled fan's pills first (they lie over everything), then
/// the stacks.
fn hit(frame: &Frame, at: Pos2) -> Option<Press> {
    if let Some(fan) = frame.fan.as_ref().filter(|f| f.settled()) {
        for (i, r) in fan.pills.iter().enumerate() {
            if r.contains(at) {
                return Some(match fan.items.get(i) {
                    Some(item) => Press::Item(i, item.path.clone()),
                    None => Press::Folder(fan.kind),
                });
            }
        }
    }
    frame.stacks.iter().find(|s| s.rect.contains(at)).map(|s| Press::Stack(s.kind))
}

fn event_of(press: Press) -> Event {
    match press {
        Press::Stack(k) => Event::Toggle(k),
        Press::Item(_, path) => Event::Open(path),
        Press::Folder(k) => Event::OpenFolder(k),
    }
}

/// A canvas laying `cards` on the window.
fn cards_canvas(cards: Vec<Placed>) -> impl IntoElement {
    canvas(|_, _, _| (), move |_, _, window, _| {
        for c in &cards {
            c.paint(window);
        }
    })
    .absolute()
    .size_full()
}

impl Render for ShelfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::current();
        let c = colors();
        let focused = window.is_window_active();
        let scale = window.scale_factor();
        let vs = window.viewport_size();
        let size = (f32::from(vs.width), f32::from(vs.height));
        let hwnd = self.hwnd;
        let (out, more) = self.shelf.update(cx, |s, _| s.frame(hwnd, focused, scale, size, &mut self.cards, &mut self.anim));
        if more {
            window.request_animation_frame();
        }
        self.cards.end_frame(window);
        let style = glass_style(geometry::RADIUS);
        let composed = match &self.panel {
            Some(panel) => {
                panel.set_style(style);
                // Only the islands show and take clicks; the rest of the window lets the desktop through.
                panel.set_islands_only(&out.islands, scale, out.moving);
                panel.composed()
            }
            None => false,
        };
        let mut root = div()
            .id("shelf")
            .size_full()
            .relative()
            .font_family(FONT)
            .text_color(p.text)
            .track_focus(&self.root)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down));
        if !composed {
            root = root.children(solid_islands(&out.islands, &style));
        }
        let Some(frame) = out.frame else {
            self.last = None;
            self.access.publish(size, scale);
            return root;
        };
        let hover = rgba(wash(c.row_hover));
        let listening = self.access.listening();
        // The dashed well at the top: "Drop", or "Keep" while a drag hovers.
        let d = frame.layout.drop;
        let keep = frame.keep;
        let dash = if keep { p.text } else { rgba(with_alpha(c.muted, 190)) };
        let top = d.center().y - 22.0;
        root = root.child(at(d.shrink(0.75)).rounded(px(geometry::DROP_RADIUS)).border(px(1.5)).border_dashed().border_color(dash).when(keep, |s| s.bg(hover)));
        root = root.child(glyph_at(d.center().x, top + 11.0, glyph::DOWNLOADS, 20.0, if keep { p.text } else { p.muted }));
        let (word, weight, col) = if keep { ("Keep", FontWeight::SEMIBOLD, p.text) } else { ("Drop", FontWeight::NORMAL, p.muted) };
        root = root.child(centred(d.center().x, top + 35.0, d.width(), word, 12.0, weight, col));
        if listening {
            let name = if keep { "Drop here to keep it on the shelf" } else { "Drop files here" };
            self.access.item(AccessItem::new(access::id_of("shelf drop zone"), d.ltwh(), Role::Label, name));
        }
        // The stacks: three overlapped cards of the newest items, the name and the count.
        for (n, s) in frame.stacks.iter().enumerate() {
            let back = s.rect.shrink2(crate::geom::vec2(0.0, 2.0));
            let focus = self.stack_focus[n.min(2)].clone();
            let is_focused = focus.is_focused(window);
            let mut el = at(back)
                .id(("stack", n))
                .rounded(px(geometry::STACK_RADIUS))
                .track_focus(&focus)
                .when(s.active, |e| e.bg(hover));
            if p.high_contrast && s.active {
                el = el.border(px(2.0)).border_color(rgba(c.row_selected));
            }
            if !frame.arranging {
                let hc = p.high_contrast;
                el = el.cursor_pointer().hover(move |st| if hc { st.border(px(1.0)).border_color(p.text) } else { st.bg(hover) });
            }
            if is_focused {
                root = root.child(at(back.expand(2.0)).rounded(px(geometry::STACK_RADIUS + 2.0)).border(px(2.0)).border_color(p.text));
            }
            root = root.child(el);
            let box_center = pos2(s.rect.center().x, s.rect.top() + 12.0 + geometry::CARDS / 2.0);
            if s.empty {
                root = root.child(at(Rect::from_center_size(box_center, crate::geom::vec2(44.0, 44.0))).rounded(px(12.0)).border(px(1.0)).border_color(rgba(with_alpha(c.muted, 120))));
            }
            root = root.child(cards_canvas(s.cards.clone()));
            let label_y = s.rect.top() + 12.0 + geometry::CARDS + 9.0 + 9.0;
            root = root.child(centred(s.rect.center().x, label_y, s.rect.width(), s.kind.label(), 12.0, FontWeight::SEMIBOLD, p.text));
            root = root.child(centred(s.rect.center().x, label_y + 17.0, s.rect.width(), s.line.clone(), 11.0, FontWeight::NORMAL, p.muted));
            if listening {
                // A button that opens the stack's fan: "selected" while it is open.
                let item = AccessItem::new(access::id_of(("stack", s.kind.label())), s.rect.ltwh(), Role::Button, draw::stack_spoken(s));
                self.access.item(item.selected(s.active).focused(is_focused));
            }
        }
        // The open stack's pills.
        if let Some(fan) = &frame.fan {
            let settled = fan.settled() && !frame.arranging;
            for (i, r) in fan.pills.iter().enumerate() {
                let focus = self.pill_focus[i.min(geometry::FAN_ITEMS)].clone();
                let is_focused = focus.is_focused(window);
                let radius = r.height() / 2.0;
                let mut pill = at(*r).id(("pill", i)).rounded(px(radius)).opacity(fan.t).track_focus(&focus);
                if settled {
                    let hc = p.high_contrast;
                    pill = pill.cursor_pointer().hover(move |st| if hc { st.border(px(1.0)).border_color(p.text) } else { st.bg(hover) });
                }
                if is_focused {
                    root = root.child(at(r.expand(2.0)).rounded(px(radius + 2.0)).border(px(2.0)).border_color(p.text));
                }
                let local = |x: f32| x - r.left();
                let cy = r.height() / 2.0;
                let name = match fan.items.get(i) {
                    Some(item) => {
                        let d = 44.0;
                        let x = 9.0 + d + 14.0;
                        let room = r.width() - 22.0 - x;
                        pill = pill
                            .child(cards_canvas(item.card.clone().into_iter().collect()))
                            .child(line(x, cy - 9.0, room, item.name.clone(), 14.0, FontWeight::SEMIBOLD, p.text))
                            .child(line(x, cy + 10.0, room, item.line.clone(), 12.0, FontWeight::NORMAL, p.muted));
                        text::spoken(&[&item.name, &item.line])
                    }
                    None => {
                        let x = local(r.left() + 20.0 + 18.0 + 10.0);
                        let mut words = div()
                            .absolute()
                            .left(px(x))
                            .top(px(0.0))
                            .h(px(r.height()))
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .whitespace_nowrap()
                            .child(div().text_size(px(14.0)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(fan.open_label.clone()));
                        if let Some(more) = &fan.more {
                            words = words.child(div().pt(px(2.0)).text_size(px(12.0)).text_color(p.muted).child(more.clone()));
                        }
                        pill = pill.child(glyph_at(20.0 + 9.0, cy, glyph::FOLDER, 17.0, p.text)).child(words);
                        text::spoken(&[&fan.open_label, fan.more.as_deref().unwrap_or("")])
                    }
                };
                root = root.child(pill);
                if listening {
                    let id = access::id_of(("pill", fan.kind.label(), i));
                    self.access.item(AccessItem::new(id, r.ltwh(), Role::Button, name).focused(is_focused));
                }
            }
        }
        if frame.arranging {
            // The shelf as a piece to drag: an accent ring inside its island.
            let w = arrange::ring_width(frame.selected);
            root = root.child(at(frame.layout.shelf).id("arrange shelf").rounded(px(geometry::RADIUS)).border(px(w)).border_color(p.accent).cursor(CursorStyle::OpenHand));
        }
        // The pointer's moves and releases anywhere in the window (a press may leave the pill
        // it started on before it is let go or becomes a drag).
        let view = cx.entity();
        root = root.child(
            canvas(|_, _, _| (), move |_, _, window, _| {
                let v = view.clone();
                window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        v.update(cx, |this, cx| this.moved(e, window, cx));
                    }
                });
                let v = view.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                        v.update(cx, |this, cx| this.up(e, window, cx));
                    }
                });
            })
            .absolute()
            .size_full(),
        );
        self.access.publish(size, scale);
        self.last = Some(frame);
        root
    }
}
