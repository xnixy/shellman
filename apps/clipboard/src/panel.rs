//! The Win+V panel: the history as cards under a search field. Up and Down pick, Enter pastes
//! into the window that was in front (Shift+Enter as plain text), Delete deletes the picked card
//! (while the search field is empty), Ctrl+P pins or unpins it, Esc or a click elsewhere closes.
//! A click on a card pastes it; its buttons pin and delete.

use crate::draw::{self, CardState};
use crate::item::Item;
use crate::layout::{Hit, Layout};
use crate::state::{self, now};
use crate::summon::{self, Instance};
use gpui::{
    div, px, AppContext, Context, Entity, Focusable, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render, RenderImage, ScrollEvent,
    Styled, Subscription, Window,
};
use shellman_core::settings::clipboard::ClipboardSettings;
use shellman_core::watch::Watcher;
use shellman_gpui::access::{id_of, Access, Item as AccessItem, Role};
use shellman_gpui::surface::{self, glass_style, GlassPanel};
use shellman_gpui::wake::{self, Waker};
use shellman_gpui::{Palette, TextField};
use shellman_ui::appearance::Appearance;
use shellman_ui::glass::Island;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

const PLACEHOLDER: &str = "Search the clipboard history";
/// If the window has no keyboard focus this long after appearing, ask for it again.
const FOCUS_RETRY: Duration = Duration::from_millis(250);
/// Losing focus this soon after appearing is the window settling, not a click elsewhere.
const FOCUS_GRACE: Duration = Duration::from_millis(400);

pub struct Panel {
    hwnd: isize,
    preview: bool,
    glass_panel: Option<GlassPanel>,
    glass: bool,
    palette: Palette,
    look: Appearance,
    /// The settings folder: the look, and the history's own settings.
    settings_watch: Watcher,
    access: Access,
    waker: Waker,
    summon: Arc<summon::Shared>,
    shared: Arc<state::Shared>,
    field: Entity<TextField>,
    query: String,
    /// What the list shows this frame, newest first, and whether the history is on.
    rows: Vec<Item>,
    history_on: bool,
    any_unpinned: bool,
    sel: usize,
    scroll: f32,
    reveal: bool,
    layout: Layout,
    pointer: Option<Point<Pixels>>,
    pressed: Option<Hit>,
    pressed_button: bool,
    seen_shown: u32,
    had_focus: bool,
    shown_at: Instant,
    /// Previews made into images GPUI draws, by picture fingerprint; and those to let go of.
    thumbs: HashMap<u64, Arc<RenderImage>>,
    unused: Vec<Arc<RenderImage>>,
    instance: Instance,
    _subscriptions: Vec<Subscription>,
}

