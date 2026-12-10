//! Shellman's popup menu for GPUI: a right-click menu (or a dropdown) in a glass window of its own,
//! so it can reach outside the window that opened it (the dock's menu rises above the dock, the top
//! bar's drops below it). Every shell surface's menu is this one.
//!
//! ```ignore
//! use shellman_gpui::menu::{self, Anchor, Entry};
//! let m = menu::open(cx, Anchor::at(x, y), vec![
//!     Entry::item(Action::Paste, "&Paste").icon(glyph::PASTE).hint("Ctrl+V").enabled(can_paste),
//!     Entry::separator(),
//!     Entry::item(Action::Delete, "Delete").danger(),
//! ], move |action, cx| entity.update(cx, |view, cx| view.act(action, cx)));
//! ```
//!
//! Entries carry a glyph or a picture, a hint (a shortcut), a tick, can be disabled or
//! destructive; there are separators, headings, quiet notes ("Loading…") and submenus three levels
//! deep, which may be filled on demand ([`Entry::on_open`] + [`Menu::on_submenu`], then
//! [`Menu::update`]). A `&` in a label marks its access key.
//!
//! The window: one per process, made on the first open and kept (hidden) after; a topmost tool
//! window sized to the menu and its open submenus, kept inside the work area of the monitor the
//! anchor is on, at that monitor's scale. It takes the keyboard while open (arrows, Enter, Esc,
//! access keys) and gives the focus back when closed. It closes on a pick, Esc, a click outside,
//! the focus going elsewhere, or another menu opening. Picks and submenu values are handed to
//! the caller's callbacks on the UI thread, after the event that caused them has been handled
//! (so a callback may open another menu or update this one).
//!
//! Every size the window and its glass get passes `place::guard` first: DWM fails fast on a
//! composition surface of size 0, a negative one or one above 16384, and a monitor-sized popup
//! makes the bar step aside as for a fullscreen app. A level taller than its monitor scrolls
//! (the wheel, or the keyboard following the lit row).
//!
//! Screen readers see each row as a menu item (headings and notes as text), the lit row focused.

mod layout;
mod model;
mod nav;
mod place;
mod view;
mod win;

use gpui::{App, Bounds, Image, Pixels, Window, WindowHandle};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use view::MenuView;

pub use model::MAX_LEVELS;

/// Where a menu opens, in physical screen pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Anchor {
    pub x: i32,
    pub y: i32,
    /// Opens upward from the point (the dock's menus).
    pub up: bool,
    /// For a dropdown: the other edge of the button it hangs from (physical px), to open from
    /// when there is no room on the first side.
    pub flip: Option<i32>,
}

impl Anchor {
    /// At a point (a right-click), opening down and to the right where there is room.
    pub fn at(x: i32, y: i32) -> Self {
        Self { x, y, up: false, flip: None }
    }

    /// At a point, opening upward.
    pub fn above(x: i32, y: i32) -> Self {
        Self { x, y, up: true, flip: None }
    }

    /// A point of `window` (logical px of its client area) on the screen.
    pub fn in_window(window: &Window, x: f32, y: f32) -> Self {
        let (sx, sy) = screen_point(window, x, y);
        Self::at(sx, sy)
    }

    /// Under an element of `window` (its bounds in logical px), left edges lined up: a dropdown.
    /// Opens above it when there is no room below.
    pub fn under(window: &Window, b: Bounds<Pixels>) -> Self {
        let (x, top) = screen_point(window, f32::from(b.left()), f32::from(b.top()));
        let (_, bottom) = screen_point(window, f32::from(b.left()), f32::from(b.bottom()));
        Self { x, y: bottom, up: false, flip: Some(top) }
    }

    /// Over an element of `window`: opens upward from its top edge (the dock's tiles).
    pub fn over(window: &Window, b: Bounds<Pixels>) -> Self {
        let (x, top) = screen_point(window, f32::from(b.left()), f32::from(b.top()));
        let (_, bottom) = screen_point(window, f32::from(b.left()), f32::from(b.bottom()));
        Self { x, y: top, up: true, flip: Some(bottom) }
    }
}

