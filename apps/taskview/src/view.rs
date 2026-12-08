//! Drawing Task View and reading the mouse: the header island, then one tile per window (its icon,
//! title and close button over its preview). Live previews are painted by the compositor on top
//! of the preview frames; where a window has none (minimized), its icon shows on a plate.
//!
//! Every tile and button is described to screen readers (`Access`), with the keyboard focus
//! (`Focus`) marked by a ring outside it. The selection is the focused tile.

use crate::app::TaskView;
use crate::layout::{pos2, vec2, Layout, Rect, Tile, Vec2};
use gpui::{
    div, img, px, AnyElement, AnyView, App, AppContext, ClickEvent, Context, Div, FontWeight, InteractiveElement,
    IntoElement, MouseButton, MouseUpEvent, ParentElement, Render, Rgba, SharedString, StatefulInteractiveElement,
    Styled, Window,
};
use shellman_core::winlist::AppWindow;
use shellman_gpui::access::{id_of, Access, Item, Role};
use shellman_gpui::icons::GpuiIcons;
use shellman_gpui::Palette;
use shellman_ui::theme::glyph;
use std::sync::Arc;

/// Cards and panels, as in every Glasshouse window.
pub const TILE_RADIUS: f32 = 12.0;
/// The plate behind a minimized window's icon, in its preview frame.
const PLATE_RADIUS: f32 = 6.0;
/// Buttons (the tiles' close buttons, the header's).
const BUTTON_RADIUS: f32 = 8.0;
const BIG_ICON: f32 = 56.0;
const ICON_FONT: &str = "Segoe Fluent Icons";

/// Where the keyboard is: a tile, its close button, or the header's button. Keyed by window, so
/// it stays on the same window when the list changes under it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Leave,
    Tile(isize),
    Close(isize),
}

pub struct View<'a> {
    pub windows: &'a [AppWindow],
    /// Each window's app, for its spoken name.
    pub apps: &'a [String],
    pub layout: &'a Layout,
    pub sel: usize,
    pub focus: Option<Focus>,
    /// The tile under the pointer.
    pub hover: Option<isize>,
    /// Which tiles have a live preview over them.
    pub live: &'a [bool],
    /// Windows left out for want of room.
    pub more: usize,
    /// The overlay's size in points.
    pub screen: Vec2,
    /// The accent, for shellman's own app icons.
    pub accent: [u8; 3],
}

/// What the mouse (or Enter and Space on the focused item) asked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Switch to this window.
    Pick(usize),
    /// Close this window (its close button, or a middle click on its tile).
    Close(usize),
    /// Leave Task View (a click beside the tiles, or its own close button).
    Dismiss,
}

/// The window's name as a screen reader says it.
pub fn spoken(window: &AppWindow, app: &str) -> String {
    let title = if window.title.trim().is_empty() { app } else { window.title.as_str() };
    let mut name = if app.is_empty() || app == title { title.to_owned() } else { format!("{title}, {app}") };
    if window.minimized {
        name.push_str(", minimized");
    }
    name
}

/// The header's count: how many windows show, and of how many when some were left out.
pub fn count(shown: usize, more: usize) -> String {
    match (shown, more) {
        (0, _) => String::new(),
        (1, 0) => "1 window".to_owned(),
        (n, 0) => format!("{n} windows"),
        (n, more) => format!("{n} of {} windows", n + more),
    }
}

/// Tab's order: the header's button, then each tile and its close button.
pub fn tab_order(windows: &[AppWindow]) -> Vec<Focus> {
    std::iter::once(Focus::Leave)
        .chain(windows.iter().flat_map(|w| [Focus::Tile(w.hwnd), Focus::Close(w.hwnd)]))
        .collect()
}

/// Where Tab (or Shift+Tab, `back`) moves the focus from `from`, wrapping round.
pub fn next_focus(order: &[Focus], from: Option<Focus>, back: bool) -> Option<Focus> {
    let n = order.len();
    if n == 0 {
        return None;
    }
    let i = match from.and_then(|f| order.iter().position(|&o| o == f)) {
        Some(i) if back => (i + n - 1) % n,
        Some(i) => (i + 1) % n,
        None if back => n - 1,
        None => 0,
    };
    Some(order[i])
}

