//! The control centre window: the modules top to bottom, live while the panel shows.
//!
//! Each module keeps its last known state while the panel is hidden, so a summon paints at once;
//! its watcher starts with the showing and brings fresh readings within moments. Hiding drops
//! every watcher (and the outside-click hook), so a hidden panel uses no CPU at all. Everything
//! that happens off the UI thread (a reading, a summon, a click outside, a screen reader) wakes
//! the view through one `Waker`; nothing polls.

use crate::power_menu::PowerMenu;
use crate::settings_page;
use crate::summon::{self, Shared};
use crate::views::kit::{self, Target, Ui, FONT, GAP, R};
use crate::views::{connect, display::DisplayView, footer, island, media::MediaView, sound::SoundView};
use gpui::{
    div, font, px, App, Context, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, Subscription, Task,
    TextRun, Window,
};
use shellman_core::outside;
use shellman_core::system::audio_watch::SoundWatch;
use shellman_core::system::brightness::BrightnessWatch;
use shellman_core::system::live::Wake;
use shellman_core::system::media::MediaWatch;
use shellman_core::system::power::{self, Action};
use shellman_core::system::radios::{Connectivity, ConnectivityWatch};
use shellman_core::system::status::{self, Battery};
use shellman_core::watch::Watcher;
use shellman_gpui::access::Access;
use shellman_gpui::surface::{self, glass_style, GlassPanel};
use shellman_gpui::theme::Palette;
use shellman_gpui::wake::Waker;
use shellman_ui::appearance::{self, Appearance};
use shellman_ui::glass::Island;
use shellman_ui::theme::{self, window_style::ThemeChoice};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// If the window has no keyboard focus this long after appearing, ask for it again.
const FOCUS_RETRY: Duration = Duration::from_millis(250);

/// `SHELLMAN_FORCE_LIGHT` (or the preview's `--light`): the light palette, whatever Windows says.
pub static FORCE_LIGHT: AtomicBool = AtomicBool::new(false);

/// What runs only while the panel shows.
struct Live {
    sound: SoundWatch,
    connectivity: ConnectivityWatch,
    brightness: BrightnessWatch,
    media: MediaWatch,
}

pub struct Control {
    hwnd: isize,
    /// `--gpui-preview`: sample data, nothing live, and nothing done to the system.
    preview: bool,
    /// The panel's rounded glass (None only without a window handle).
    panel: Option<GlassPanel>,
    shared: Arc<Shared>,
    waker: Waker,
    access: Access,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    look: Appearance,
    look_watch: Watcher,
    live: Option<Live>,
    showing: bool,
    net: Connectivity,
    sound: SoundView,
    display: DisplayView,
    media: MediaView,
    battery: Option<Battery>,
    power: PowerMenu,
    /// Updates are waiting for a restart (read off the UI thread at every showing).
    restart_pending: Arc<AtomicBool>,
    /// Whether the tiles may open Settings pages: asked at every showing (see `settings_page`).
    links: bool,
    /// The showing this view last saw, whether the window has had the focus since, and when it
    /// appeared.
    seen_shown: u32,
    had_focus: bool,
    shown_at: Instant,
    /// The window should take the keyboard focus into the view at the next frame.
    want_focus: bool,
    /// What has the keyboard focus, whether its ring shows, and what Tab went through last frame.
    focus: Option<Target>,
    ring: bool,
    order: Vec<Target>,
    /// Where the island was last frame, in the window's points: a press outside it is a click away.
    island: R,
    focus_timer: Option<Task<()>>,
    power_timer: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Control {
    /// The view for the window `hwnd`. `waker` wakes this view (see `on_wake`).
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        hwnd: isize,
        shared: Arc<Shared>,
        waker: Waker,
        panel: Option<GlassPanel>,
        look: Appearance,
        preview: bool,
    ) -> Self {
        let look_watch = Watcher::notify(waker.as_fn());
        if let Some(dir) = appearance::file().and_then(|f| f.parent().map(|p| p.to_path_buf())) {
            look_watch.set_dirs(vec![dir]);
        }
        let subscriptions = vec![
            // Focus lost after having had it hides the panel.
            cx.observe_window_activation(window, |this: &mut Self, window, cx| {
                if !this.showing {
                    return;
                }
                if window.is_window_active() {
                    this.had_focus = true;
                } else if this.had_focus && !this.preview {
                    this.hide(cx);
                }
            }),
            // Windows switched between light and dark.
            cx.observe_window_appearance(window, |this: &mut Self, _, cx| {
                this.apply_look();
                cx.notify();
            }),
        ];
        Self {
            hwnd,
            preview,
            panel,
            access: Access::attach(hwnd, "shellman control centre", waker.clone()),
            shared,
            waker,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            look,
            look_watch,
            live: None,
            showing: false,
            net: Connectivity::default(),
            sound: SoundView::default(),
            display: DisplayView::default(),
            media: MediaView::default(),
            battery: None,
            power: PowerMenu::default(),
            restart_pending: Arc::new(AtomicBool::new(false)),
            links: false,
            seen_shown: 0,
            had_focus: false,
            shown_at: Instant::now(),
            want_focus: false,
            focus: None,
            ring: false,
            order: Vec::new(),
            island: R::default(),
            focus_timer: None,
            power_timer: None,
            _subscriptions: subscriptions,
        }
    }

