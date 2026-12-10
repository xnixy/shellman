//! The desktop's widgets (stage 2 of "Shelf + Widgets"): Today (date, weather, next events) and
//! Now playing, stacked top right of the primary monitor (or every monitor, as Settings ›
//! Desktop › "Show widgets on" says), each a real glass island following the glass slider.
//! Edit desktop… moves either anywhere on its monitor (`crate::arrange`); Now playing stays
//! under Today until it is moved away from there.
//!
//! They live in the shelf process: it already owns desktop-level glass windows per monitor that
//! sit under every app, never take the focus and step aside for a fullscreen app, and it follows
//! `desktop.json` live. Each widget gets one small window of its own per monitor (`view`), as
//! big as the widget at its tallest, never the monitor.
//!
//! Idle costs nothing: frames run when data arrives (the feeds worker and the media session wake
//! [`Widgets`]), when the pointer is over a widget, once a minute for the date and the "in 5 min"
//! chips, and once a second while something plays (its time and progress line), never while a
//! fullscreen app covers the monitor.

pub mod feeds;
pub mod icons;
pub mod model;
mod paint;
pub mod place;
mod view;

use crate::app::wake_fn;
use crate::arrange::{self, place as arrange_place, Item};
use crate::geom::{pos2, Rect};
use crate::{actions, displays, log, window};
use feeds::{CalConfig, Config, Feeds, WeatherConfig};
use gpui::{Context, RenderImage, WindowHandle};
use shellman_core::calendar::system::SystemClock;
use shellman_core::calendar::zone::Clock;
use shellman_core::monitors::Monitor;
use shellman_core::settings::desktop::DesktopSettings;
use shellman_core::system::media::{MediaWatch, NowPlaying};
use shellman_core::system::media_art::Art;
use shellman_gpui::surface::{self, Backdrop, Layer, SurfaceOptions};
use shellman_gpui::wake::{self, Waker};
use std::sync::Arc;
use std::time::Duration;
pub use view::WidgetView;

/// One widget's window on one monitor, as the widgets keep track of it.
struct Slot {
    device: String,
    /// Today or Now playing.
    kind: Item,
    title: String,
    hwnd: isize,
    handle: WindowHandle<WidgetView>,
    monitor: Monitor,
    placed: Option<arrange_place::WidgetPlacement>,
    shown: bool,
}

/// The widgets' state: their windows, their data and where it comes from.
pub struct Widgets {
    preview: bool,
    waker: Waker,
    /// Wakes the shelf, whose windows and bar follow a widget being arranged.
    pub shelf: Waker,
    slots: Vec<Slot>,
    /// The windows asked for and not made yet.
    opening: Vec<(String, Item)>,
    /// The monitors as last laid out.
    monitors: Vec<Monitor>,
    feeds: Option<Feeds>,
    media: Option<MediaWatch>,
    data: feeds::State,
    playing: Option<NowPlaying>,
    /// The art as an image, and the pixels it was made from.
    art: Option<(Arc<Art>, Arc<RenderImage>)>,
    clock: SystemClock,
    h24: bool,
    settings: DesktopSettings,
    /// The minute the clock and region were last read in.
    minute: i64,
}

/// What one widget window shows this time.
pub struct Frame {
    pub kind: Item,
    /// The island, in the window's points.
    pub island: Rect,
    /// The island on its monitor (monitor points), for arrange mode's drags.
    pub on_monitor: Rect,
    pub key: String,
    pub scale: f32,
    pub arranging: bool,
    pub selected: bool,
    pub today: Option<model::TodayModel>,
    pub playing: Option<model::NowModel>,
    pub art: Option<Arc<RenderImage>>,
}

/// What a widget window does this time: what it shows (None: nothing), whether it needs another
/// frame at once (placed at another scale, a drag on), and when it changes by itself next.
pub struct Out {
    pub frame: Option<Frame>,
    pub again: bool,
    pub tick: Option<Duration>,
}

fn now_utc() -> f64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// The tallest a widget of `kind` grows.
pub fn max_height(kind: Item) -> f32 {
    match kind {
        Item::Playing => place::playing_height(),
        _ => place::today_max(),
    }
}

impl Widgets {
    pub fn new(cx: &mut Context<Self>, preview: bool, shelf: Waker) -> Self {
        let waker = wake::waker(cx, |w: &mut Widgets, cx| {
            if w.take_data() {
                w.place_all();
            }
            cx.notify();
        });
        Self {
            preview,
            waker,
            shelf,
            slots: Vec::new(),
            opening: Vec::new(),
            monitors: Vec::new(),
            feeds: None,
            media: None,
            data: feeds::State::default(),
            playing: None,
            art: None,
            clock: SystemClock::new(),
            h24: shellman_core::system::region::read_intl().is_24h(),
            settings: DesktopSettings::default(),
            minute: 0,
        }
    }