/// `top` laid over `bottom`, as one colour.
pub fn over(top: Rgba, bottom: Rgba) -> Rgba {
    let a = top.a + bottom.a * (1.0 - top.a);
    if a <= 0.0 {
        return Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.0 };
    }
    let mix = |t: f32, b: f32| (t * top.a + b * bottom.a * (1.0 - top.a)) / a;
    Rgba { r: mix(top.r, bottom.r), g: mix(top.g, bottom.g), b: mix(top.b, bottom.b), a }
}

/// A div placed at `r`, in points of its parent.
fn at(r: Rect) -> Div {
    div().absolute().left(px(r.left())).top(px(r.top())).w(px(r.width())).h(px(r.height()))
}

fn bounds(r: Rect) -> [f32; 4] {
    [r.left(), r.top(), r.width(), r.height()]
}

/// The keyboard focus: a 2-point ring 2 points outside `r`.
fn focus_ring(r: Rect, radius: f32, p: &Palette) -> Div {
    at(r.expand(4.0)).rounded(px(radius + 4.0)).border_2().border_color(p.text)
}

/// Everything drawn over the page, and each item described to `access`. An app icon still loading
/// is drawn when the icon cache wakes the view.
pub fn draw(v: &View, p: &Palette, icons: &mut GpuiIcons, access: &mut Access, cx: &mut Context<TaskView>) -> Vec<AnyElement> {
    let mut out = vec![header(v, p, access, cx)];
    if v.windows.is_empty() {
        let mid = pos2(v.screen.x / 2.0, v.screen.y / 2.0);
        out.push(
            at(Rect::from_center_size(pos2(mid.x, mid.y - 20.0), vec2(60.0, 50.0)))
                .flex()
                .items_center()
                .justify_center()
                .font_family(ICON_FONT)
                .text_size(px(34.))
                .text_color(p.muted)
                .child(glyph::APP.to_string())
                .into_any_element(),
        );
        let line = Rect::from_center_size(pos2(mid.x, mid.y + 18.0), vec2(320.0, 22.0));
        out.push(
            at(line)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(14.))
                .text_color(p.muted)
                .child("No windows are open")
                .into_any_element(),
        );
        access.item(Item::new(id_of("taskview empty"), bounds(line), Role::Label, "No windows are open"));
        return out;
    }
    for (i, (window, tile)) in v.windows.iter().zip(&v.layout.tiles).enumerate() {
        let app = v.apps.get(i).map(String::as_str).unwrap_or("");
        let live = v.live.get(i).copied().unwrap_or(false);
        let source = window.icon_source();
        let icon = source.as_deref().and_then(|s| icons.get_exe(s, true, v.accent));
        out.extend(draw_tile(v, i, window, app, tile, live, icon, p, access, cx));
    }
    out
}

/// The header island: "Task View", how many windows, and a button to leave.
fn header(v: &View, p: &Palette, access: &mut Access, cx: &mut Context<TaskView>) -> AnyElement {
    let r = v.layout.header;
    let count = count(v.windows.len(), v.more);
    let name_at = Rect::from_min_size(pos2(r.left() + 20.0, r.top()), vec2(90.0, r.height()));
    access.item(Item::new(id_of("taskview title"), bounds(name_at), Role::Label, "Task View"));
    if !count.is_empty() {
        let at = Rect::from_min_size(pos2(name_at.right() + 12.0, r.top()), vec2(140.0, r.height()));
        access.item(Item::new(id_of("taskview count"), bounds(at), Role::Label, count.clone()));
    }
    let close = Rect::from_center_size(pos2(r.right() - 8.0 - 15.0, r.center().y), vec2(30.0, 30.0));
    let focused = v.focus == Some(Focus::Leave);
    access.item(Item::new(id_of("taskview leave"), bounds(close), Role::Button, "Close Task View").focused(focused));
    // Not clickable itself: a click on the header, beside its button, leaves as one beside the
    // tiles does.
    let mut row = div().flex().items_center().gap(px(12.)).pl(px(20.)).h_full().child(
        div().text_size(px(17.)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child("Task View"),
    );
    if !count.is_empty() {
        row = row.child(div().text_size(px(13.)).text_color(p.muted).child(count));
    }
    let leave = button("taskview-leave", close.relative_to(r.min), false, p)
        .tooltip(tip("Close Task View (Esc)", *p))
        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.act(Action::Dismiss, cx);
        }));
    let mut el = island(at(r), p, false, false).child(row).child(leave);
    if focused {
        el = el.child(focus_ring(close.relative_to(r.min), BUTTON_RADIUS, p));
    }
    el.into_any_element()
}

