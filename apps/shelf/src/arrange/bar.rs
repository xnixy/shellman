//! The arrange bar: one glass island at the bottom middle of the monitor Edit desktop… was
//! picked on, saying what to do and holding Reset, Cancel and Done, with a chip per piece.
//!
//! It is the one window of arrange mode that takes the keyboard focus (the pieces' windows
//! never activate): Tab goes through the chips and the buttons, the arrow keys move the piece
//! whose chip has the focus (10 pt, 1 pt with Shift; Left and Right put the shelf on that
//! edge), Enter on a chip selects it, Esc cancels. Every chip is named for screen readers with
//! the piece, its display and where it is now ("Today, main display: 40 pt from the right, 16 pt
//! from the top").
//!
//! A surface of the shelf's, made the first time arrange mode starts and kept: out of arrange
//! mode it is hidden. Its glass and its screen reader adapter are attached once.

use super::{place, Item, Piece};
use crate::app::Shelf;
use crate::geom::{pos2, vec2, Rect};
use crate::geometry::SHADOW;
use crate::ui::{at, line, measure, FONT};
use shellman_gpui::surface::solid_islands;
use gpui::{
    div, px, App, AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, MouseButton, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Window, WindowHandle,
};
use shellman_core::monitors::Monitor;
use shellman_gpui::access::{self, Access, Item as AccessItem, Role};
use shellman_gpui::surface::{self, glass_style, Backdrop, GlassPanel, Layer, SurfaceOptions};
use shellman_gpui::theme::Palette;
use shellman_gpui::wake;
use shellman_ui::glass::{guard, Island};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowLongPtrW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, GWL_STYLE, HWND_NOTOPMOST,
    HWND_TOPMOST, STYLESTRUCT, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_SHOWWINDOW, WM_NCACTIVATE, WM_NCPAINT,
    WM_STYLECHANGING, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_POPUP,
};

/// The island's size.
pub const W: f32 = 660.0;
pub const H: f32 = 136.0;
pub const RADIUS: f32 = shellman_ui::theme::shape::ISLAND;

/// What the bar asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Done,
    Cancel,
    Reset,
}

/// Where the bar's window goes on monitor `m`: the island 16 pt above the dock, in the middle;
/// the window is the island and its shadow, never the monitor. None on a monitor too small.
pub fn window_for(m: &Monitor) -> Option<(RECT, Rect, f32)> {
    if !crate::displays::usable(m) {
        return None;
    }
    let work = place::work(m);
    let s = m.scale;
    let island = Rect::from_min_size(pos2(work.center().x - W / 2.0, work.bottom() - place::MARGIN_Y - H), vec2(W, H));
    let win = island.expand(SHADOW).intersect(Rect::from_min_size(pos2(0.0, 0.0), vec2((m.rect.right - m.rect.left) as f32 / s, (m.rect.bottom - m.rect.top) as f32 / s)));
    let px = |v: f32| (v * s).round() as i32;
    let rect = RECT { left: m.rect.left + px(win.left()), top: m.rect.top + px(win.top()), right: m.rect.left + px(win.right()), bottom: m.rect.top + px(win.bottom()) };
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    if guard::window((w, h)) != Some((w, h)) || island.left() < work.left() || island.top() < work.top() {
        return None;
    }
    let origin = pos2(island.left() - (rect.left - m.rect.left) as f32 / s, island.top() - (rect.top - m.rect.top) as f32 / s);
    Some((rect, Rect::from_min_size(origin, island.size()), s))
}

const TITLE: &str = "Arrange the desktop";
const HELP: &str = "Drag the shelf or a widget to move it. Arrow keys move the chosen one, Shift for 1 pt. Esc cancels.";
/// The buttons, in the order screen readers and Tab get them.
const BUTTONS: [(&str, Action); 3] = [("Reset", Action::Reset), ("Cancel", Action::Cancel), ("Done", Action::Done)];
/// The most chips with a focus stop of their own (three pieces on each of several monitors).
const MAX_CHIPS: usize = 24;

pub struct BarView {
    shelf: Entity<Shelf>,
    hwnd: isize,
    preview: bool,
    panel: Option<GlassPanel>,
    access: Access,
    /// Wanted on screen.
    want: bool,
    monitor: Option<Monitor>,
    placed: Option<(RECT, Rect, f32)>,
    /// The window in front before the bar took the focus, to give it back.
    before: Option<isize>,
    root: FocusHandle,
    chip_focus: Vec<FocusHandle>,
    button_focus: Vec<FocusHandle>,
    _subs: Vec<Subscription>,
}