/// A point of `window` (logical px of its client area) in physical screen pixels.
pub fn screen_point(window: &Window, x: f32, y: f32) -> (i32, i32) {
    use windows::Win32::Foundation::{HWND, POINT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    let scale = window.scale_factor();
    let mut p = POINT { x: (x * scale).round() as i32, y: (y * scale).round() as i32 };
    if let Some(hwnd) = crate::window::win32_hwnd(window) {
        unsafe {
            let _ = ClientToScreen(HWND(hwnd as *mut _), &mut p);
        }
    }
    (p.x, p.y)
}

/// One line of a menu.
pub enum Entry<T> {
    Item(Item<T>),
    Submenu { label: String, entries: Vec<Entry<T>>, icon: Option<char>, opened: Option<T> },
    Separator,
    Heading(String),
    /// Quiet text that cannot be picked ("Loading…", "No recent files").
    Note(String),
    /// A picture someone else drew (a window's preview), pickable.
    Picture { id: T, image: Arc<Image>, size: (f32, f32) },
}

/// A pickable row.
pub struct Item<T> {
    pub id: T,
    pub label: String,
    pub icon: Option<char>,
    pub image: Option<Arc<Image>>,
    pub hint: Option<String>,
    pub enabled: bool,
    pub checked: bool,
    pub danger: bool,
}

impl<T> Entry<T> {
    pub fn item(id: T, label: impl Into<String>) -> Self {
        Entry::Item(Item { id, label: label.into(), icon: None, image: None, hint: None, enabled: true, checked: false, danger: false })
    }

    pub fn submenu(label: impl Into<String>, entries: Vec<Entry<T>>) -> Self {
        Entry::Submenu { label: label.into(), entries, icon: None, opened: None }
    }

    pub fn separator() -> Self {
        Entry::Separator
    }

    pub fn heading(text: impl Into<String>) -> Self {
        Entry::Heading(text.into())
    }

    pub fn note(text: impl Into<String>) -> Self {
        Entry::Note(text.into())
    }

    pub fn picture(id: T, image: Arc<Image>, size: (f32, f32)) -> Self {
        Entry::Picture { id, image, size }
    }

    /// A glyph from the icon font before the label.
    pub fn icon(mut self, glyph: char) -> Self {
        match &mut self {
            Entry::Item(i) => i.icon = Some(glyph),
            Entry::Submenu { icon, .. } => *icon = Some(glyph),
            _ => {}
        }
        self
    }

    /// A picture (an app's icon) before the label.
    pub fn image(mut self, img: Arc<Image>) -> Self {
        if let Entry::Item(i) = &mut self {
            i.image = Some(img);
        }
        self
    }

    /// Quiet text at the end of the row (a shortcut).
    pub fn hint(mut self, text: impl Into<String>) -> Self {
        if let Entry::Item(i) = &mut self {
            i.hint = Some(text.into());
        }
        self
    }

    pub fn enabled(mut self, on: bool) -> Self {
        if let Entry::Item(i) = &mut self {
            i.enabled = on;
        }
        self
    }

    /// A tick before the label.
    pub fn checked(mut self, on: bool) -> Self {
        if let Entry::Item(i) = &mut self {
            i.checked = on;
        }
        self
    }

    /// Destructive: drawn in the danger colour.
    pub fn danger(mut self) -> Self {
        if let Entry::Item(i) = &mut self {
            i.danger = true;
        }
        self
    }

    /// For a submenu: `value` goes to [`Menu::on_submenu`] when it opens, so its rows can be
    /// filled on demand.
    pub fn on_open(mut self, value: T) -> Self {
        if let Entry::Submenu { opened, .. } = &mut self {
            *opened = Some(value);
        }
        self
    }
}

type PickFn<T> = Box<dyn FnOnce(T, &mut App)>;
type OpenedFn<T> = Rc<dyn Fn(T, &mut App)>;

struct State<T> {
    /// Which menu of the process this is (0: never opened).
    token: u64,
    /// The caller's values, by the index the rows carry.
    ids: Vec<T>,
    on_pick: Option<PickFn<T>>,
    on_submenu: Option<OpenedFn<T>>,
}

/// An open (or closed) menu. Cheap to clone; keep it to update or close the menu.
pub struct Menu<T> {
    state: Rc<RefCell<State<T>>>,
}

impl<T> Clone for Menu<T> {
    fn clone(&self) -> Self {
        Self { state: self.state.clone() }
    }
}

impl<T: Clone + 'static> Menu<T> {
    /// Called with a submenu's [`Entry::on_open`] value when it opens.
    pub fn on_submenu(self, f: impl Fn(T, &mut App) + 'static) -> Self {
        self.state.borrow_mut().on_submenu = Some(Rc::new(f));
        self
    }

    /// Replaces the entries while it is open (rows that arrive late appear in place), keeping
    /// its place and what is lit where it still exists. Does nothing once it is closed.
    pub fn update(&self, cx: &mut App, entries: Vec<Entry<T>>) {
        if !self.is_open() {
            return;
        }
        let mut ids = Vec::new();
        let rows = model::flatten(entries, &mut ids, 0);
        let token = {
            let mut s = self.state.borrow_mut();
            s.ids = ids;
            s.token
        };
        if let Some(w) = window(cx) {
            let _ = w.update(cx, |view, _, cx| view.set_rows(token, rows, cx));
        }
    }

    /// Closes it without a pick (`on_pick` never runs).
    pub fn close(&self, cx: &mut App) {
        let token = self.state.borrow().token;
        if self.is_open() {
            if let Some(w) = window(cx) {
                let _ = w.update(cx, |view, _, cx| view.close(Some(token), cx));
            }
        }
        self.closed();
    }

    pub fn is_open(&self) -> bool {
        let token = self.state.borrow().token;
        token != 0 && OPEN_TOKEN.load(Ordering::Acquire) == token
    }
}