    /// Something happened off the UI thread: a summon, a hide request, a click outside, a new
    /// reading, the shared look changed, a screen reader asked.
    pub fn on_wake(&mut self, cx: &mut Context<Self>) {
        if !self.look_watch.poll().is_empty() {
            let look = Appearance::load_or(self.look);
            if look != self.look {
                self.look = look;
                self.apply_look();
            }
        }
        let shown = self.shared.shown_count();
        if shown != self.seen_shown {
            self.seen_shown = shown;
            self.opened(cx);
        }
        if self.showing {
            if !self.preview && outside::take_click() {
                self.shared.closed_by_click();
                self.hide(cx);
            } else if self.shared.take_hide_request() {
                self.hide(cx);
            }
        }
        if let Some(live) = &self.live {
            if let Some(n) = live.connectivity.take() {
                self.net = n;
            }
            self.sound.take(&live.sound);
            self.display.take(&live.brightness);
            self.media.take(&live.media);
        }
        cx.notify();
    }

    /// The panel just appeared: start listening.
    fn opened(&mut self, cx: &mut Context<Self>) {
        self.showing = true;
        self.had_focus = false;
        self.shown_at = Instant::now();
        self.want_focus = true;
        if !self.preview {
            // A preview keeps the focus `--focus` gave it.
            self.focus = None;
            self.ring = false;
        }
        // High contrast and the light or dark mode may have changed while hidden.
        theme::env::refresh();
        self.apply_look();
        // One wake-up to check that focus arrived; no repeating timer.
        self.focus_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(FOCUS_RETRY + Duration::from_millis(10)).await;
            let _ = this.update(cx, |this, _| this.retry_focus());
        }));
        if self.preview {
            return;
        }
        self.battery = status::battery();
        self.links = settings_page::available();
        // The update manager takes ~0.2 s to start: ask on a worker, keep the last answer meanwhile.
        let (pending, waker) = (self.restart_pending.clone(), self.waker.clone());
        std::thread::spawn(move || {
            let now = shellman_core::system::updates::restart_pending();
            if pending.swap(now, Ordering::Relaxed) != now {
                waker.wake();
            }
        });
        let wake: Wake = Arc::new(self.waker.as_fn());
        self.live = Some(Live {
            sound: SoundWatch::start(wake.clone()),
            connectivity: ConnectivityWatch::start(wake.clone()),
            brightness: BrightnessWatch::start(wake.clone()),
            media: MediaWatch::start(wake),
        });
        outside::start(self.waker.as_fn());
    }

    /// The window has not had the focus since it appeared: ask once more.
    fn retry_focus(&mut self) {
        if self.showing && !self.had_focus && self.shown_at.elapsed() < FOCUS_RETRY * 2 {
            summon::refocus(self.hwnd);
        }
    }

    /// Out of sight, and nothing left running. A preview ends instead.
    fn hide(&mut self, cx: &mut Context<Self>) {
        if self.preview {
            cx.quit();
            return;
        }
        self.showing = false;
        summon::hide(self.hwnd, &self.shared);
        outside::stop();
        self.focus_timer = None;
        // The rest once it has faded away (it shows until then), unless summoned again.
        shellman_gpui::motion::after_leave(cx, shellman_gpui::motion::FLYOUT, |this, cx| {
            if this.showing {
                return;
            }
            this.live = None;
            this.power = PowerMenu::default();
            this.power_timer = None;
            this.sound.collapse();
            this.focus = None;
            this.ring = false;
            cx.notify();
        });
    }

    /// The shared look, in the light or dark mode it asks for.
    fn apply_look(&self) {
        self.look.apply_headless();
        let light = FORCE_LIGHT.load(Ordering::Relaxed)
            || match self.look.theme {
                ThemeChoice::Light => true,
                ThemeChoice::Dark => false,
                ThemeChoice::Custom => !self.look.custom_theme.is_dark(),
                ThemeChoice::Windows => shellman_gpui::detect_windows_light_mode(),
            };
        theme::set_light(light);
    }

    /// A click (or a screen reader's) on `t`: the focus goes there, without its ring.
    pub fn click(&mut self, t: Target, _window: &mut Window, cx: &mut Context<Self>) {
        self.focus = Some(t);
        self.ring = false;
        self.activate(t, cx);
    }

    /// A right click on `t`: a tile (or its chip) opens its Settings page.
    pub fn secondary(&mut self, t: Target, cx: &mut Context<Self>) {
        if let Target::Tile(i) | Target::Chip(i) = t {
            self.open_tile(i);
            cx.notify();
        }
    }

    /// What `t` does, from a click, Enter or Space.
    fn activate(&mut self, t: Target, cx: &mut Context<Self>) {
        let live = self.live.as_ref();
        match t {
            Target::Settings => self.leave_for(&[], cx),
            Target::Lock => self.power_action(Action::Lock, cx),
            Target::Sleep => self.power_action(Action::Sleep, cx),
            Target::Power => {
                self.power.toggle();
                self.power_timer = None;
            }
            Target::Choice(action) => {
                if let Some(action) = self.power.press(action, Instant::now()) {
                    self.power_action(action, cx);
                    return;
                }
                self.arm_timer(cx);
            }
            Target::Tile(i) => self.open_tile(i),
            Target::Chip(i) => {
                let toggle = connect::tiles(&self.net).get(i).and_then(|t| t.toggle);
                if let Some(toggle) = toggle {
                    connect::assume(&mut self.net, toggle);
                    if let Some(live) = live {
                        match toggle {
                            connect::Toggle::Radio(kind, on) => live.connectivity.set(kind, on),
                            connect::Toggle::Focus(on) => live.connectivity.set_focus(on),
                        }
                    }
                }
            }
            Target::Mute => self.sound.toggle_mute(live.map(|l| &l.sound)),
            Target::Output(i) => self.sound.pick_output(i, live.map(|l| &l.sound)),
            Target::Mic => self.sound.toggle_mic(live.map(|l| &l.sound)),
            // Our own settings app, on that page; it takes the focus and the panel closes.
            Target::SoundLink => self.leave_for(&["--page", "sound"], cx),
            Target::DisplayLink => self.leave_for(&["--page", "display"], cx),
            Target::Media(action) => self.media.act(action, live.map(|l| &l.media)),
            Target::Volume | Target::Brightness(_) => {}
        }
        cx.notify();
    }

    /// Tile `i`'s Settings page. The panel stays: Settings closes it by taking the focus, if it
    /// opens at all.
    fn open_tile(&mut self, i: usize) {
        let page = connect::tiles(&self.net).get(i).map(|t| t.page);
        if let Some(page) = page.filter(|p| settings_page::can_open(p, self.links)) {
            if !self.preview {
                settings_page::open(page);
            }
        }
    }

    /// Hide, and open shellman's Settings with `args`.
    fn leave_for(&mut self, args: &[&str], cx: &mut Context<Self>) {
        let preview = self.preview;
        self.hide(cx);
        if !preview {
            shellman_core::sibling::start_with("settings", args);
        }
    }

    /// Hide, then lock, sleep, restart and the rest.
    fn power_action(&mut self, action: Action, cx: &mut Context<Self>) {
        let preview = self.preview;
        self.hide(cx);
        if !preview {
            perform_later(action);
        }
    }

    /// One wake-up when the armed power choice runs out, to disarm it on time.
    fn arm_timer(&mut self, cx: &mut Context<Self>) {
        self.power_timer = self.power.deadline().map(|deadline| {
            let wait = deadline.saturating_duration_since(Instant::now());
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(wait).await;
                let _ = this.update(cx, |this, cx| {
                    this.power.expire(Instant::now());
                    cx.notify();
                });
            })
        });
    }

    /// A slider moved to `v`: `held` while the pointer drags it, not for a key.
    pub fn slide(&mut self, t: Target, v: f32, held: bool, cx: &mut Context<Self>) {
        let live = self.live.as_ref();
        match t {
            Target::Volume => self.sound.slide(v, live.map(|l| &l.sound)),
            Target::Brightness(i) => self.display.slide(i, v, live.map(|l| &l.brightness)),
            _ => return,
        }
        if !held {
            self.release();
        }
        cx.notify();
    }

    /// The pointer let go: a dragged slider keeps its level until the next reading.
    pub fn release(&mut self) -> bool {
        let sound = self.sound.release();
        self.display.release() || sound
    }

    fn slider_value(&self, t: Target) -> f32 {
        match t {
            Target::Volume => self.sound.shown(),
            Target::Brightness(i) => self.display.shown(i),
            _ => 0.0,
        }
    }

    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = ev.keystroke.key.as_str();
        match key {
            "escape" => self.hide(cx),
            "tab" => {
                self.focus = next_focus(&self.order, self.focus, ev.keystroke.modifiers.shift);
                self.ring = true;
                cx.notify();
            }
            "enter" | "space" => {
                if let Some(t) = self.focus.filter(|t| !t.is_slider()) {
                    self.ring = true;
                    self.activate(t, cx);
                }
            }
            _ => {
                if let Some(t) = self.focus.filter(|t| t.is_slider()) {
                    if let Some(v) = shellman_gpui::slider::step(self.slider_value(t), key) {
                        self.ring = true;
                        self.slide(t, v, false, cx);
                    }
                }
            }
        }
        let _ = window;
    }

    /// The modules, top to bottom, on one island.
    fn modules(&self, ui: &mut Ui, cx: &mut Context<Self>, battery_w: Option<f32>) {
        let battery = self.battery.zip(battery_w);
        let restart_pending = self.restart_pending.load(Ordering::Relaxed);
        footer::header_row(ui, cx, battery, &self.power, restart_pending);
        if connect::has_tiles(&self.net) {
            separator(ui);
            connect::show(ui, cx, &self.net, self.links);
        }
        if self.sound.sound.volume.is_some() {
            separator(ui);
            self.sound.show(ui, cx);
        }
        if !self.display.screens.is_empty() {
            separator(ui);
            self.display.show(ui, cx);
        }
        if self.media.now.is_some() {
            separator(ui);
            self.media.show(ui, cx);
        }
    }

    /// Sample data for `--gpui-preview`: every module, as on a laptop with media playing.
    pub fn sample(&mut self, power_open: bool, expanded: bool, focus: bool) {
        use shellman_core::system::audio::{Output, Sound, Volume};
        use shellman_core::system::brightness::{Kind, Screen};
        use shellman_core::system::media::NowPlaying;
        use shellman_core::system::media_art::Art;
        use shellman_core::system::radios::Switch;
        use shellman_core::system::status::Network;
        self.net = Connectivity {
            wifi: Some(Switch::On),
            wifi_name: Some("Home".into()),
            bluetooth: Some(Switch::Off),
            network: Some(Network::Internet),
            network_name: Some("Home".into()),
            focus: Some(false),
        };
        let outputs = vec![
            Output { id: "speakers".into(), name: "Speakers (Realtek(R) Audio)".into() },
            Output { id: "headphones".into(), name: "Headphones (USB Audio)".into() },
        ];
        self.sound.sound = Sound {
            volume: Some(Volume { level: 0.62, muted: false }),
            outputs,
            default_output: Some("speakers".into()),
            mic_muted: Some(true),
        };
        if expanded {
            self.sound.expand();
        }
        self.display.screens = vec![
            Screen { id: r"\\.\DISPLAY1".into(), name: "Built-in display".into(), percent: 70, kind: Kind::Monitor },
            Screen { id: r"\\.\DISPLAY2".into(), name: "XG32".into(), percent: 40, kind: Kind::Hdr },
        ];
        let side = 48u32;
        let rgba = (0..side * side)
            .flat_map(|i| {
                let (x, y) = (i % side, i / side);
                [(x * 5) as u8, (y * 5) as u8, 180, 255]
            })
            .collect();
        self.media.set(Some(NowPlaying {
            title: "Gymnopédie No. 1".into(),
            artist: "Erik Satie".into(),
            playing: true,
            can_previous: true,
            can_next: false,
            can_toggle: true,
            art: Some(Arc::new(Art { side, rgba })),
            ..Default::default()
        }));
        self.battery = Some(Battery { percent: 76, charging: true });
        self.links = true;
        if power_open {
            self.power.toggle();
        }
        if focus {
            self.focus = Some(Target::Chip(0));
            self.ring = true;
        }
    }
}