    /// Follow the settings: start or stop the feeds and the media watch, and tell the feeds what
    /// to read. True when the windows must be laid out again (which monitors, or on/off).
    pub fn apply(&mut self, settings: &DesktopSettings, cx: &mut Context<Self>) -> bool {
        let shown = settings.widgets_shown();
        let relayout = shown != self.settings.widgets_shown()
            || settings.widgets.on != self.settings.widgets.on
            || settings.widgets.today != self.settings.widgets.today
            || settings.widgets.now_playing != self.settings.widgets.now_playing;
        let w = &settings.widgets;
        if shown && w.today {
            let waker = self.waker.clone();
            let feeds = self.feeds.get_or_insert_with(|| Feeds::start(wake_fn(&waker), |line| log::line(line)));
            let cal = &w.calendar;
            let fahrenheit = w.weather.units.fahrenheit(shellman_core::system::region::imperial());
            feeds.configure(Config {
                calendar: (!cal.username.trim().is_empty()).then(|| CalConfig {
                    server: cal.server.clone(),
                    username: cal.username.clone(),
                    hidden: cal.hidden.clone(),
                    saved: cal.saved,
                }),
                weather: w.weather.is_set().then(|| WeatherConfig { place: w.weather.place.clone(), lat: w.weather.lat, lon: w.weather.lon, fahrenheit }),
            });
        } else if self.feeds.take().is_some() {
            self.data = feeds::State::default();
        }
        if shown && w.now_playing {
            if self.media.is_none() {
                self.media = Some(MediaWatch::start(Arc::new(wake_fn(&self.waker))));
            }
        } else if self.media.take().is_some() {
            self.playing = None;
            self.art = None;
        }
        self.settings = settings.clone();
        cx.notify();
        relayout
    }

    /// The machine woke or the network came back: read again.
    pub fn refresh(&self) {
        if let Some(f) = &self.feeds {
            f.refresh();
        }
    }

    /// Bring the windows in line with the monitors and the settings.
    pub fn lay_out(&mut self, monitors: &[Monitor], cx: &mut Context<Self>) {
        self.monitors = monitors.to_vec();
        let want: Vec<Monitor> = if self.settings.widgets_shown() { displays::targets(self.settings.widgets.on, monitors) } else { Vec::new() };
        let names: Vec<&str> = want.iter().map(|m| m.device.as_str()).collect();
        log::line(format!("widgets on: {}", if names.is_empty() { "none".to_owned() } else { names.join(", ") }));
        let w = &self.settings.widgets;
        let kinds: Vec<Item> = [(w.today, Item::Today), (w.now_playing, Item::Playing)].into_iter().filter(|k| k.0).map(|k| k.1).collect();
        let (kept, gone): (Vec<Slot>, Vec<Slot>) =
            std::mem::take(&mut self.slots).into_iter().partition(|s| kinds.contains(&s.kind) && want.iter().any(|m| m.device == s.device));
        self.slots = kept;
        for s in gone {
            close(s, cx);
        }
        for m in want {
            for kind in &kinds {
                match self.slots.iter_mut().find(|s| s.device == m.device && s.kind == *kind) {
                    Some(s) => {
                        s.monitor = m.clone();
                        s.placed = None;
                    }
                    None if self.opening.contains(&(m.device.clone(), *kind)) => {}
                    None => self.open(m.clone(), *kind, cx),
                }
            }
        }
        self.place_all();
        cx.notify();
    }

