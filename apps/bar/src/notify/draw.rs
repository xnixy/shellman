//! Painting the notifications window: each toast on its own island (app icon, app, time and ✕
//! on top, then title, body, buttons and the reply box), and in the list a pill with
//! do-not-disturb and "Clear all", and per app a "Clear" on its newest toast. Returns
//! the islands, for the window's glass, and what was clicked.

use super::layout::{self, Parts, BUTTON_H, PAD_X, RADIUS};
use crate::geom::{pos2, vec2, Rect, Vec2};
use crate::ui::islands::{self, Isle};
use crate::ui::paint::{faded, mix, theme, with_alpha};
use crate::ui::widgets::{chip, chip_width, round_icon, soft_colors, switch, Chip, SWITCH};
use crate::ui::{Font, Sense, Ui};
use gpui::{div, App, AppContext, Entity, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Rgba, Styled};
use shellman_core::notify::Toast;
use shellman_gpui::access::{Item, Role};
use shellman_gpui::{Palette, TextField};
use shellman_ui::theme::glyph;
use std::cell::Cell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

const ICON: f32 = 16.0;
const CLOSE: f32 = 24.0;
const BUTTON_GAP: f32 = 8.0;

/// Loads an app's icon: None until it has arrived.
pub type Icons<'a> = &'a mut dyn FnMut(&Path) -> Option<Arc<gpui::Image>>;

/// One toast as placed this frame.
pub struct Card<'a> {
    pub toast: &'a Toast,
    /// Where the island is now (moved while it slides).
    pub rect: Rect,
    pub parts: Parts,
    /// 1 is fully shown; less while it slides.
    pub opacity: f32,
    /// The small line under the body: attribution, or "2 more" in the list.
    pub small: Option<String>,
    /// Its long body is showing in full.
    pub expanded: bool,
    /// In the list, on an app's newest toast when the app has more than one: how many it has
    /// (a "Clear" for all of them goes in the header).
    pub group: Option<usize>,
}

pub struct View<'a> {
    pub cards: Vec<Card<'a>>,
    /// The list's do-not-disturb pill, when the list is open.
    pub controls: Option<Rect>,
    pub dnd: bool,
    /// Do-not-disturb ends by itself: "until 15:42".
    pub dnd_until: Option<String>,
    /// There are notifications to clear.
    pub any: bool,
    /// Glass is composed under the window; if not, the islands are painted here.
    pub composed: bool,
}

/// What was clicked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    /// The toast itself.
    Open(u32),
    /// One of its buttons, by index.
    Button(u32, usize),
    /// The reply's send button (or Enter in the box).
    Send(u32),
    Dismiss(u32),
    /// Every notification of this toast's app.
    ClearApp(u32),
    /// Show more (or less) of a long body.
    Expand(u32),
    ToggleDnd,
    /// Do not disturb for an hour.
    DndHour,
    ClearAll,
    /// The reply box was clicked into: the window needs the keyboard.
    Focus,
}

pub struct Drawn {
    pub islands: Vec<Isle>,
    pub events: Vec<Event>,
    /// A reply box has the keyboard.
    pub typing: bool,
}

/// The reply boxes: one text field per toast with a reply, and the toast whose box had Enter
/// pressed in it since the last frame.
#[derive(Default)]
pub struct Replies {
    pub fields: HashMap<u32, Entity<TextField>>,
    pub entered: Rc<Cell<Option<u32>>>,
}

impl Replies {
    /// The text typed for `id`, if a box was made for it.
    pub fn text(&self, id: u32, cx: &App) -> String {
        self.fields.get(&id).map(|f| f.read(cx).text().to_owned()).unwrap_or_default()
    }
}

/// The body font, for measuring as well as drawing.
pub fn body_font() -> Font {
    Font::new(13.5)
}

/// Wrapped text heights from the window's text system, for `layout`.
pub struct Fonts<'a, 'b>(pub std::cell::RefCell<&'a mut Ui<'b>>);

impl layout::Measure for Fonts<'_, '_> {
    fn height(&self, text: &str, width: f32) -> f32 {
        self.0.borrow_mut().wrapped_height(text, body_font(), width)
    }
}