impl Focusable for Control {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for Control {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.want_focus) {
            window.focus(&self.focus_handle, cx);
        }
        // A screen reader moved to one of the controls: the keyboard focus follows.
        if let Some(id) = self.access.take_focus() {
            if let Some(&t) = self.order.iter().find(|t| t.id() == id) {
                self.focus = Some(t);
                self.ring = true;
            }
        }
        // SHELLMAN_FORCE_LIGHT and Windows' mode are applied with the look; this only reads them.
        let p = Palette::current();
        self.power.expire(Instant::now());
        let composed = self.panel.as_ref().is_some_and(GlassPanel::composed);
        if let Some(panel) = &self.panel {
            panel.set_style(glass_style(island::RADIUS));
        }
        let size = window.viewport_size();
        let view = (f32::from(size.width), f32::from(size.height));
        let scale = window.scale_factor();
        let scroll_y = f32::from(self.scroll.offset().y);
        let battery_w = self.battery.map(|b| text_width(window, &format!("{}%", b.percent), kit::SMALL));

        let pad = island::PAD;
        let mut ui = Ui::new(p, pad, (view.0 - 2.0 * pad).max(1.0), pad, GAP, self.focus, self.ring, self.access.listening(), scroll_y);
        self.modules(&mut ui, cx, battery_w);
        let content_h = ui.last_bottom + pad;
        self.order = std::mem::take(&mut ui.order);

