//! Task View's life: open with every app window on show, keep up while windows open, close or
//! change, and go away by switching, Esc, a click beside the tiles, Win+Tab again, or losing the
//! foreground.
//!
//! While out of sight it holds no previews and no window watcher, and draws nothing. Everything
//! that wakes it (the summon thread, the window watcher, app names, the appearance file, a screen
//! reader) goes through one `Waker`, and each wake is one render that reads what changed.

use crate::layout::{self, vec2, Dir, Layout, Vec2};
use crate::select;
use crate::summon::{self, Shared};
use crate::view::{self, Action, Focus};
use gpui::{
    div, Context, FocusHandle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render,
    StatefulInteractiveElement, Styled, Subscription, Task, Window, WindowBackgroundAppearance,
};
use shellman_core::live_thumb::{fit, LiveThumb, PxRect};
use shellman_core::watch::Watcher;
use shellman_core::winlist::{AppWindow, WindowList, WindowWatcher};
use shellman_gpui::access::Access;
use shellman_gpui::icons::GpuiIcons;
use shellman_gpui::surface::{backdrop_for, Backdrop};
use shellman_gpui::wake::{self, Waker};
use shellman_gpui::Palette;
use shellman_ui::appearance::{self, Appearance};
use shellman_ui::theme;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    IsIconic, IsWindow, PostMessageW, SetForegroundWindow, ShowWindowAsync, SW_RESTORE, WM_CLOSE,
};

/// While showing, how often to look for listed windows that are gone.
const GONE_CHECK: Duration = Duration::from_secs(1);
/// After showing, how long to wait for the foreground before "lost focus" means anything.
const FOCUS_GRACE: Duration = Duration::from_millis(400);

pub struct TaskView {
    hwnd: isize,
    /// `--gpui-preview`: sample windows in a window of its own, no summons, no foreground.
    preview: bool,
    shared: Arc<Shared>,
    list: WindowList,
    /// App icons; the workers wake the view as each comes in.
    icons: GpuiIcons,
    seen_shown: u32,
    open: Option<Open>,
    waker: Waker,
    focus_handle: FocusHandle,
    access: Access,
    palette: Palette,
    look: Appearance,
    look_watch: Watcher,
    /// The backdrop the window has now.
    backdrop: Backdrop,
    /// Read the theme again before drawing (the appearance file or Windows' mode changed).
    restyle: bool,
    /// The tile under the pointer.
    hover: Option<isize>,
    /// A render asked for at a time (a preview placed too early, an icon loading).
    soon: Option<(Instant, Task<()>)>,
    _instance: Option<summon::Instance>,
    _subscriptions: Vec<Subscription>,
}

struct Open {
    windows: Vec<AppWindow>,
    apps: Vec<String>,
    /// One per window, in the same order; None where the compositor won't preview it.
    previews: Vec<Option<LiveThumb>>,
    /// None in the preview, whose windows are made up.
    watcher: Option<WindowWatcher>,
    sel: usize,
    focus: Option<Focus>,
    /// The selection moved by key: give its tile the keyboard focus (and the screen reader).
    refocus: bool,
    more: usize,
    /// The screen size in points the list was cut for (`fill`).
    filled_for: Vec2,
    /// The screen size in points the layout was made for.
    laid_for: Option<Vec2>,
    /// What the previews were last placed for: the screen size in points, pixels per point and
    /// the window's real client size in pixels.
    placed_for: Option<(Vec2, f32, (i32, i32))>,
    layout: Layout,
    front: Option<isize>,
    since: Instant,
    had_focus: bool,
    /// Renders once a second while showing (see `GONE_CHECK`); dropped with the showing.
    _tick: Task<()>,
}

impl Open {
    /// A listed window no longer exists.
    fn gone(&self) -> bool {
        self.windows.iter().any(|w| !unsafe { IsWindow(Some(HWND(w.hwnd as *mut _))) }.as_bool())
    }
}

/// What the overlay does once it is out of sight.
enum Then {
    Nothing,
    /// Give the foreground back to the window that was in front (Esc), rather than leave it to
    /// Windows.
    Back(isize),
    /// Switch to this window, restoring it if minimized.
    Switch(isize),
}