pub fn draw(ui: &mut Ui, cx: &mut App, view: &View, replies: &mut Replies, icons: Icons) -> Drawn {
    let mut out = Drawn { islands: Vec::new(), events: Vec::new(), typing: false };
    let under = ui.placeholder();
    if let Some(rect) = view.controls {
        out.islands.push(Isle::pill(rect));
        controls(ui, rect, view, &mut out.events);
    }
    for card in &view.cards {
        out.islands.push(Isle { opacity: card.opacity, ..Isle::new(card.rect, RADIUS) });
        if let Some(n) = card.group.filter(|&n| n >= 2 && !theme().high_contrast) {
            draw_stack_depth(ui, card, n);
        }
        ui.with_opacity(card.opacity, |ui| draw_card(ui, cx, card, replies, icons, &mut out));
    }
    let style = super::style();
    // As the top bar does: solid islands without glass, and enough tint under small text over
    // the clearest glass.
    ui.paint_at(under, |ui| islands::paint_under(ui, &out.islands, &style, view.composed));
    out
}

/// Stepped card lips tucked below a grouped notification (`:second-in-stack`, `:lower-in-stack`).
fn draw_stack_depth(ui: &mut Ui, card: &Card, count: usize) {
    let t = theme();
    let clip = Rect::from_min_max(pos2(card.rect.left(), card.rect.bottom()), pos2(card.rect.right(), card.rect.bottom() + 9.0));
    let layers: &[(f32, f32, u8)] = if count >= 3 {
        &[(20.0, 8.0, 120), (10.0, 4.0, 175)]
    } else {
        &[(10.0, 4.0, 175)]
    };
    ui.with_clip(clip, |ui| {
        for &(inset, drop, alpha) in layers {
            let r = card.rect.shrink2(vec2(inset, 0.0)).translate(vec2(0.0, drop));
            let fill = with_alpha(t.popup, ((alpha as f32) * card.opacity).round() as u8);
            let line = faded(t.border, card.opacity * 0.7);
            ui.fill_stroke(r, (RADIUS - 2.0).max(8.0), fill, 1.0, line);
        }
    });
}