    /// Opens a widget's window on its monitor (hidden until placed), with the shelf windows'
    /// manners. The window is made once the widgets are out of their update (a new window draws
    /// at once, and its frame reads them); they are laid out again when it is there.
    fn open(&mut self, monitor: Monitor, kind: Item, cx: &mut Context<Self>) {
        let device = monitor.device.clone();
        self.opening.push((device.clone(), kind));
        let name = if kind == Item::Playing { "playing" } else { "today" };
        // Never the shelf's own title, which is how the desktop finds the shelf.
        let title = format!("{} {name} {device}", shellman_core::desktop_menu::shelf_title());
        let widgets = cx.entity();
        let preview = self.preview;
        cx.defer(move |cx| {
            let s = if monitor.scale.is_finite() && monitor.scale > 0.0 { monitor.scale } else { 1.0 };
            let px = |v: f32| (v * s).round() as i32;
            let opts = SurfaceOptions {
                title: &title,
                // Made on its own monitor, so it never appears elsewhere first.
                rect: [monitor.work.left, monitor.work.top, px(place::WIDTH + 2.0 * crate::geometry::SHADOW), px(max_height(kind) + 2.0 * crate::geometry::SHADOW)],
                layer: if preview { Layer::Top } else { Layer::Bottom },
                no_activate: true,
                show: false,
                backdrop: Backdrop::Transparent,
            };
            let view_widgets = widgets.clone();
            let title_made = title.clone();
            let build = move |window: &mut gpui::Window, cx: &mut Context<WidgetView>, hwnd: isize| {
                if !preview && hwnd != 0 {
                    window::prepare_other(hwnd);
                }
                WidgetView::new(view_widgets, hwnd, kind, window, cx)
            };
            surface::open_surface(cx, opts, build, move |made, cx| {
                let title = title_made;
                let slot = match made {
                    Ok(handle) => {
                        let hwnd = handle.update(cx, |v, _, _| v.hwnd()).unwrap_or(0);
                        log::line(format!("window for {title}"));
                        Some(Slot { device: device.clone(), kind, title, hwnd, handle, monitor, placed: None, shown: false })
                    }
                    Err(e) => {
                        log::line(format!("could not open {title}: {e}"));
                        None
                    }
                };
                widgets.update(cx, |w, cx| {
                    w.opening.retain(|o| *o != (device.clone(), kind));
                    if let Some(slot) = slot {
                        w.slots.push(slot);
                        // Kept if still wanted, and placed.
                        let monitors = w.monitors.clone();
                        w.lay_out(&monitors, cx);
                    }
                });
            });
        });
    }

    /// Take in what the feeds and the media session have; true when anything came.
    fn take_data(&mut self) -> bool {
        let mut any = false;
        if let Some(state) = self.feeds.as_mut().and_then(Feeds::take) {
            self.data = state;
            any = true;
        }
        if let Some(now) = self.media.as_ref().and_then(MediaWatch::take) {
            match now.as_ref().and_then(|n| n.art.clone()) {
                Some(a) if !self.art.as_ref().is_some_and(|(b, _)| Arc::ptr_eq(&a, b)) => {
                    self.art = art_image(&a).map(|img| (a, img));
                }
                Some(_) => {}
                None => self.art = None,
            }
            self.playing = now;
            any = true;
        }
        any
    }

    /// What the widgets show now.
    fn models(&mut self) -> (Option<model::TodayModel>, Option<model::NowModel>) {
        let now = now_utc();
        let minute = (now / 60.0) as i64;
        if minute != self.minute {
            self.minute = minute;
            self.clock = SystemClock::new();
            self.h24 = shellman_core::system::region::read_intl().is_24h();
        }
        let w = &self.settings.widgets;
        let clock = &self.clock;
        let offset = |t: i64| clock.local_offset(t);
        let today = w.today.then(|| model::today(&self.data, !w.calendar.username.trim().is_empty(), now as i64, &offset, self.h24));
        let playing = if w.now_playing { self.playing.as_ref().map(|n| model::now_playing(n, now)) } else { None };
        (today, playing)
    }

    /// Where both widgets of monitor `m` are now (monitor points): each window draws its own,
    /// Now playing under Today needs Today's height, and neither may lie over the shelf. While
    /// arranging, Now playing shows a stand-in when nothing plays, so it can be moved.
    fn rects(&self, m: &Monitor, today: Option<&model::TodayModel>, playing: bool) -> (Option<Rect>, (Option<Rect>, Option<Rect>)) {
        let key = arrange_place::key(m);
        let work = arrange_place::work(m);
        let today_h = today.map(|t| place::today_height(t.shape()));
        let playing_h = (playing || (arrange::active() && self.settings.widgets.now_playing)).then(place::playing_height);
        let a = arrange::arrangement(&self.settings, &key);
        let edge = arrange::edge(&self.settings);
        let shelf = arrange::shelf_on(&self.settings, m, edge, a.shelf);
        (shelf, arrange_place::widgets(work, shelf, &a, today_h, playing_h))
    }

    /// Put slot `i`'s window where its widget is to be; shown the first time.
    fn place_slot(&mut self, i: usize, want: Option<arrange_place::WidgetPlacement>) {
        let preview = self.preview;
        let s = &mut self.slots[i];
        let Some(p) = want else {
            s.placed = None;
            return;
        };
        if s.placed == Some(p) {
            return;
        }
        if s.hwnd != 0 {
            window::place(s.hwnd, p.rect);
        }
        s.placed = Some(p);
        if !s.shown && s.hwnd != 0 {
            s.shown = true;
            window::show(s.hwnd, preview, shellman_gpui::motion::PANEL);
        }
    }

    /// Place every window for what its widget shows now (a hidden window draws no frames, so its
    /// first placing cannot wait for one).
    pub fn place_all(&mut self) {
        let (today, playing) = self.models();
        for i in 0..self.slots.len() {
            let (m, kind) = (self.slots[i].monitor.clone(), self.slots[i].kind);
            let (_, (t, p)) = self.rects(&m, today.as_ref(), playing.is_some());
            let island = if kind == Item::Today { t } else { p };
            let want = island.and_then(|r| arrange_place::widget_window(&m, r, max_height(kind)));
            self.place_slot(i, want);
        }
    }