/// Opens the bar's window (hidden until arrange mode shows it); `then` gets it once made.
pub fn open(
    shelf: Entity<Shelf>,
    preview: bool,
    cx: &mut Context<Shelf>,
    then: impl FnOnce(Option<WindowHandle<BarView>>, &mut App) + 'static,
) {
    let title = format!("{} arrange", shellman_core::desktop_menu::shelf_title());
    let opts = SurfaceOptions {
        title: &title,
        rect: [0, 0, (W + 2.0 * SHADOW) as i32, (H + 2.0 * SHADOW) as i32],
        layer: Layer::Top,
        no_activate: false,
        show: false,
        backdrop: Backdrop::Transparent,
    };
    let build = move |window: &mut Window, cx: &mut Context<BarView>, hwnd: isize| {
        if hwnd != 0 {
            prepare(hwnd);
        }
        BarView::new(shelf, hwnd, preview, window, cx)
    };
    let title_made = title.clone();
    surface::open_surface(cx, opts, build, move |made, cx| {
        let made = match made {
            Ok(h) => {
                crate::log::line(format!("window for {title_made}"));
                Some(h)
            }
            Err(e) => {
                crate::log::line(format!("could not open the arrange bar: {e}"));
                None
            }
        };
        then(made, cx);
    });
}

impl BarView {
    fn new(shelf: Entity<Shelf>, hwnd: isize, preview: bool, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let panel = (hwnd != 0).then(|| {
            let panel = GlassPanel::attach(hwnd, glass_style(RADIUS));
            panel.set_islands_only(&[], 1.0, None);
            panel
        });
        let waker = wake::waker(cx, |_: &mut Self, cx| cx.notify());
        let access = Access::attach(hwnd, TITLE, waker);
        let subs = vec![cx.observe(&shelf, |_, _, cx| cx.notify())];
        let stop = |cx: &mut Context<Self>, i: usize| cx.focus_handle().tab_stop(true).tab_index(i as isize);
        let chip_focus = (0..MAX_CHIPS).map(|i| stop(cx, i)).collect();
        let button_focus = (0..BUTTONS.len()).map(|i| stop(cx, MAX_CHIPS + i)).collect();
        Self {
            shelf,
            hwnd,
            preview,
            panel,
            access,
            want: false,
            monitor: None,
            placed: None,
            before: None,
            root: cx.focus_handle(),
            chip_focus,
            button_focus,
            _subs: subs,
        }
    }

    /// Show the bar on monitor `m`, on top with the keyboard focus. False when there is no room
    /// for it there: without it there are no controls and no keyboard, so arrange mode must not
    /// go on.
    pub fn show(&mut self, m: Monitor, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.want = true;
        self.monitor = Some(m);
        self.placed = None;
        if !self.place() {
            crate::log::line("arrange: no room for the bar");
            self.want = false;
            return false;
        }
        let front = unsafe { GetForegroundWindow() };
        if front.0 as isize != self.hwnd && !front.is_invalid() {
            self.before = Some(front.0 as isize);
        }
        let (hwnd, preview) = (self.hwnd, self.preview);
        shellman_gpui::surface::later_on_ui_thread(move || show_focused(hwnd, preview));
        window.focus(&self.root, cx);
        true
    }

    /// Place the window for its monitor (once GPUI is out of its update); false when it has no
    /// place there.
    fn place(&mut self) -> bool {
        self.placed = self.monitor.as_ref().and_then(window_for);
        let Some((rect, _, _)) = self.placed else { return false };
        let hwnd = self.hwnd;
        shellman_gpui::surface::later_on_ui_thread(move || put(hwnd, rect));
        true
    }

    /// The monitors changed: place it again on the same monitor if it is still there, else on
    /// the primary or the first given.
    pub fn follow(&mut self, monitors: &[Monitor]) {
        let Some(old) = &self.monitor else { return };
        let same = monitors.iter().find(|m| m.device == old.device).or_else(|| monitors.iter().find(|m| m.primary)).or(monitors.first());
        self.monitor = same.cloned();
        if self.want {
            self.place();
        }
    }