impl Panel {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        hwnd: isize,
        look: Appearance,
        shared: Arc<state::Shared>,
        instance: Instance,
        background: bool,
        preview: bool,
    ) -> Self {
        let palette = Palette::current();
        let glass_panel = (hwnd != 0).then(|| GlassPanel::attach(hwnd, glass_style(summon::RADIUS)));
        let glass = glass_panel.as_ref().is_some_and(GlassPanel::composed);
        let waker = wake::waker(cx, Self::woken);
        let _ = shared.waker.set(waker.clone());
        let summon = Arc::new(summon::Shared::default());
        cx.spawn(async move |this, cx| {
            let _ = this.update(cx, |me, cx| me.start(background, cx));
        })
        .detach();
        let settings_watch = Watcher::notify_quick(waker.as_fn());
        if let Some(dir) = shellman_core::config::config_dir() {
            settings_watch.set_dirs(vec![dir]);
        }
        let field = cx.new(|cx| {
            let mut f = TextField::new("", PLACEHOLDER, palette, cx);
            f.set_bare(true);
            f.set_text_size(13.0);
            f
        });
        let subscriptions = vec![
            cx.observe(&field, |this: &mut Self, field, cx| {
                let text = field.read(cx).text().to_owned();
                if text != this.query {
                    this.query = text;
                    this.sel = 0;
                    this.scroll = 0.0;
                    cx.notify();
                }
            }),
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |this, _, cx| {
                this.apply_look(cx);
                cx.notify();
            }),
        ];
        let access = Access::attach(hwnd, "Clipboard history", waker.clone());
        Self {
            hwnd,
            preview,
            glass_panel,
            glass,
            palette,
            look,
            settings_watch,
            access,
            waker,
            summon,
            shared,
            field,
            query: String::new(),
            rows: Vec::new(),
            history_on: true,
            any_unpinned: false,
            sel: 0,
            scroll: 0.0,
            reveal: false,
            layout: Layout::default(),
            pointer: None,
            pressed: None,
            pressed_button: false,
            seen_shown: 0,
            had_focus: false,
            shown_at: Instant::now(),
            thumbs: HashMap::new(),
            unused: Vec::new(),
            instance,
            _subscriptions: subscriptions,
        }
    }

    /// Set the window up out of sight and serve summons; show it unless started in the
    /// background. The preview shows itself.
    fn start(&mut self, background: bool, cx: &mut Context<Self>) {
        let (hwnd, preview) = (self.hwnd, self.preview);
        if preview {
            self.summon.mark_preview_shown();
        }
        surface::later(cx, move || {
            if hwnd != 0 {
                summon::prepare(hwnd);
            }
            if preview {
                summon::show_preview(hwnd);
            }
        });
        self.instance.serve(hwnd, self.waker.clone(), self.summon.clone());
        if !preview && !background {
            self.instance.summon();
        }
        shellman_core::timing::mark_mem("clipboard ready");
    }

    /// A summon, a copy, a settings file, a screen reader.
    fn woken(&mut self, cx: &mut Context<Self>) {
        if !self.settings_watch.poll().is_empty() {
            if let Ok(settings) = ClipboardSettings::try_load() {
                self.shared.lock().apply(settings);
            }
            let look = Appearance::load_or(self.look);
            if look != self.look {
                self.apply_look(cx);
            }
        }
        if self.summon.take_hide_request() {
            self.hide(cx);
        }
        cx.notify();
    }

    fn apply_look(&mut self, cx: &mut Context<Self>) {
        self.look = shellman_gpui::init_theme();
        self.palette = Palette::current();
        let p = self.palette;
        self.field.update(cx, |f, cx| {
            f.set_palette(p);
            cx.notify();
        });
    }

    /// Out of sight, back to a clean state; previews let go of on the next frame.
    fn hide(&mut self, cx: &mut Context<Self>) {
        if self.preview {
            cx.quit();
            return;
        }
        self.summon.mark_hidden();
        let hwnd = self.hwnd;
        surface::later(cx, move || summon::hide(hwnd));
        self.reset(cx);
    }

    fn reset(&mut self, cx: &mut Context<Self>) {
        self.query.clear();
        self.field.update(cx, |f, cx| f.set_text("", cx));
        self.rows.clear();
        self.sel = 0;
        self.scroll = 0.0;
        self.pointer = None;
        self.pressed = None;
        self.unused.extend(self.thumbs.drain().map(|(_, t)| t));
        cx.notify();
    }

    /// Paste row `i` into the window that was in front, and close.
    fn paste(&mut self, i: usize, plain: bool, cx: &mut Context<Self>) {
        let Some(item) = self.rows.get(i).cloned() else { return };
        if self.preview {
            return;
        }
        {
            let mut st = self.shared.lock();
            st.history.promote(item.id, now());
            st.save();
        }
        let (target, owner, hwnd) = (self.summon.target(), self.shared.owner(), self.hwnd);
        crate::paste::paste(item.content, plain, owner, target);
        self.summon.mark_hidden();
        // The foreground goes back while this process still has it; then the panel hides.
        surface::later(cx, move || {
            crate::paste::give_back(target);
            summon::hide(hwnd);
        });
        self.reset(cx);
    }

    fn toggle_pin(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(item) = self.rows.get(i) {
            let mut st = self.shared.lock();
            st.history.set_pinned(item.id, !item.pinned);
            st.save();
        }
        cx.notify();
    }

    fn delete(&mut self, i: usize, cx: &mut Context<Self>) {
        if let Some(item) = self.rows.get(i) {
            let mut st = self.shared.lock();
            st.history.remove(item.id);
            st.save();
        }
        cx.notify();
    }

    fn clear_all(&mut self, cx: &mut Context<Self>) {
        {
            let mut st = self.shared.lock();
            st.history.clear_unpinned();
            st.save();
        }
        self.sel = 0;
        self.scroll = 0.0;
        cx.notify();
    }

    /// Turn the history on from the panel (the Settings app has the same switch).
    fn turn_on(&mut self, cx: &mut Context<Self>) {
        if self.preview {
            return;
        }
        if let Ok(mut s) = ClipboardSettings::try_load() {
            s.history = true;
            self.shared.lock().apply(s.clone());
            std::thread::spawn(move || s.save());
        }
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let m = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let plain_mods = !m.control && !m.platform && !m.alt;
        let last = self.rows.len().saturating_sub(1);
        match key {
            "escape" if plain_mods => self.hide(cx),
            "up" if plain_mods => {
                self.sel = self.sel.saturating_sub(1);
                self.reveal = true;
            }
            "down" if plain_mods => {
                self.sel = (self.sel + 1).min(last);
                self.reveal = true;
            }
            "home" if m.control => {
                self.sel = 0;
                self.reveal = true;
            }
            "end" if m.control => {
                self.sel = last;
                self.reveal = true;
            }
            "enter" if plain_mods => {
                if !self.history_on {
                    self.turn_on(cx);
                } else {
                    self.paste(self.sel, m.shift, cx);
                }
            }
            "delete" if plain_mods && !m.shift && self.query.is_empty() => self.delete(self.sel, cx),
            "p" if m.control && !m.alt && !m.shift => self.toggle_pin(self.sel, cx),
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn at(event_at: Point<Pixels>) -> (f32, f32) {
        (f32::from(event_at.x), f32::from(event_at.y))
    }

    fn hit(&self, at: (f32, f32)) -> Option<Hit> {
        self.layout.hit(at, self.any_unpinned && self.history_on)
    }

    fn on_button(&self, at: (f32, f32)) -> bool {
        !self.history_on && draw::button_rect(&self.layout).contains(at)
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, _window: &mut Window, _cx: &mut Context<Self>) {
        let at = Self::at(event.position);
        self.pressed = self.hit(at);
        self.pressed_button = self.on_button(at);
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let at = Self::at(event.position);
        if std::mem::take(&mut self.pressed_button) && self.on_button(at) {
            self.turn_on(cx);
            return;
        }
        let Some(hit) = self.hit(at).filter(|h| self.pressed.take() == Some(*h)) else { return };
        match hit {
            Hit::Row(i) => self.paste(i, event.modifiers.shift, cx),
            Hit::Pin(i) => self.toggle_pin(i, cx),
            Hit::Delete(i) => self.delete(i, cx),
            Hit::ClearAll => self.clear_all(cx),
        }
        cx.notify();
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Self>) {
        self.pointer = Some(event.position);
        if let Some(Hit::Row(i) | Hit::Pin(i) | Hit::Delete(i)) = self.hit(Self::at(event.position)) {
            self.sel = i;
        }
        cx.notify();
    }

    fn scroll_wheel(&mut self, event: &ScrollEvent, _window: &mut Window, cx: &mut Context<Self>) {
        let dy = f32::from(event.delta.pixel_delta(px(18.0)).y);
        self.scroll = (self.scroll - dy).clamp(0.0, self.layout.max_scroll());
        cx.stop_propagation();
        cx.notify();
    }

    /// Notice a new showing; hide when the focus goes elsewhere after having arrived.
    fn follow_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.summon.shown_count();
        if shown != self.seen_shown {
            self.seen_shown = shown;
            self.had_focus = false;
            self.shown_at = Instant::now();
            self.sel = 0;
            self.scroll = 0.0;
            let wake = self.waker.clone();
            cx.spawn(async move |_, cx| {
                cx.background_executor().timer(FOCUS_RETRY + Duration::from_millis(10)).await;
                wake.wake();
            })
            .detach();
            self.apply_look(cx);
        }
        if self.summon.take_hide_request() {
            self.hide(cx);
            return;
        }
        if !self.summon.is_showing() && summon::is_visible(self.hwnd) {
            let hwnd = self.hwnd;
            surface::later(cx, move || summon::hide(hwnd));
        }
        if self.preview {
            return;
        }
        let focused = window.is_window_active();
        let hwnd = self.hwnd;
        if focused {
            self.had_focus = true;
        } else if self.had_focus && self.shown_at.elapsed() > FOCUS_GRACE {
            self.hide(cx);
        } else if self.had_focus {
            self.had_focus = false;
            surface::later(cx, move || summon::focus(hwnd));
        } else if self.shown_at.elapsed() > FOCUS_RETRY && self.shown_at.elapsed() < FOCUS_RETRY * 2 {
            surface::later(cx, move || summon::focus(hwnd));
        }
    }

    /// Read the history for this frame.
    fn take_rows(&mut self) {
        let st = self.shared.lock();
        self.history_on = st.settings.history;
        self.any_unpinned = st.history.has_unpinned();
        self.rows = st.history.search(&self.query).into_iter().cloned().collect();
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
    }

    /// The preview image for a picture, made once.
    fn thumb(&mut self, item: &Item) -> Option<Arc<RenderImage>> {
        let crate::item::Content::Image(image) = &item.content else { return None };
        if let Some(t) = self.thumbs.get(&image.pixels_hash) {
            return Some(t.clone());
        }
        let t = &image.thumb;
        let buffer = image::RgbaImage::from_raw(t.width, t.height, t.bgra.clone())?;
        let made = Arc::new(RenderImage::new(vec![image::Frame::new(buffer)]));
        self.thumbs.insert(image.pixels_hash, made.clone());
        Some(made)
    }
}