/// A tile, and its focus ring when it or its close button has the keyboard.
#[allow(clippy::too_many_arguments)]
fn draw_tile(
    v: &View,
    i: usize,
    window: &AppWindow,
    app: &str,
    tile: &Tile,
    live: bool,
    icon: Option<Arc<gpui::Image>>,
    p: &Palette,
    access: &mut Access,
    cx: &mut Context<TaskView>,
) -> Vec<AnyElement> {
    let hwnd = window.hwnd;
    let selected = i == v.sel;
    let focus_tile = v.focus == Some(Focus::Tile(hwnd));
    let focus_close = v.focus == Some(Focus::Close(hwnd));
    let title = if window.title.trim().is_empty() { app } else { window.title.as_str() };
    let close_name = format!("Close {title}");
    access.item(Item::new(id_of(("taskview tile", hwnd)), bounds(tile.outer), Role::ListItem, spoken(window, app)).selected(selected).focused(focus_tile));
    access.item(Item::new(id_of(("taskview close", hwnd)), bounds(tile.close), Role::Button, close_name).focused(focus_close));

    let local = |r: Rect| r.relative_to(tile.outer.min);
    let mut el = island(at(tile.outer), p, selected, v.hover == Some(hwnd))
        .id(("taskview-tile", hwnd as u64))
        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
            this.hovered(hwnd, *hovered, cx);
        }))
        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            this.act(Action::Pick(i), cx);
        }))
        .on_mouse_up(
            MouseButton::Middle,
            cx.listener(move |this, _: &MouseUpEvent, _, cx| {
                cx.stop_propagation();
                this.act(Action::Close(i), cx);
            }),
        );
    if !live {
        // Minimized, or not previewable: the app's icon on a plate.
        let plate = local(tile.preview);
        let mut well = at(plate).rounded(px(PLATE_RADIUS)).bg(p.surface0);
        if p.high_contrast {
            well = well.border_1().border_color(p.muted);
        }
        let size = BIG_ICON.min(plate.height() * 0.5);
        well = well.child(app_icon(icon.clone(), Rect::from_center_size(pos2(plate.width() / 2.0, plate.height() / 2.0), vec2(size, size)), p));
        if window.minimized {
            well = well.child(
                at(Rect::from_min_size(pos2(0.0, plate.height() - 24.0), vec2(plate.width(), 20.0)))
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(11.5))
                    .text_color(p.muted)
                    .child("Minimized"),
            );
        }
        el = el.child(well);
    }
    el = el.child(app_icon(icon, local(tile.icon), p)).child(
        at(local(tile.title))
            .flex()
            .items_center()
            .overflow_hidden()
            .child(div().w_full().truncate().text_size(px(13.)).text_color(p.text).child(SharedString::from(title.to_owned()))),
    );
    // No tooltip on the tile: it would open over the preview, which the compositor paints on top.
    let close = button(("taskview-close", hwnd as u64), local(tile.close), true, p).on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
        cx.stop_propagation();
        this.act(Action::Close(i), cx);
    }));
    el = el.child(close);
    let mut out = vec![el.into_any_element()];
    if focus_tile {
        out.push(focus_ring(tile.outer, TILE_RADIUS, p).into_any_element());
    } else if focus_close {
        out.push(focus_ring(tile.close, BUTTON_RADIUS, p).into_any_element());
    }
    out
}

/// A tile's or the header's island: a card on the glass with its hairline; hovered, a wash;
/// selected, Glasshouse's chosen tile, the accent's fill and outline (the focus ring marks it
/// further, as the selection is the focused tile). In high contrast: the window colour outlined
/// in the text colour, the selection a thick highlight outline, no washes.
fn island(el: Div, p: &Palette, selected: bool, hovered: bool) -> Div {
    let el = el.rounded(px(TILE_RADIUS));
    if p.high_contrast {
        return if selected {
            el.bg(p.card).border(px(3.)).border_color(p.accent_border)
        } else {
            el.bg(p.card).border_1().border_color(p.text)
        };
    }
    if selected {
        el.bg(over(p.accent_bg, p.card)).border_2().border_color(p.accent_border)
    } else if hovered {
        el.bg(over(p.row_hover, p.card)).border_1().border_color(p.border)
    } else {
        el.bg(p.card).border_1().border_color(p.border)
    }
}