    /// Hide it, and give the focus back to the window that had it.
    pub fn hide(&mut self) {
        if !std::mem::take(&mut self.want) {
            return;
        }
        if let Some(p) = &self.panel {
            p.set_islands_only(&[], 1.0, None);
        }
        let (hwnd, before) = (self.hwnd, self.before.take());
        shellman_gpui::surface::later_on_ui_thread(move || unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
            let _ = SetWindowPos(HWND(hwnd as *mut _), Some(HWND_NOTOPMOST), 0, 0, 0, 0, flags);
            let was_front = GetForegroundWindow().0 as isize == hwnd;
            surface::hide(hwnd);
            if let (true, Some(b)) = (was_front, before) {
                let _ = SetForegroundWindow(HWND(b as *mut _));
            }
        });
    }

    /// Ask the shelf for `action` once this bar is out of its update (the shelf hides the bar).
    fn ask(&self, action: Action, cx: &mut Context<Self>) {
        let shelf = self.shelf.clone();
        cx.defer(move |cx| shelf.update(cx, |s, cx| s.arrange_action(action, cx)));
    }

    /// A piece was chosen or moved: every window draws again.
    fn changed(&self, cx: &mut Context<Self>) {
        let shelf = self.shelf.clone();
        cx.defer(move |cx| shelf.update(cx, |s, cx| s.refresh_all(cx)));
        cx.notify();
    }

    fn key(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let pieces = super::pieces();
        let chip = self.chip_focus.iter().position(|h| h.is_focused(window)).filter(|i| *i < pieces.len());
        let button = self.button_focus.iter().position(|h| h.is_focused(window));
        let key = e.keystroke.key.as_str();
        match key {
            "escape" => self.ask(Action::Cancel, cx),
            "tab" if e.keystroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "enter" | "space" => match (chip, button) {
                (Some(i), _) => {
                    super::select(&pieces[i].key, pieces[i].item);
                    self.changed(cx);
                }
                (_, Some(b)) => self.ask(BUTTONS[b].1, cx),
                // With nothing focused, Enter is Done.
                _ if key == "enter" => self.ask(Action::Done, cx),
                _ => {}
            },
            _ => {
                let Some(d) = super::arrow(key) else { return };
                let fine = e.keystroke.modifiers.shift;
                // The arrows move the piece whose chip has the focus, else the chosen one.
                let piece = match chip {
                    Some(i) => Some(pieces[i].clone()),
                    None if button.is_none() => super::chosen(),
                    None => None,
                };
                if let Some(p) = piece {
                    super::step(&p, d, fine);
                    self.changed(cx);
                }
            }
        }
    }
}

/// The name a screen reader reads for a piece's chip.
pub fn chip_name(p: &Piece, several: bool) -> String {
    let display = if several { format!(", {}", p.display) } else { String::new() };
    let at = match p.item {
        Item::Shelf => {
            let side = if p.rect.center().x < p.work.center().x { "left edge" } else { "right edge" };
            let y = place::pin_for(p.rect.top(), p.work.top(), p.work.bottom(), p.rect.height());
            let up = match y.from {
                shellman_core::settings::desktop::Anchor::Middle if y.by == 0 => "centred".to_owned(),
                _ => place::describe(p.rect, p.work).split(", ").nth(1).unwrap_or("").to_owned(),
            };
            format!("{side}, {up}")
        }
        _ => place::describe(p.rect, p.work),
    };
    format!("{}{display}: {at}", p.item.label())
}

/// One control as drawn this frame, in the window's points.
pub struct Control {
    pub name: String,
    pub rect: Rect,
    /// A piece's chip (with whether it is chosen), or a button.
    pub chip: Option<bool>,
    pub focused: bool,
}

/// What a screen reader gets of the bar: a radio button per piece (named with where it is), the
/// three buttons, and the line of help.
pub fn access_items(help: &str, help_rect: Rect, buttons: &[Control], chips: &[Control]) -> Vec<AccessItem> {
    let mut items = Vec::new();
    for (i, c) in chips.iter().enumerate() {
        let item = AccessItem::new(access::id_of(("arrange chip", i)), c.rect.ltwh(), Role::RadioButton, c.name.clone());
        items.push(item.toggled(c.chip == Some(true)).focused(c.focused));
    }
    for (i, c) in buttons.iter().enumerate() {
        items.push(AccessItem::new(access::id_of(("arrange button", i)), c.rect.ltwh(), Role::Button, c.name.clone()).focused(c.focused));
    }
    items.push(AccessItem::new(access::id_of("arrange help"), help_rect.ltwh(), Role::Label, help));
    items
}