impl TaskView {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        hwnd: isize,
        instance: Option<summon::Instance>,
        background: bool,
        look: Appearance,
    ) -> Self {
        let preview = instance.is_none();
        let waker = wake::waker(cx, |_, cx| cx.notify());
        let shared = Arc::new(Shared::default());
        let look_watch = Watcher::notify_quick(waker.as_fn());
        if let Some(dir) = appearance::file().and_then(|f| f.parent().map(|p| p.to_path_buf())) {
            look_watch.set_dirs(vec![dir]);
        }
        let palette = Palette::current();
        let subscriptions = vec![
            cx.observe_window_activation(window, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |this, _, cx| {
                this.restyle = true;
                cx.notify();
            }),
        ];
        // Alt+F4 leaves Task View; the resident process stays.
        let me = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            if let Some(me) = me.upgrade() {
                me.update(cx, |this, cx| this.close(Then::Nothing, cx));
            }
            false
        });
        if let Some(instance) = &instance {
            instance.serve(hwnd, waker.clone(), shared.clone());
            // Out of sight before the first showing; from a task, since the window's messages
            // this sends reach GPUI at once.
            let summon = (!background).then(|| instance.summoner());
            cx.spawn(async move |_, _| {
                if hwnd != 0 {
                    summon::prepare(hwnd);
                }
                if let Some(summon) = summon {
                    summon.summon();
                }
            })
            .detach();
        }
        let mut view = Self {
            hwnd,
            preview,
            access: Access::attach(hwnd, "Task View", waker.clone()),
            shared,
            list: WindowList::default(),
            icons: GpuiIcons::with_waker(waker.as_fn()),
            seen_shown: 0,
            open: None,
            waker,
            focus_handle: cx.focus_handle(),
            palette,
            look,
            look_watch,
            backdrop: Backdrop::Acrylic,
            restyle: true,
            hover: None,
            soon: None,
            _instance: instance,
            _subscriptions: subscriptions,
        };
        if preview {
            // Placed from another thread, as the summon thread places the real one: placed while
            // the window opens, GPUI would never hear its new size.
            std::thread::spawn(move || shellman_gpui::surface::place(hwnd, work_area()));
            view.start(window, cx);
        }
        view
    }

    /// One render's worth of keeping up: summons, the theme, the window list, the focus and the
    /// previews' places.
    fn frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.icons.poll();
        if !self.look_watch.poll().is_empty() {
            self.restyle = true;
        }
        if std::mem::take(&mut self.restyle) {
            self.restyle_now(window);
        }
        if !self.preview {
            let shown = self.shared.shown_count();
            if shown != self.seen_shown {
                self.seen_shown = shown;
                self.start(window, cx);
            }
            if self.shared.take_hide_request() {
                self.close(Then::Nothing, cx);
            }
            if self.open.is_none() && !self.shared.is_showing() && summon::is_visible(self.hwnd) {
                self.hide_later(Then::Nothing, cx);
            }
        }
        // Not there, or fading away with its previews as they were.
        if self.open.is_none() || (!self.preview && !self.shared.is_showing()) {
            return;
        }
        // The list changed, or the screen did (moved to another monitor): read the windows
        // again, and cut them to what this screen holds.
        let size = screen(window);
        let preview = self.preview;
        if self.open.as_ref().is_some_and(|o| {
            o.watcher.as_ref().is_some_and(|w| w.take_dirty()) || o.filled_for != size || (!preview && o.gone())
        }) {
            self.refresh(size);
        }
        if self.lost_focus(window) {
            self.close(Then::Nothing, cx);
            return;
        }
        let Some(open) = &mut self.open else { return };
        if open.laid_for != Some(size) {
            relayout(open, size);
        }
        // Moved onto a monitor of another scale, GPUI catches up with the window's real size a
        // message or two late; previews placed meanwhile land in the wrong spots.
        let ppp = window.scale_factor();
        let client = client_size(self.hwnd);
        if !self.preview && ((client.0 as f32 - size.x * ppp).abs() > 2.0 || (client.1 as f32 - size.y * ppp).abs() > 2.0) {
            self.soon(Duration::from_millis(16), cx);
        } else if open.placed_for != Some((size, ppp, client)) {
            place(open, ppp);
            open.placed_for = Some((size, ppp, client));
        }
        let Some(open) = &mut self.open else { return };
        // A key moved the selection, or the focused window went: the focus (and a screen
        // reader) goes to the selected tile.
        if std::mem::take(&mut open.refocus) {
            open.focus = open.windows.get(open.sel).map(|w| Focus::Tile(w.hwnd));
        }
        // The selection follows the focus: Tab moves it between tiles and close buttons.
        if let Some(Focus::Tile(h) | Focus::Close(h)) = open.focus {
            match open.windows.iter().position(|w| w.hwnd == h) {
                Some(i) => open.sel = i,
                None => open.focus = open.windows.get(open.sel).map(|w| Focus::Tile(w.hwnd)),
            }
        }
    }

    /// A new showing: list the windows, preview them, select the one that was in front.
    fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = None;
        self.hover = None;
        // Windows' mode, high contrast or transparency may have changed while out of sight.
        self.restyle_now(window);
        window.focus(&self.focus_handle, cx);
        let front = if self.preview { None } else { self.shared.front() };
        let windows = if self.preview { sample_windows() } else { self.list.refresh() };
        let ids: Vec<isize> = windows.iter().map(|w| w.hwnd).collect();
        let watcher = (!self.preview).then(|| WindowWatcher::start(self.waker.as_fn()));
        let tick = cx.spawn(async move |this, cx| loop {
            // Windows of a process that was ended are destroyed without the event the watcher
            // hears; look once a second while showing. This also ends the focus grace.
            cx.background_executor().timer(GONE_CHECK).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        });
        let mut open = Open {
            apps: Vec::new(),
            previews: Vec::new(),
            watcher,
            sel: select::first(&ids, front),
            focus: None,
            refocus: true,
            more: 0,
            filled_for: Vec2::default(),
            laid_for: None,
            placed_for: None,
            layout: layout::arrange(0, screen(window)),
            windows,
            front,
            since: Instant::now(),
            had_focus: false,
            _tick: tick,
        };
        // The watcher's first report is the list just read.
        if let Some(w) = &open.watcher {
            w.take_dirty();
        }
        self.fill(&mut open, screen(window));
        self.open = Some(open);
    }

    /// The window list changed while showing.
    fn refresh(&mut self, size: Vec2) {
        let Some(mut open) = self.open.take() else { return };
        let old: Vec<isize> = open.windows.iter().map(|w| w.hwnd).collect();
        if !self.preview {
            open.windows = self.list.refresh();
        }
        let new: Vec<isize> = open.windows.iter().map(|w| w.hwnd).collect();
        open.sel = select::keep(&old, open.sel, &new);
        // Keep the focus ring where it was when the focused window went away.
        open.refocus |= !new.contains(old.get(open.sel).unwrap_or(&0));
        self.fill(&mut open, size);
        self.open = Some(open);
    }

    /// Cut the list to what fits, and preview the windows (keeping the previews already made).
    fn fill(&mut self, open: &mut Open, size: Vec2) {
        open.filled_for = size;
        let cap = layout::capacity(size);
        open.more = open.windows.len().saturating_sub(cap);
        open.windows.truncate(cap);
        open.sel = open.sel.min(open.windows.len().saturating_sub(1));
        open.apps = open
            .windows
            .iter()
            .map(|w| {
                let wake = self.waker.clone();
                shellman_core::system::app_name::display_name_soon(&w.app_id, w.exe.as_deref(), move || wake.wake())
            })
            .collect();
        let mut kept: Vec<LiveThumb> = open.previews.drain(..).flatten().collect();
        open.previews = open
            .windows
            .iter()
            .map(|w| match kept.iter().position(|p| p.source() == w.hwnd) {
                Some(i) => Some(kept.swap_remove(i)),
                None => LiveThumb::register(self.hwnd, w.hwnd),
            })
            .collect();
        open.laid_for = None;
        open.placed_for = None;
    }

    /// The theme as the user has it now: the appearance file, Windows' mode and high contrast,
    /// and the backdrop that suits it.
    fn restyle_now(&mut self, window: &mut Window) {
        theme::env::refresh();
        let look = Appearance::load_or(self.look);
        self.look = look;
        look.apply_headless();
        theme::set_light(wants_light(&look));
        self.palette = Palette::current();
        // Over the acrylic, the window's tint; without it (high contrast, no transparency, Remote
        // Desktop), a solid page.
        let backdrop = if !theme::env::no_glass() && backdrop_for(&self.palette, Backdrop::Acrylic) == Backdrop::Acrylic {
            Backdrop::Acrylic
        } else {
            Backdrop::Opaque
        };
        if backdrop != self.backdrop {
            self.backdrop = backdrop;
            window.set_background_appearance(match backdrop {
                Backdrop::Acrylic => WindowBackgroundAppearance::Blurred,
                _ => WindowBackgroundAppearance::Opaque,
            });
        }
        // No Windows corners or border: they come back with some frame changes.
        summon::edge_to_edge(self.hwnd);
    }

    fn key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) {
        let m = e.keystroke.modifiers;
        if m.control || m.alt || m.platform || m.function {
            return;
        }
        let Some(open) = &mut self.open else { return };
        let dir = match e.keystroke.key.as_str() {
            "left" => Some(Dir::Left),
            "right" => Some(Dir::Right),
            "up" => Some(Dir::Up),
            "down" => Some(Dir::Down),
            _ => None,
        };
        if let Some(dir) = dir {
            open.sel = layout::neighbour(&open.layout.tiles, open.sel, dir);
            open.refocus = true;
            cx.notify();
            return;
        }
        match e.keystroke.key.as_str() {
            "escape" => {
                let back = open.front.map_or(Then::Nothing, Then::Back);
                self.close(back, cx);
            }
            "tab" => {
                open.focus = view::next_focus(&view::tab_order(&open.windows), open.focus, m.shift);
                cx.notify();
            }
            "delete" if !open.windows.is_empty() => {
                let i = open.sel;
                self.act(Action::Close(i), cx);
            }
            // Enter and Space on the focused item are its click; with nothing focused, Enter
            // switches to the selection.
            key @ ("enter" | "space") => {
                let index = |h: isize| open.windows.iter().position(|w| w.hwnd == h);
                let action = match open.focus {
                    Some(Focus::Leave) => Some(Action::Dismiss),
                    Some(Focus::Tile(h)) => index(h).map(Action::Pick),
                    Some(Focus::Close(h)) => index(h).map(Action::Close),
                    None if key == "enter" && !open.windows.is_empty() => Some(Action::Pick(open.sel)),
                    None => None,
                };
                if let Some(action) = action {
                    self.act(action, cx);
                }
            }
            _ => {}
        }
    }

    /// What a click (or a key on the focused item) asked for.
    pub fn act(&mut self, action: Action, cx: &mut Context<Self>) {
        match action {
            Action::Pick(i) => self.pick(i, cx),
            Action::Close(i) => self.close_window(i, cx),
            Action::Dismiss => {
                let back = self.open.as_ref().and_then(|o| o.front).map_or(Then::Nothing, Then::Back);
                self.close(back, cx);
            }
        }
        cx.notify();
    }

    pub fn hovered(&mut self, hwnd: isize, on: bool, cx: &mut Context<Self>) {
        let was = self.hover;
        if on {
            self.hover = Some(hwnd);
        } else if self.hover == Some(hwnd) {
            self.hover = None;
        }
        if self.hover != was {
            cx.notify();
        }
    }

    /// Lost the foreground after having had it: the user went elsewhere.
    fn lost_focus(&mut self, window: &Window) -> bool {
        let Some(open) = &mut self.open else { return false };
        if self.preview {
            return false;
        }
        if window.is_window_active() {
            open.had_focus = true;
            return false;
        }
        open.had_focus || open.since.elapsed() > FOCUS_GRACE * 4
    }

    /// Switch to window `i`: Task View has the foreground, so Windows lets it hand it on.
    fn pick(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(hwnd) = self.open.as_ref().and_then(|o| o.windows.get(i)).map(|w| w.hwnd) else { return };
        self.close(Then::Switch(hwnd), cx);
    }

    /// Ask window `i` to close, as its own close button would. Its tile goes when the watcher
    /// sees it gone (a window that asks "Save changes?" stays).
    fn close_window(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(open) = &mut self.open else { return };
        if i >= open.windows.len() {
            return;
        }
        if self.preview {
            // Made-up windows: the tile just goes.
            open.windows.remove(i);
            open.previews.remove(i);
            open.apps.remove(i);
            open.sel = open.sel.min(open.windows.len().saturating_sub(1));
            open.refocus = true;
            open.laid_for = None;
            cx.notify();
            return;
        }
        // Posted, never sent: a hung app can't hang Task View.
        unsafe {
            let _ = PostMessageW(Some(HWND(open.windows[i].hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        open.refocus = true;
    }

    /// Out of sight, letting go of the previews, then `then`.
    fn close(&mut self, then: Then, cx: &mut Context<Self>) {
        if self.preview {
            cx.quit();
            return;
        }
        self.hover = None;
        self.soon = None;
        self.icons.cancel_pending();
        self.shared.mark_hidden();
        self.hide_later(then, cx);
        // The previews go once it has faded away (they show until then), unless summoned again.
        shellman_gpui::motion::after_leave(cx, shellman_gpui::motion::OVERLAY, |this, cx| {
            if !this.shared.is_showing() {
                this.open = None;
                cx.notify();
            }
        });
    }

    /// Hide the window from a task of its own: hiding sends the window messages (a new size,
    /// the focus) that GPUI handles at once, which it can't from inside this update.
    fn hide_later(&self, then: Then, cx: &mut Context<Self>) {
        let (hwnd, shared) = (self.hwnd, self.shared.clone());
        cx.spawn(async move |_, _| {
            // Summoned again meanwhile: it is showing, leave it.
            if shared.is_showing() {
                return;
            }
            match then {
                Then::Nothing => {}
                Then::Back(front) => unsafe {
                    let _ = SetForegroundWindow(HWND(front as *mut _));
                },
                Then::Switch(hwnd) => bring_to_front(hwnd),
            }
            summon::hide(hwnd);
        })
        .detach();
    }

    /// Render again after `after` (sooner if asked sooner).
    fn soon(&mut self, after: Duration, cx: &mut Context<Self>) {
        let when = Instant::now() + after;
        if self.soon.as_ref().is_some_and(|(at, _)| *at <= when && *at > Instant::now()) {
            return;
        }
        let task = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(after).await;
            let _ = this.update(cx, |this, cx| {
                this.soon = None;
                cx.notify();
            });
        });
        self.soon = Some((when, task));
    }

    fn accent(&self) -> [u8; 3] {
        let c = self.look.accent.resolve();
        [c.r(), c.g(), c.b()]
    }
}

impl Render for TaskView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.frame(window, cx);
        let p = self.palette;
        let size = screen(window);
        let mut root = div()
            .id("taskview")
            .track_focus(&self.focus_handle)
            .size_full()
            .relative()
            .font_family("Segoe UI")
            .text_color(p.text)
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| this.key(e, cx)));
        let accent = self.accent();
        let Some(open) = &self.open else {
            self.access.publish((size.x, size.y), window.scale_factor());
            return root;
        };
        // Over the acrylic, the window's tint; without it, a solid page.
        let page = if self.backdrop == Backdrop::Acrylic { p.bg } else { gpui::Rgba { a: 1.0, ..p.bg } };
        // Beside the tiles: a click there leaves, as with Windows' own. Not a Tab stop. (Not on
        // the root, which has the keyboard focus and so would take Enter as a click.)
        let mut backdrop = div()
            .id("taskview-backdrop")
            .absolute()
            .size_full()
            .bg(page)
            .on_click(cx.listener(|this, _, _, cx| this.act(Action::Dismiss, cx)));
        if p.is_light && self.backdrop == Backdrop::Acrylic {
            // White cards need a page a shade darker to stand on.
            backdrop = backdrop.child(div().size_full().bg(gpui::Rgba { r: 0.0, g: 0.0, b: 0.0, a: 22.0 / 255.0 }));
        }
        root = root.child(backdrop);
        let live: Vec<bool> = open.previews.iter().zip(&open.windows).map(|(p, w)| p.is_some() && !w.minimized).collect();
        let v = view::View {
            windows: &open.windows,
            apps: &open.apps,
            layout: &open.layout,
            sel: open.sel,
            focus: open.focus,
            hover: self.hover,
            live: &live,
            more: open.more,
            screen: size,
            accent,
        };
        let children = view::draw(&v, &p, &mut self.icons, &mut self.access, cx);
        self.access.publish((size.x, size.y), window.scale_factor());
        root.children(children)
    }
}