/// What the menu window hands back to the caller of the open menu, whatever its `T`.
trait Caller {
    /// Value number `index` was picked: `on_pick` runs once the event is handled.
    fn pick(&self, index: usize, cx: &mut App);
    /// A submenu with value number `index` opened: `on_submenu` runs once the event is handled.
    fn opened(&self, index: usize, cx: &mut App);
    /// Closed without a pick: the callbacks are let go.
    fn closed(&self);
}

impl<T: Clone + 'static> Caller for Menu<T> {
    fn pick(&self, index: usize, cx: &mut App) {
        let (id, f) = {
            let mut s = self.state.borrow_mut();
            s.on_submenu = None;
            (s.ids.get(index).cloned(), s.on_pick.take())
        };
        if let (Some(id), Some(f)) = (id, f) {
            cx.defer(move |cx| f(id, cx));
        }
    }

    fn opened(&self, index: usize, cx: &mut App) {
        let (id, f) = {
            let s = self.state.borrow();
            (s.ids.get(index).cloned(), s.on_submenu.clone())
        };
        if let (Some(id), Some(f)) = (id, f) {
            cx.defer(move |cx| f(id, cx));
        }
    }

    fn closed(&self) {
        let mut s = self.state.borrow_mut();
        s.on_pick = None;
        s.on_submenu = None;
    }
}

/// The token of the open menu, 0 when none is (read from any thread by [`any_open`]).
static OPEN_TOKEN: AtomicU64 = AtomicU64::new(0);
static NEXT_TOKEN: AtomicU64 = AtomicU64::new(1);

/// What waits for the menu window while GPUI makes it: the latest menu asked for.
type Waiting = Box<dyn FnOnce(Option<WindowHandle<MenuView>>, &mut App)>;

thread_local! {
    /// The one menu window of the process, once made.
    static WINDOW: RefCell<Option<WindowHandle<MenuView>>> = const { RefCell::new(None) };
    /// Set while the menu window is being made, with the menu to open in it then.
    static MAKING: RefCell<Option<Option<Waiting>>> = const { RefCell::new(None) };
}

/// The menu window, if made.
fn window(_cx: &mut App) -> Option<WindowHandle<MenuView>> {
    WINDOW.with(|w| *w.borrow())
}