impl Render for BarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::current();
        let scale = window.scale_factor();
        let vs = window.viewport_size();
        let size = (f32::from(vs.width), f32::from(vs.height));
        let mut root = div().id("bar").size_full().relative().font_family(FONT).text_color(p.text).track_focus(&self.root).on_key_down(cx.listener(Self::key));
        let placed = self.placed.filter(|_| self.want && super::active());
        let Some((_, island, at_scale)) = placed else {
            self.access.publish(size, scale);
            return root;
        };
        if (at_scale - scale).abs() > 0.01 {
            // Not yet at its monitor's scale: the next frame is.
            window.request_animation_frame();
            return root;
        }
        if super::dragging() {
            // The chips' words follow the piece being dragged.
            window.request_animation_frame();
        }
        let style = glass_style(RADIUS);
        let islands = [Island::at(island.ltwh(), RADIUS)];
        let composed = match &self.panel {
            Some(panel) => {
                panel.set_style(style);
                panel.set_islands_only(&islands, scale, None);
                panel.composed()
            }
            None => false,
        };
        if !composed {
            root = root.children(solid_islands(&islands, &style));
        }
        let inner = island.shrink2(vec2(22.0, 16.0));
        // The title, and the buttons right to left: Done first.
        root = root.child(line(inner.left(), inner.top() + 16.0, inner.width() / 2.0, TITLE, 15.0, FontWeight::SEMIBOLD, p.text));
        let mut buttons = Vec::new();
        let mut x = inner.right();
        for (i, (name, action)) in BUTTONS.iter().enumerate().rev() {
            let w = (measure(window, name, 14.0, FontWeight::NORMAL) + 32.0).max(80.0);
            let r = Rect::from_min_size(pos2(x - w, inner.top()), vec2(w, 32.0));
            x -= w + 8.0;
            let focus = self.button_focus[i].clone();
            let focused = focus.is_focused(window);
            let primary = *action == Action::Done;
            let (fill, text, hover) = if primary { (p.primary, p.on_primary, p.primary) } else { (gpui::transparent_black().into(), p.text, p.row_hover) };
            let action = *action;
            let mut b = at(r)
                .id(("arrange button", i))
                .track_focus(&focus)
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(7.0))
                .bg(fill)
                .text_size(px(14.0))
                .text_color(text)
                .when_primary(primary, p.border)
                .cursor_pointer()
                .hover(move |s| if primary { s.opacity(0.9) } else { s.bg(hover) })
                .on_click(cx.listener(move |this, _, _, cx| this.ask(action, cx)))
                .child(*name);
            if action == Action::Reset {
                b = b.tooltip(|_, cx| cx.new(|_| Tip("Put the shelf and widgets back in their usual places")).into());
            }
            if focused {
                root = root.child(at(r.expand(2.0)).rounded(px(9.0)).border(px(2.0)).border_color(p.text));
            }
            root = root.child(b);
            buttons.insert(0, Control { name: (*name).to_owned(), rect: r, chip: None, focused });
        }
        // A chip per piece: selects it on a click, Enter or Space; with the focus, the arrows
        // move it.
        let pieces = super::pieces();
        let several = pieces.iter().any(|q| q.key != pieces[0].key);
        let mut chips = Vec::new();
        let mut x = inner.left();
        let chip_top = inner.top() + 32.0 + 8.0;
        let mut row = div().id("pieces").absolute().left(px(inner.left())).top(px(chip_top)).w(px(inner.width())).h(px(34.0)).overflow_x_scroll();
        let mut changed = false;
        for (i, q) in pieces.iter().enumerate() {
            let selected = super::is_selected(&q.key, q.item);
            let text = if several { format!("{} · {}", q.item.label(), q.display) } else { q.item.label().to_owned() };
            let w = measure(window, &text, 13.0, FontWeight::NORMAL) + 28.0;
            let r = Rect::from_min_size(pos2(x, chip_top), vec2(w, 30.0));
            let focus = self.chip_focus.get(i).cloned();
            let focused = focus.as_ref().is_some_and(|f| f.is_focused(window));
            if focused && !selected {
                // A chip with the focus is the chosen piece.
                super::select(&q.key, q.item);
                changed = true;
            }
            let (fill, ink, border) = if selected {
                (p.accent, p.on_accent, if p.high_contrast { p.border } else { p.accent })
            } else {
                (gpui::transparent_black().into(), p.text, p.border)
            };
            let local = Rect::from_min_size(pos2(x - inner.left(), 2.0), vec2(w, 30.0));
            let (key, item, hover) = (q.key.clone(), q.item, p.row_hover);
            let mut c = at(local)
                .id(("arrange chip", i))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(fill)
                .border(px(1.0))
                .border_color(border)
                .text_size(px(13.0))
                .text_color(ink)
                .whitespace_nowrap()
                .cursor_pointer()
                .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, window, cx| {
                    super::select(&key, item);
                    if let Some(f) = this.chip_focus.get(i) {
                        window.focus(f, cx);
                    }
                    this.changed(cx);
                }))
                .child(text);
            if !selected {
                c = c.hover(move |s| s.bg(hover));
            }
            if let Some(f) = &focus {
                c = c.track_focus(f);
            }
            if focused {
                row = row.child(at(local.expand(2.0)).rounded_full().border(px(2.0)).border_color(p.text));
            }
            row = row.child(c);
            chips.push(Control { name: chip_name(q, several), rect: r, chip: Some(selected), focused });
            x += w + 8.0;
        }
        root = root.child(row);
        if changed {
            self.changed(cx);
        }
        let help_y = chip_top + 30.0 + 6.0 + 10.0;
        let help_rect = Rect::from_min_size(pos2(inner.left(), help_y - 10.0), vec2(inner.width(), 20.0));
        root = root.child(line(inner.left(), help_y, inner.width(), HELP, 12.0, FontWeight::NORMAL, p.muted));
        if self.access.listening() {
            for item in access_items(HELP, help_rect, &buttons, &chips) {
                self.access.item(item);
            }
        }
        self.access.publish(size, scale);
        root
    }
}