/// The overlay's size in points.
fn screen(window: &Window) -> Vec2 {
    let s = window.viewport_size();
    vec2(f32::from(s.width), f32::from(s.height))
}

/// Light or dark: `SHELLMAN_THEME` / `SHELLMAN_FORCE_LIGHT` for a preview, else the user's Theme
/// choice (Windows' own mode when it follows Windows).
fn wants_light(look: &Appearance) -> bool {
    use shellman_ui::theme::window_style::ThemeChoice;
    if std::env::var_os("SHELLMAN_FORCE_LIGHT").is_some() {
        return true;
    }
    match std::env::var("SHELLMAN_THEME").as_deref() {
        Ok("light") => return true,
        Ok("dark") => return false,
        _ => {}
    }
    match look.theme {
        ThemeChoice::Light => true,
        ThemeChoice::Dark => false,
        ThemeChoice::Custom => !look.custom_theme.is_dark(),
        ThemeChoice::Windows => shellman_gpui::detect_windows_light_mode(),
    }
}

/// Before anything shows: the theme the user has.
pub fn init_theme() -> Appearance {
    let look = shellman_gpui::init_theme();
    theme::set_light(wants_light(&look));
    look
}

fn relayout(open: &mut Open, screen: Vec2) {
    open.layout = layout::arrange(open.windows.len(), screen);
    open.sel = open.sel.min(open.windows.len().saturating_sub(1));
    open.laid_for = Some(screen);
    open.placed_for = None;
}