    /// The frame of the widget window `hwnd` at `scale`: follow a drag of it, place it, and say
    /// what it shows.
    pub fn frame_of(&mut self, hwnd: isize, scale: f32) -> Out {
        let none = Out { frame: None, again: false, tick: None };
        let Some(i) = self.slots.iter().position(|s| s.hwnd == hwnd) else { return none };
        let (today, playing) = self.models();
        let arranging = arrange::active();
        let (m, kind) = (self.slots[i].monitor.clone(), self.slots[i].kind);
        let key = arrange_place::key(&m);
        let work = arrange_place::work(&m);
        let mut again = false;
        if arranging {
            if let Some(moved) = arrange::dragged(&key, kind) {
                let (shelf, (t, p)) = self.rects(&m, today.as_ref(), playing.is_some());
                let tied = arrange::arrangement(&self.settings, &key).playing.is_none();
                let others = arrange::targets(kind, shelf, t, p, tied);
                arrange::store_widget(&key, kind, arrange_place::snap_widget(moved, work, &others), work);
                again = true;
            }
            again |= arrange::dragging();
        }
        let (_, (t, p)) = self.rects(&m, today.as_ref(), playing.is_some());
        let island = if kind == Item::Today { t } else { p };
        if arranging {
            if let Some(r) = island {
                arrange::report(arrange::Piece { key: key.clone(), item: kind, display: arrange_place::display_name(&m), rect: r, work });
            }
        }
        let want = island.and_then(|r| arrange_place::widget_window(&m, r, max_height(kind)));
        self.place_slot(i, want);
        // Above the apps while arranging; at desktop level otherwise.
        if !self.preview {
            window::set_raised(hwnd, arranging);
        }
        // Laid out only at the scale of the monitor it was placed on.
        let placed = self.slots[i].placed.filter(|p| (p.scale - scale).abs() < 0.01);
        again |= self.slots[i].placed.is_some() && placed.is_none();
        let shown = placed.is_some() && island.is_some() && (arranging || !window::covered(hwnd));
        let (Some(p), Some(on_monitor), true) = (placed, island, shown) else {
            return Out { frame: None, again, tick: None };
        };
        let tick = if playing.as_ref().is_some_and(|p| p.playing) { Duration::from_secs(1) } else { shellman_core::system::clock::until_next_minute() };
        let frame = Frame {
            kind,
            island: Rect::from_min_size(pos2(p.origin.x, p.origin.y), on_monitor.size()),
            on_monitor,
            selected: arranging && arrange::is_selected(&key, kind),
            key,
            scale: m.scale,
            arranging,
            today: if kind == Item::Today { today } else { None },
            playing: if kind == Item::Playing { playing } else { None },
            art: self.art.as_ref().map(|(_, img)| img.clone()),
        };
        Out { frame: Some(frame), again, tick: Some(tick) }
    }

    /// What the pointer asked for on a widget (nothing while arranging: the widgets are pieces
    /// to drag then).
    pub fn event(&mut self, e: paint::Event) {
        if arrange::active() {
            return;
        }
        match e {
            paint::Event::Media(a) => {
                if let Some(m) = &self.media {
                    m.act(a);
                }
            }
            paint::Event::Settings => actions::settings("desktop"),
        }
    }
}

/// A window goes (its monitor or its widget did): its glass first, then its manners.
fn close(s: Slot, cx: &mut Context<Widgets>) {
    if s.hwnd != 0 {
        window::forget(s.hwnd);
    }
    let _ = s.handle.update(cx, |v, window, _| {
        v.close();
        window.remove_window();
    });
    log::line(format!("closed {}", s.title));
}

/// The media session's art (straight RGBA, square) as an image GPUI draws.
fn art_image(a: &Art) -> Option<Arc<RenderImage>> {
    let side = a.side as usize;
    if side == 0 || a.rgba.len() != side * side * 4 {
        return None;
    }
    let mut bgra = a.rgba.clone();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(a.side, a.side, bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn art_turns_into_an_image_only_when_whole() {
        let a = Art { side: 2, rgba: vec![255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 1, 2, 3, 4] };
        let img = art_image(&a).expect("an image");
        assert_eq!(img.size(0).width.0, 2);
        // Blue and red trade places: GPUI's images are BGRA.
        assert_eq!(&img.as_bytes(0).unwrap()[..4], &[0, 0, 255, 255]);
        assert!(art_image(&Art { side: 3, rgba: vec![0; 8] }).is_none());
        assert!(art_image(&Art { side: 0, rgba: vec![] }).is_none());
    }
}