/// A button's line of explanation, shown while the pointer rests on it.
struct Tip(&'static str);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let p = Palette::current();
        div()
            .font_family(FONT)
            .text_size(px(12.0))
            .text_color(p.text)
            .bg(p.card)
            .border(px(1.0))
            .border_color(p.border)
            .rounded(px(7.0))
            .px(px(8.0))
            .py(px(4.0))
            .child(self.0)
    }
}

/// A secondary button's 1 pt rim.
trait Rim {
    fn when_primary(self, primary: bool, border: gpui::Rgba) -> Self;
}

impl Rim for gpui::Stateful<gpui::Div> {
    fn when_primary(self, primary: bool, border: gpui::Rgba) -> Self {
        if primary {
            self
        } else {
            self.border(px(1.0)).border_color(border)
        }
    }
}

const SUBCLASS: usize = 0x6172_7267;

/// A tool window (never in Alt+Tab or the dock) without caption or frame that can take the
/// focus, kept so as the window library puts its styles back.
fn prepare(hwnd: isize) {
    let h = HWND(hwnd as *mut _);
    unsafe {
        let _ = SetWindowSubclass(h, Some(bar_proc), SUBCLASS, 0);
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
        SetWindowLongPtrW(h, GWL_EXSTYLE, fix_ex(ex) as isize);
        let style = GetWindowLongPtrW(h, GWL_STYLE) as u32;
        SetWindowLongPtrW(h, GWL_STYLE, fix_style(style) as isize);
    }
}

fn fix_ex(ex: u32) -> u32 {
    (ex & !(WS_EX_APPWINDOW.0 | WS_EX_NOACTIVATE.0)) | WS_EX_TOOLWINDOW.0
}

fn fix_style(style: u32) -> u32 {
    crate::window::fix_style(style) | WS_POPUP.0
}

unsafe extern "system" fn bar_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        WM_STYLECHANGING if wparam.0 as i32 == GWL_EXSTYLE.0 => {
            let change = &mut *(lparam.0 as *mut STYLESTRUCT);
            change.styleNew = fix_ex(change.styleNew);
        }
        WM_STYLECHANGING if wparam.0 as i32 == GWL_STYLE.0 => {
            let change = &mut *(lparam.0 as *mut STYLESTRUCT);
            change.styleNew = fix_style(change.styleNew);
        }
        // No frame to paint when it becomes active (Windows draws a caption otherwise).
        WM_NCACTIVATE => return LRESULT(1),
        WM_NCPAINT => return LRESULT(0),
        _ => {}
    }
    DefSubclassProc(hwnd, msg, wparam, lparam)
}