/// Put each preview over its tile's frame, at the window's own shape.
fn place(open: &Open, ppp: f32) {
    for ((preview, tile), window) in open.previews.iter().zip(&open.layout.tiles).zip(&open.windows) {
        let Some(preview) = preview else { continue };
        let r = tile.preview;
        let area = PxRect { x: r.left() * ppp, y: r.top() * ppp, w: r.width() * ppp, h: r.height() * ppp };
        match preview.source_size() {
            Some(size) if !window.minimized => preview.show(fit(size, area)),
            _ => preview.hide(),
        }
    }
}

fn bring_to_front(hwnd: isize) {
    let hwnd = HWND(hwnd as *mut _);
    unsafe {
        if !IsWindow(Some(hwnd)).as_bool() {
            return;
        }
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
        }
        let _ = SetForegroundWindow(hwnd);
    }
}

fn client_size(hwnd: isize) -> (i32, i32) {
    let mut r = windows::Win32::Foundation::RECT::default();
    unsafe {
        let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(HWND(hwnd as *mut _), &mut r);
    }
    (r.right, r.bottom)
}

/// The primary monitor's work area in pixels, for the preview.
pub fn work_area() -> [i32; 4] {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY};
    unsafe {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut info).as_bool() {
            return [0, 0, 1280, 720];
        }
        let r = info.rcWork;
        [r.left, r.top, r.right - r.left, r.bottom - r.top]
    }
}

/// Made-up windows for `--gpui-preview`: none of them exists, so none has a live preview.
fn sample_windows() -> Vec<AppWindow> {
    let sys = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    let exe = |name: &str| Some(std::path::PathBuf::from(format!(r"{sys}\{name}")));
    let w = |i: isize, title: &str, app: &str, file: &str, minimized: bool| AppWindow {
        hwnd: 0x7fff_0000 + i,
        title: title.into(),
        app_id: app.into(),
        exe: exe(file),
        minimized,
        relaunch: None,
    };
    vec![
        w(1, "Notes.txt - Notepad", "Notepad", r"System32\notepad.exe", false),
        w(2, "Documents - File Explorer", "File Explorer", "explorer.exe", false),
        w(3, "Untitled - Paint", "Paint", r"System32\mspaint.exe", true),
        w(4, "Windows PowerShell", "Windows PowerShell", r"System32\WindowsPowerShell\v1.0\powershell.exe", false),
        w(5, "Registry Editor", "Registry Editor", "regedit.exe", false),
        w(6, "Character Map", "Character Map", r"System32\charmap.exe", true),
        w(7, "", "Calculator", r"System32\calc.exe", false),
    ]
}