/// Runs `f` with the menu window: now if it is made, else once GPUI has made it (`None` if it
/// could not be). A later call while it is being made replaces the one waiting, which then gets
/// `None`.
fn with_window(cx: &mut App, f: impl FnOnce(Option<WindowHandle<MenuView>>, &mut App) + 'static) {
    if let Some(w) = window(cx) {
        return f(Some(w), cx);
    }
    let replaced = MAKING.with(|m| {
        let mut m = m.borrow_mut();
        let making = m.is_some();
        let old = m.replace(Some(Box::new(f))).flatten();
        (making, old)
    });
    match replaced {
        (true, old) => {
            if let Some(old) = old {
                old(None, cx);
            }
        }
        (false, _) => view::create(cx, |made, cx| {
            let waiting = MAKING.with(|m| m.borrow_mut().take()).flatten();
            let made = made.ok();
            if let Some(w) = made {
                adopt(w, cx);
            }
            if let Some(f) = waiting {
                f(made, cx);
            }
        }),
    }
}

/// Keeps the menu window just made.
fn adopt(w: WindowHandle<MenuView>, cx: &mut App) {
    WINDOW.with(|slot| *slot.borrow_mut() = Some(w));
    // The menu window never keeps an app alive: when every other window of the app has closed,
    // it goes too (an app that quits on its last window then sees none left).
    cx.on_window_closed(move |cx, _| {
        let windows = cx.windows();
        let mine = windows.iter().any(|h| h.window_id() == w.window_id());
        if !mine {
            WINDOW.with(|slot| slot.borrow_mut().take());
        } else if windows.len() == 1 {
            cx.defer(move |cx| {
                OPEN_TOKEN.store(0, Ordering::Release);
                shellman_core::outside::stop();
                view::drop_glass();
                WINDOW.with(|slot| slot.borrow_mut().take());
                let _ = w.update(cx, |_, window, _| window.remove_window());
            });
        }
    })
    .detach();
}

fn open_with<T: Clone + 'static>(
    cx: &mut App,
    at: Anchor,
    entries: Vec<Entry<T>>,
    on_pick: PickFn<T>,
    keyboard: bool,
) -> Menu<T> {
    let mut ids = Vec::new();
    let rows = model::flatten(entries, &mut ids, 0);
    let token = NEXT_TOKEN.fetch_add(1, Ordering::Relaxed);
    let menu = Menu { state: Rc::new(RefCell::new(State { token, ids, on_pick: Some(on_pick), on_submenu: None })) };
    let caller: Rc<dyn Caller> = Rc::new(menu.clone());
    let waiting = menu.clone();
    with_window(cx, move |w, cx| {
        // Closed (or replaced) while its window was being made.
        if waiting.state.borrow().on_pick.is_none() {
            return;
        }
        let shown = w.and_then(|w| w.update(cx, |view, _, cx| view.open(token, rows, caller, at, keyboard, cx)).ok());
        if shown.is_none() {
            waiting.closed();
        }
    });
    menu
}

/// Opens a menu at `at`; `on_pick` runs with the picked item's id (not at all if the menu is
/// dismissed). Any other menu of the process closes first.
pub fn open<T: Clone + 'static>(
    cx: &mut App,
    at: Anchor,
    entries: Vec<Entry<T>>,
    on_pick: impl FnOnce(T, &mut App) + 'static,
) -> Menu<T> {
    open_with(cx, at, entries, Box::new(on_pick), false)
}

/// [`open`] for the Menu key or Shift+F10: the first row is lit, so Enter and the arrows work at
/// once.
pub fn open_from_keyboard<T: Clone + 'static>(
    cx: &mut App,
    at: Anchor,
    entries: Vec<Entry<T>>,
    on_pick: impl FnOnce(T, &mut App) + 'static,
) -> Menu<T> {
    open_with(cx, at, entries, Box::new(on_pick), true)
}

/// Whether any menu of this process is open (a bar keeps itself shown meanwhile). Any thread.
pub fn any_open() -> bool {
    OPEN_TOKEN.load(Ordering::Acquire) != 0
}

/// Closes whatever menu of this process is open, without a pick.
pub fn close_all(cx: &mut App) {
    if any_open() {
        if let Some(w) = window(cx) {
            let _ = w.update(cx, |view, _, cx| view.close(None, cx));
        }
    }
}

/// For the example and tests: opens the submenus of the open menu along `path` (a row of the
/// menu, then a row of that submenu, ...), as if the pointer had rested on them.
#[doc(hidden)]
pub fn debug_open_path(cx: &mut App, path: &[usize]) {
    if let Some(w) = window(cx) {
        let path = path.to_vec();
        let _ = w.update(cx, |view, _, cx| view.open_path(&path, cx));
    }
}