fn draw_card(ui: &mut Ui, cx: &mut App, card: &Card, replies: &mut Replies, icons: Icons, out: &mut Drawn) {
    let c = theme();
    let t = card.toast;
    let at = |r: Rect| r.translate(card.rect.min.to_vec2());
    // The whole island opens the toast; the controls on it are added later, so they win.
    let open = ui.interact(card.rect, ("toast", t.id), Sense::Click);
    ui.speak(&open, Role::Button, || {
        let secs = SystemTime::now().duration_since(t.time).map_or(0, |d| d.as_secs());
        layout::spoken(&t.app_name, &t.title, &layout::body_text(t), &layout::ago(secs))
    });
    if open.clicked() {
        out.events.push(Event::Open(t.id));
    }

    // Header: icon, app, time, (clear the app's,) close.
    let header = at(card.parts.header);
    let mid = header.center().y;
    let icon = t.app_icon_source().and_then(|p| icons(&p));
    let icon_rect = Rect::from_center_size(pos2(header.left() + ICON / 2.0, mid), Vec2::splat(ICON));
    match icon {
        Some(image) => ui.image(icon_rect, image, 0.0),
        None => ui.glyph(icon_rect.center(), glyph::APP, 13.0, c.muted),
    }
    let close = Rect::from_center_size(pos2(header.right() - CLOSE / 2.0 + 4.0, mid), Vec2::splat(CLOSE));
    let mut right_end = close.left() - 4.0;
    if let Some(n) = card.group {
        let label = format!("Clear {n}");
        let w = chip_width(ui, &label, false, Chip::Plain).min(90.0);
        let r = Rect::from_center_size(pos2(close.left() - 4.0 - w / 2.0, mid), vec2(w, 22.0));
        let resp = chip(ui, r, ("toast clear app", t.id), &label, None, Chip::Plain);
        ui.tooltip(&resp, format!("Clear every notification from {}", t.app_name));
        if resp.clicked() {
            out.events.push(Event::ClearApp(t.id));
        }
        right_end = r.left() - 4.0;
    }
    let name_font = Font::semibold(14.0);
    let name_w = ui.text_width(&t.app_name, name_font).min((right_end - icon_rect.right() - 8.0 - 60.0).max(40.0));
    let name = Rect::from_min_max(pos2(icon_rect.right() + 8.0, header.top()), pos2(icon_rect.right() + 8.0 + name_w, header.bottom()));
    ui.text_in(name, &t.app_name, name_font, c.text, false);
    let secs = SystemTime::now().duration_since(t.time).map_or(0, |d| d.as_secs());
    let when = Rect::from_min_max(pos2(name.right() + 8.0, header.top()), pos2(right_end, header.bottom()));
    ui.text_in(when, &layout::ago(secs), Font::new(12.0), dim(), false);
    let resp = round_icon(ui, close, ("toast close", t.id), glyph::CLOSE, true, "Dismiss");
    ui.tooltip(&resp, "Dismiss");
    if resp.clicked() {
        out.events.push(Event::Dismiss(t.id));
    }

    if let Some(r) = card.parts.title {
        ui.text_in(at(r), &t.title, Font::semibold(14.0), c.text, false);
    }
    if let Some(r) = card.parts.body {
        let r = at(r);
        // Cut at whole lines, with an ellipsis, never half a line.
        let rows = if card.expanded { layout::EXPANDED_LINES } else { layout::MAX_BODY_LINES } as usize;
        let body = layout::body_text(t);
        ui.with_clip(r, |ui| ui.wrapped(r, &body, body_font(), c.muted, rows));
    }
    if let Some(r) = card.parts.small {
        let r = at(r);
        let mut text_end = r.right();
        if card.parts.overflows {
            let label = if card.expanded { "Show less" } else { "Show more" };
            let w = ui.text_width(label, Font::new(12.0)) + 4.0;
            let link = Rect::from_min_max(pos2(r.right() - w, r.top()), r.max);
            let resp = ui.interact(link, ("toast expand", t.id), Sense::Click);
            ui.speak(&resp, Role::Button, || label.to_owned());
            let color = if resp.hovered() { c.text } else { c.accent_text };
            ui.text_in(link, label, Font::new(12.0), color, true);
            if resp.clicked() {
                out.events.push(Event::Expand(t.id));
            }
            text_end = link.left() - 8.0;
        }
        if let Some(text) = &card.small {
            ui.text_in(Rect::from_min_max(r.min, pos2(text_end, r.bottom())), text, Font::new(12.0), dim(), false);
        }
    }
    if let Some(r) = card.parts.buttons {
        let r = at(r);
        let mut x = r.left();
        for (i, action) in t.actions.iter().enumerate() {
            let w = chip_width(ui, &action.label, false, Chip::Soft).min(r.right() - x);
            if w < 40.0 {
                break;
            }
            let rect = Rect::from_min_size(pos2(x, r.top()), vec2(w, BUTTON_H));
            if chip(ui, rect, ("toast button", t.id, i), &action.label, None, Chip::Soft).clicked() {
                out.events.push(Event::Button(t.id, i));
            }
            x += w + BUTTON_GAP;
        }
    }
    if let (Some(r), Some(reply)) = (card.parts.reply, &t.reply) {
        let r = at(r);
        let label = if reply.send.label.is_empty() { "Send" } else { reply.send.label.as_str() };
        let send_w = chip_width(ui, label, false, Chip::Accent).max(64.0);
        let send = Rect::from_min_size(pos2(r.right() - send_w, r.top()), vec2(send_w, r.height()));
        let field = Rect::from_min_max(r.min, pos2(send.left() - BUTTON_GAP, r.bottom()));
        // Glasshouse's text field: the faint fill inside a hairline, 12 pt round.
        let (fill, _, line) = soft_colors(&c);
        ui.fill_stroke(field, shellman_ui::theme::shape::SHELL_MENU_ROW, fill, 1.0, line);
        let placeholder = if reply.placeholder.is_empty() { "Reply…" } else { reply.placeholder.as_str() };
        let edit = replies
            .fields
            .entry(t.id)
            .or_insert_with(|| {
                cx.new(|cx| {
                    let mut f = TextField::new("", placeholder, Palette::current(), cx);
                    f.set_bare(true);
                    f
                })
            })
            .clone();
        // The box takes the pointer from the island under it (the field itself handles it).
        let inner = field.shrink2(vec2(PAD_X - 2.0, 2.0));
        let resp = ui.interact(field, ("toast reply", t.id), Sense::Click);
        let (text, focused) = {
            let f = edit.read(cx);
            (f.text().to_owned(), f.is_focused(ui.window()))
        };
        if ui.speaking() {
            ui.describe(Item::new(resp.id, field.ltwh(), Role::TextInput, format!("Reply to {}", t.app_name)).focused(focused));
        }
        if resp.pressed() {
            out.events.push(Event::Focus);
        }
        edit.update(cx, |f, _| f.set_palette(Palette::current()));
        let id = t.id;
        let entered = replies.entered.clone();
        let element = div()
            .size_full()
            .on_key_down(move |e: &KeyDownEvent, _, _| {
                if e.keystroke.key == "enter" {
                    entered.set(Some(id));
                    crate::wake::wake(crate::wake::NOTIFY);
                }
            })
            .child(edit)
            .into_any_element();
        ui.element(inner, element);
        out.typing |= focused || !text.is_empty();
        let entered = replies.entered.get() == Some(t.id);
        if entered {
            replies.entered.set(None);
        }
        let clicked = chip(ui, send, ("toast send", t.id), label, None, Chip::Accent).clicked();
        if (entered || clicked) && !text.trim().is_empty() {
            out.events.push(Event::Send(t.id));
        }
    }
}