/// On `rect`, topmost, checked once more after a move across scales.
fn put(hwnd: isize, rect: RECT) {
    let h = HWND(hwnd as *mut _);
    for _ in 0..2 {
        let mut now = RECT::default();
        if unsafe { windows::Win32::UI::WindowsAndMessaging::GetWindowRect(h, &mut now) }.is_ok() && now == rect {
            return;
        }
        unsafe {
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
        surface::keep_glass_under(hwnd);
    }
}

/// Shown on top with the keyboard focus (this process was just picked from its menu, so
/// Windows lets it; if not, one press of an unused key makes it the last input's sender, but
/// not for a preview, which sends no input).
fn show_focused(hwnd: isize, preview: bool) {
    let h = HWND(hwnd as *mut _);
    unsafe {
        let flags = SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER;
        let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        let _ = SetForegroundWindow(h);
        if GetForegroundWindow() != h && !preview {
            shellman_core::foreground::send_mask();
            let _ = SetForegroundWindow(h);
        }
    }
    surface::keep_glass_under(hwnd);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(left: i32, top: i32, w: i32, h: i32, scale: f32) -> Monitor {
        let r = RECT { left, top, right: left + w, bottom: top + h };
        let work = RECT { top: r.top + (60.0 * scale) as i32, bottom: r.bottom - (102.0 * scale) as i32, ..r };
        Monitor { device: "x".into(), rect: r, work, scale, primary: true }
    }

    #[test]
    fn the_bar_sits_above_the_dock_in_the_middle_and_is_small() {
        for m in [mon(0, 0, 3840, 2160, 1.5), mon(-1920, -1080, 1920, 1080, 1.0), mon(3746, 2160, 3840, 2160, 3.0)] {
            let (r, island, s) = window_for(&m).expect("a bar");
            assert!(r.left >= m.rect.left && r.right <= m.rect.right && r.top >= m.rect.top && r.bottom <= m.rect.bottom);
            assert!((r.right - r.left) < (m.rect.right - m.rect.left) && (r.bottom - r.top) * 3 < m.rect.bottom - m.rect.top);
            let bottom_px = r.top as f32 + island.bottom() * s;
            assert!((m.work.bottom as f32 - bottom_px - place::MARGIN_Y * s).abs() <= 1.0);
            let mid_px = r.left as f32 + island.center().x * s;
            assert!((mid_px - (m.work.left + m.work.right) as f32 / 2.0).abs() <= 1.0);
        }
        // Narrower than the bar: none.
        assert_eq!(window_for(&mon(0, 0, 1280, 800, 2.0)), None);
    }

    #[test]
    fn chips_say_what_where_and_which_display() {
        let work = Rect::from_min_max(pos2(0.0, 40.0), pos2(2560.0, 1372.0));
        let shelf = Rect::from_min_size(pos2(20.0, work.center().y - 200.0), vec2(104.0, 400.0));
        let p = Piece { key: "primary".into(), item: Item::Shelf, display: "main display".into(), rect: shelf, work };
        assert_eq!(chip_name(&p, false), "Shelf: left edge, centred");
        let t = Rect::from_min_size(pos2(2560.0 - 40.0 - 372.0, 56.0), vec2(372.0, 250.0));
        let p = Piece { key: "x".into(), item: Item::Today, display: "display 2".into(), rect: t, work };
        assert_eq!(chip_name(&p, true), "Today, display 2: 40 pt from the right, 16 pt from the top");
    }

    #[test]
    fn every_control_is_named_and_the_focus_follows() {
        let r = Rect::from_min_size(pos2(10.0, 10.0), vec2(80.0, 30.0));
        let b = |name: &str, focused| Control { name: name.into(), rect: r, chip: None, focused };
        let chips = vec![Control { name: "Shelf: left edge, centred".into(), rect: r, chip: Some(true), focused: true }];
        let items = access_items("Drag…", r, &[b("Reset", false), b("Cancel", false), b("Done", false)], &chips);
        assert_eq!(items.len(), 5);
        assert!(items.iter().all(|i| !i.name.is_empty()));
        assert_eq!(items[0].role, Role::RadioButton);
        assert_eq!(items[0].toggled, Some(true));
        assert!(items[0].focused);
        assert_eq!(items[0].bounds, [10.0, 10.0, 80.0, 30.0]);
        assert_eq!(items.iter().filter(|i| i.role == Role::Button).count(), 3);
        assert!(items.iter().filter(|i| i.role == Role::Button).all(|i| !i.focused));
        assert_eq!(items[4].role, Role::Label);
        // Ids are unique, so a reader's click finds its control.
        let ids: std::collections::HashSet<u64> = items.iter().map(|i| i.id).collect();
        assert_eq!(ids.len(), items.len());
    }
}