        // The window is the island, hanging from its top; it is let out once it has its size.
        let visible = island::visible(view, content_h, scroll_y);
        self.island = visible.unwrap_or_default();
        if self.showing {
            summon::fit(self.hwnd, &self.shared, content_h);
            if summon::reveal(self.hwnd, &self.shared, view, scale) {
                window.request_animation_frame();
            }
            if let Some(panel) = &self.panel {
                let islands: Vec<Island> = visible.map(|r| Island::at(r.ltwh(), island::RADIUS)).into_iter().collect();
                panel.set_islands(&islands, scale);
            }
        }
        for item in std::mem::take(&mut ui.items) {
            self.access.item(item);
        }
        self.access.publish(view, scale);

        // Without composed glass the island paints its own solid fill, under all this.
        let solid = visible
            .filter(|_| !composed)
            .map(|r| surface::solid_islands(&[Island::at(r.ltwh(), island::RADIUS)], &glass_style(island::RADIUS)))
            .unwrap_or_default();
        div()
            .id("control")
            .size_full()
            .relative()
            .font_family(FONT)
            .text_color(p.text)
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(Self::key))
            // A press beside the island is a click away.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _, cx| {
                    let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
                    if this.showing && !this.island.contains(x, y) && !this.preview {
                        this.shared.closed_by_click();
                        this.hide(cx);
                    }
                }),
            )
            .children(solid)
            .child(
                div()
                    .id("scroll")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(div().relative().w(px(view.0)).h(px(content_h)).children(ui.elements)),
            )
    }
}