impl Render for Panel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for image in self.unused.drain(..) {
            let _ = window.drop_image(image);
        }
        self.follow_window(window, cx);
        let scale = window.scale_factor();
        let size = window.viewport_size();
        let (width, height) = (f32::from(size.width), f32::from(size.height));
        if !self.summon.is_showing() {
            if let Some(panel) = &self.glass_panel {
                panel.set_islands(&[], scale);
            }
            self.access.publish((width, height), scale);
            return div().id("clipboard").size_full().into_any_element();
        }
        let focus = self.field.focus_handle(cx);
        if !focus.is_focused(window) {
            window.focus(&focus, cx);
        }
        self.take_rows();
        let p = self.palette;
        let mut layout = Layout::new(width, height, self.rows.len(), self.scroll);
        if std::mem::take(&mut self.reveal) {
            layout = Layout::new(width, height, self.rows.len(), layout.reveal(self.sel));
        }
        self.scroll = layout.scroll;
        self.layout = layout;
        if let Some(panel) = &self.glass_panel {
            panel.set_style(glass_style(summon::RADIUS));
            panel.set_islands(&[Island::at([0.0, 0.0, width, height], summon::RADIUS)], scale);
            self.glass = panel.composed();
        }
        let hovered = self.pointer.filter(|_| window.is_window_hovered()).and_then(|at| self.hit(Self::at(at)));
        let button_hovered = self.pointer.is_some_and(|at| self.on_button(Self::at(at)));
        let active = window.is_window_active();

        let mut root = div()
            .id("clipboard")
            .size_full()
            .relative()
            .font_family(draw::FONT)
            .text_color(p.text)
            .capture_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_scroll(cx.listener(Self::scroll_wheel));
        if !self.glass {
            let solid = shellman_gpui::theme::to_rgba(glass_style(summon::RADIUS).solid);
            root = root.child(div().absolute().size_full().rounded(px(summon::RADIUS)).bg(solid).border_1().border_color(p.border));
        }
        let clear = self.any_unpinned && self.history_on;
        root = root.child(draw::header(&p, &layout, clear, hovered == Some(Hit::ClearAll)));
        root = root.child(draw::search(&p, &layout, &self.field));
        let mut search_item = AccessItem::new(id_of("search"), layout.search.ltwh(), Role::TextInput, PLACEHOLDER).focused(active);
        search_item.text = Some(self.query.clone());
        self.access.item(search_item);
        if clear {
            self.access.item(AccessItem::new(id_of("clear"), layout.clear.ltwh(), Role::Button, "Clear all unpinned items"));
        }

        if !self.history_on {
            let detail = "Turn it on to keep what you copy and paste it again with Win+V.";
            root = root.child(draw::empty(&p, &layout, "Clipboard history is off", detail, Some(("Turn on", button_hovered))));
            self.access.item(AccessItem::new(id_of("off"), layout.list.ltwh(), Role::Label, "Clipboard history is off"));
            self.access.item(AccessItem::new(id_of("turn-on"), draw::button_rect(&layout).ltwh(), Role::Button, "Turn on clipboard history"));
        } else if self.rows.is_empty() {
            let (title, detail) = if self.query.trim().is_empty() {
                ("Nothing copied yet", "What you copy shows here. Pick it to paste it again.")
            } else {
                ("Nothing found", "No item in the history has that text.")
            };
            root = root.child(draw::empty(&p, &layout, title, detail, None));
            self.access.item(AccessItem::new(id_of("empty"), layout.list.ltwh(), Role::Label, title));
        } else {
            let mut cards = Vec::new();
            let rows = std::mem::take(&mut self.rows);
            for i in layout.visible() {
                let item = &rows[i];
                let state = CardState {
                    selected: i == self.sel,
                    hovered: matches!(hovered, Some(Hit::Row(j) | Hit::Pin(j) | Hit::Delete(j)) if j == i),
                    pin_hovered: hovered == Some(Hit::Pin(i)),
                    delete_hovered: hovered == Some(Hit::Delete(i)),
                };
                let thumb = self.thumb(item);
                cards.push(draw::card(&p, &layout, i, item, state, thumb));
                let mut name = item.content.describe();
                if item.pinned {
                    name.push_str(", pinned");
                }
                let row = layout.row(i);
                self.access.item(AccessItem::new(id_of(("row", item.id)), row.ltwh(), Role::ListItem, name.clone()).selected(i == self.sel));
                let pin = if item.pinned { "Unpin" } else { "Pin" };
                self.access.item(AccessItem::new(id_of(("pin", item.id)), layout.pin(i).ltwh(), Role::Button, format!("{pin} {name}")));
                self.access.item(AccessItem::new(id_of(("delete", item.id)), layout.delete(i).ltwh(), Role::Button, format!("Delete {name}")));
            }
            self.rows = rows;
            let l = layout.list;
            root = root.child(div().absolute().left_0().top_0().size_full().child(
                div().absolute().left(px(0.0)).top(px(l.y)).w(px(width)).h(px(l.h)).overflow_hidden().child(
                    // The cards are placed in window coordinates; this shifts them back.
                    div().absolute().left_0().top(px(-l.y)).size_full().children(cards),
                ),
            ));
        }
        // Pictures no longer in the history let go of their previews.
        let live: std::collections::HashSet<u64> = self
            .shared
            .lock()
            .history
            .items()
            .iter()
            .filter_map(|i| if let crate::item::Content::Image(img) = &i.content { Some(img.pixels_hash) } else { None })
            .collect();
        let gone: Vec<u64> = self.thumbs.keys().copied().filter(|k| !live.contains(k)).collect();
        for k in gone {
            if let Some(t) = self.thumbs.remove(&k) {
                self.unused.push(t);
            }
        }
        self.access.publish((width, height), scale);
        root.into_any_element()
    }
}