/// A 30-point icon button with the close glyph: a tile's (`danger`: closes a window, so its
/// hover is the danger tone) or the header's.
fn button(id: impl Into<gpui::ElementId>, r: Rect, danger: bool, p: &Palette) -> gpui::Stateful<Div> {
    let (hover_bg, hover_fg) = if p.high_contrast {
        // No washes: highlight under highlight text.
        (p.accent, p.on_accent)
    } else if danger {
        (p.danger_bg, p.danger_text)
    } else {
        (p.row_hover, p.text)
    };
    at(r)
        .id(id)
        .rounded(px(BUTTON_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .font_family(ICON_FONT)
        .text_size(px(12.))
        .text_color(p.subtext)
        .cursor_pointer()
        .hover(move |s| s.bg(hover_bg).text_color(hover_fg))
        .child(glyph::CLOSE.to_string())
}

/// An app icon fitted into `r`, or a generic glyph while it loads.
fn app_icon(icon: Option<Arc<gpui::Image>>, r: Rect, p: &Palette) -> Div {
    let el = at(r).flex().items_center().justify_center();
    match icon {
        Some(image) => el.child(img(image).size_full()),
        None => el.font_family(ICON_FONT).text_size(px(r.width() * 0.6)).text_color(p.muted).child(glyph::APP.to_string()),
    }
}

/// A small tooltip, built when the pointer rests.
fn tip(text: &'static str, p: Palette) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| cx.new(|_| Tip { text, p }).into()
}

struct Tip {
    text: &'static str,
    p: Palette,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = self.p;
        div()
            .font_family("Segoe UI")
            .text_size(px(12.))
            .text_color(p.text)
            .bg(over(p.crust, p.card))
            .border_1()
            .border_color(p.border)
            .rounded(px(7.))
            .px(px(8.))
            .py(px(4.))
            .child(self.text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn window(title: &str, minimized: bool) -> AppWindow {
        AppWindow { hwnd: 1, title: title.into(), app_id: String::new(), exe: None, minimized, relaunch: None }
    }

    #[test]
    fn spoken_names_say_the_title_the_app_and_minimized() {
        assert_eq!(spoken(&window("Notes.txt - Notepad", false), "Notepad"), "Notes.txt - Notepad, Notepad");
        assert_eq!(spoken(&window("Calculator", false), "Calculator"), "Calculator");
        assert_eq!(spoken(&window("Inbox", true), "Mail"), "Inbox, Mail, minimized");
        assert_eq!(spoken(&window("  ", false), "Paint"), "Paint", "an untitled window is named by its app");
        assert_eq!(spoken(&window("Doc", false), ""), "Doc");
    }

    #[test]
    fn the_count_says_how_many_and_of_how_many() {
        assert_eq!(count(0, 3), "");
        assert_eq!(count(1, 0), "1 window");
        assert_eq!(count(4, 0), "4 windows");
        assert_eq!(count(20, 5), "20 of 25 windows");
    }

    #[test]
    fn tab_goes_through_the_button_then_each_tile_and_its_close_button() {
        let mut a = window("A", false);
        a.hwnd = 10;
        let mut b = window("B", false);
        b.hwnd = 20;
        let order = tab_order(&[a, b]);
        assert_eq!(order, [Focus::Leave, Focus::Tile(10), Focus::Close(10), Focus::Tile(20), Focus::Close(20)]);
        assert_eq!(next_focus(&order, Some(Focus::Tile(10)), false), Some(Focus::Close(10)));
        assert_eq!(next_focus(&order, Some(Focus::Close(20)), false), Some(Focus::Leave), "wraps");
        assert_eq!(next_focus(&order, Some(Focus::Leave), true), Some(Focus::Close(20)), "and back");
        assert_eq!(next_focus(&order, Some(Focus::Tile(99)), false), Some(Focus::Leave), "a window gone");
        assert_eq!(next_focus(&[], None, false), None);
    }

    #[test]
    fn colours_lay_over_each_other() {
        let white = Rgba { r: 1.0, g: 1.0, b: 1.0, a: 1.0 };
        let wash = Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.5 };
        let c = over(wash, white);
        assert!((c.r - 0.5).abs() < 1e-6 && (c.a - 1.0).abs() < 1e-6);
        assert_eq!(over(Rgba { a: 0.0, ..wash }, Rgba { a: 0.0, ..white }).a, 0.0);
    }
}