/// A hairline between modules.
fn separator(ui: &mut Ui) {
    let r = ui.alloc(1.0);
    ui.add(kit::at(r).bg(ui.p.border));
}

/// How wide `text` is in the panel's font at `size` points.
fn text_width(window: &Window, text: &str, size: f32) -> f32 {
    let run = TextRun {
        len: text.len(),
        font: font(FONT),
        color: gpui::black(),
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    f32::from(window.text_system().shape_line(text.to_owned().into(), px(size), &[run], None).width)
}

/// Where Tab (or Shift+Tab, `back`) goes from `current` among `order`, round and round.
pub fn next_focus(order: &[Target], current: Option<Target>, back: bool) -> Option<Target> {
    if order.is_empty() {
        return None;
    }
    let n = order.len();
    let at = current.and_then(|c| order.iter().position(|t| *t == c));
    let i = match (at, back) {
        (None, false) => 0,
        (None, true) => n - 1,
        (Some(i), false) => (i + 1) % n,
        (Some(i), true) => (i + n - 1) % n,
    };
    Some(order[i])
}

/// Lock, sleep and the rest, once the panel is gone, so it is not the last thing on screen.
fn perform_later(action: Action) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(150));
        power::perform(action);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_goes_round_both_ways() {
        let order = [Target::Settings, Target::Lock, Target::Power];
        assert_eq!(next_focus(&order, None, false), Some(Target::Settings));
        assert_eq!(next_focus(&order, None, true), Some(Target::Power));
        assert_eq!(next_focus(&order, Some(Target::Power), false), Some(Target::Settings));
        assert_eq!(next_focus(&order, Some(Target::Settings), true), Some(Target::Power));
        // A focus that is gone (the list folded) starts over.
        assert_eq!(next_focus(&order, Some(Target::Mic), false), Some(Target::Settings));
        assert_eq!(next_focus(&[], None, false), None);
    }
}