/// "Do not disturb" (with "until 15:42" when it ends by itself, or a "1 h" chip to turn it on
/// for an hour), its switch, and "Clear all", in a pill.
fn controls(ui: &mut Ui, rect: Rect, view: &View, events: &mut Vec<Event>) {
    let c = theme();
    let mid = rect.center().y;
    let mut right = rect.right() - 8.0;
    if view.any {
        let clear_w = chip_width(ui, "Clear all", false, Chip::Soft);
        let clear = Rect::from_min_size(pos2(right - clear_w, mid - 14.0), vec2(clear_w, 28.0));
        if chip(ui, clear, "notifications clear", "Clear all", None, Chip::Soft).clicked() {
            events.push(Event::ClearAll);
        }
        right = clear.left() - 12.0;
    } else {
        right -= 8.0;
    }
    // Glasshouse's switch, the same one every settings row shows.
    let track = Rect::from_min_size(pos2(right - SWITCH.x, mid - SWITCH.y / 2.0), SWITCH);
    let resp = ui.interact(track.expand(4.0), "notifications dnd", Sense::Click);
    if ui.speaking() {
        ui.describe(Item::new(resp.id, resp.rect.ltwh(), Role::CheckBox, "Do not disturb").toggled(view.dnd));
    }
    switch(ui, track, resp.id, view.dnd, resp.hovered());
    ui.tooltip(&resp, if view.dnd { "Turn do not disturb off" } else { "Do not disturb: notifications are listed, not shown" });
    if resp.clicked() {
        events.push(Event::ToggleDnd);
    }
    let mut label_end = track.left() - 10.0;
    if !view.dnd {
        let w = chip_width(ui, "1 h", false, Chip::Plain);
        let hour = Rect::from_min_size(pos2(label_end - w, mid - 12.0), vec2(w, 24.0));
        let resp = chip(ui, hour, "notifications dnd hour", "1 h", None, Chip::Plain);
        ui.tooltip(&resp, "Do not disturb for an hour");
        if resp.clicked() {
            events.push(Event::DndHour);
        }
        label_end = hour.left() - 6.0;
    }
    let label = match &view.dnd_until {
        Some(until) if view.dnd => format!("Do not disturb · until {until}"),
        _ => "Do not disturb".to_owned(),
    };
    let r = Rect::from_min_max(pos2(rect.left() + PAD_X, rect.top()), pos2(label_end, rect.bottom()));
    ui.text_in(r, &label, Font::new(14.0), c.muted, false);
}

fn dim() -> Rgba {
    let c = theme();
    mix(c.muted, c.bg, 0.3)
}

/// Where a toast's app icon comes from: the app's entry in the Apps folder, as the dock shows it.
trait IconSource {
    fn app_icon_source(&self) -> Option<std::path::PathBuf>;
}

impl IconSource for Toast {
    fn app_icon_source(&self) -> Option<std::path::PathBuf> {
        (!self.app_id.is_empty() && !self.app_id.contains('\\'))
            .then(|| std::path::PathBuf::from(format!("shell:AppsFolder\\{}", self.app_id)))
    }
}
