//! Screen readers for GPUI windows. GPUI 0.3 has an AccessKit tree of its own, but it starts
//! only when its window procedure sees `WM_GETOBJECT`, which this adapter (a subclass) answers
//! first; so a window that keeps an [`Access`] gives readers this tree. Each
//! window that shows something a person acts on (a bar, the dock, a menu, the switcher) keeps an
//! [`Access`]: an AccessKit adapter on its `HWND`, fed the items the view drew this frame.
//!
//! In `render`, while [`Access::listening`] (free otherwise: nothing is built until a screen
//! reader asks), list what is on screen with [`Access::item`]; then [`Access::publish`]. A screen
//! reader's click is played to the window as a mouse click on the item's middle, so the view's
//! own click handlers run. A reader's focus request (moving to an item) is kept for the view, which
//! takes it with [`Access::take_focus`] and moves its own keyboard focus there. The adapter wakes
//! the view through a [`Waker`] when a reader first asks, and after each action.

use crate::wake::Waker;
use accesskit::{Action, ActionHandler, ActionRequest, ActivationHandler, Node, NodeId, Role as AkRole, Toggled, Tree, TreeUpdate};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const ROOT: NodeId = NodeId(0);

/// What an item is, as a screen reader names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Label,
    Link,
    Button,
    /// A button that stays pressed (a toggle): its state is [`Item::toggled`].
    ToggleButton,
    CheckBox,
    RadioButton,
    Tab,
    /// One of a list (a dock tile, a window in the switcher, a day): its state is [`Item::selected`].
    ListItem,
    MenuItem,
    TextInput,
    Slider,
    ProgressIndicator,
    Image,
    Group,
}

/// One drawn item: where (logical px in the window's client area), what, and its state.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// Stable across frames and unique in the window; never 0 (the window's own).
    pub id: u64,
    /// `[left, top, width, height]` in logical pixels.
    pub bounds: [f32; 4],
    pub role: Role,
    pub name: String,
    pub enabled: bool,
    pub focused: bool,
    pub selected: Option<bool>,
    pub toggled: Option<bool>,
    /// A slider's or meter's value, 0 to 100.
    pub value: Option<f64>,
    /// A text field's text.
    pub text: Option<String>,
}

impl Item {
    pub fn new(id: u64, bounds: [f32; 4], role: Role, name: impl Into<String>) -> Self {
        Self { id, bounds, role, name: name.into(), enabled: true, focused: false, selected: None, toggled: None, value: None, text: None }
    }

    pub fn selected(mut self, on: bool) -> Self {
        self.selected = Some(on);
        self
    }

    pub fn toggled(mut self, on: bool) -> Self {
        self.toggled = Some(on);
        self
    }

    pub fn focused(mut self, on: bool) -> Self {
        self.focused = on;
        self
    }

    pub fn enabled(mut self, on: bool) -> Self {
        self.enabled = on;
        self
    }

    pub fn value(mut self, v: f64) -> Self {
        self.value = Some(v);
        self
    }
}

/// A stable item id from any hashable key (`("dock-tile", 3)`, an app's path).
pub fn id_of(key: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    h.finish().max(1)
}

/// One window's adapter.
pub struct Access {
    hwnd: isize,
    title: String,
    adapter: Option<accesskit_windows::SubclassingAdapter>,
    active: Arc<AtomicBool>,
    last: Arc<Mutex<Option<TreeUpdate>>>,
    clicks: Arc<Mutex<Vec<NodeId>>>,
    focus: Arc<Mutex<Option<NodeId>>>,
    pending: Vec<Item>,
    shown: Vec<Item>,
}

struct Activation {
    active: Arc<AtomicBool>,
    last: Arc<Mutex<Option<TreeUpdate>>>,
    waker: Waker,
}

impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        if !self.active.swap(true, Ordering::Relaxed) {
            self.waker.wake();
        }
        let last = self.last.lock().ok()?.clone();
        Some(last.unwrap_or_else(|| build("", None, &[], 1.0)))
    }
}

struct Actions {
    clicks: Arc<Mutex<Vec<NodeId>>>,
    focus: Arc<Mutex<Option<NodeId>>>,
    waker: Waker,
}

impl ActionHandler for Actions {
    fn do_action(&mut self, request: ActionRequest) {
        if request.target == ROOT {
            return;
        }
        match request.action {
            Action::Click => {
                if let Ok(mut c) = self.clicks.lock() {
                    c.push(request.target);
                }
            }
            Action::Focus => {
                if let Ok(mut f) = self.focus.lock() {
                    *f = Some(request.target);
                }
            }
            _ => return,
        }
        self.waker.wake();
    }
}

impl Access {
    /// An adapter for the window `hwnd` (named `title` to a screen reader). `waker` should
    /// re-render the view (call `cx.notify()`).
    pub fn attach(hwnd: isize, title: impl Into<String>, waker: Waker) -> Self {
        let active = Arc::new(AtomicBool::new(false));
        let last = Arc::new(Mutex::new(None));
        let clicks = Arc::new(Mutex::new(Vec::new()));
        let focus = Arc::new(Mutex::new(None));
        let adapter = (hwnd != 0).then(|| {
            accesskit_windows::SubclassingAdapter::new(
                accesskit_windows::HWND(hwnd as *mut _),
                Activation { active: active.clone(), last: last.clone(), waker: waker.clone() },
                Actions { clicks: clicks.clone(), focus: focus.clone(), waker },
            )
        });
        Self { hwnd, title: title.into(), adapter, active, last, clicks, focus, pending: Vec::new(), shown: Vec::new() }
    }

    /// The id of the item a screen reader last asked to focus, once: the view moves its keyboard
    /// focus there (and marks that item [`Item::focused`] from then on). Only items that were on
    /// screen are given.
    pub fn take_focus(&mut self) -> Option<u64> {
        let target = self.focus.lock().ok()?.take()?;
        self.shown.iter().find(|i| NodeId(i.id) == target).map(|i| i.id)
    }

    /// Whether a screen reader has asked for this window's tree. Describe items only then.
    pub fn listening(&self) -> bool {
        self.active.load(Ordering::Relaxed)
    }

    /// Adds an item drawn this frame.
    pub fn item(&mut self, item: Item) {
        if self.listening() {
            self.pending.push(item);
        }
    }

    /// Ends the frame: plays the clicks a reader asked for on last frame's items, then hands it
    /// this frame's tree if anything changed. `size` is the window's logical size, `scale` its
    /// scale factor.
    pub fn publish(&mut self, size: (f32, f32), scale: f32) {
        let items = std::mem::take(&mut self.pending);
        if !self.listening() {
            return;
        }
        let clicks = self.clicks.lock().map(|mut c| std::mem::take(&mut *c)).unwrap_or_default();
        for target in clicks {
            if let Some(item) = self.shown.iter().find(|i| NodeId(i.id) == target) {
                let [x, y, w, h] = item.bounds;
                click(self.hwnd, (x + w / 2.0, y + h / 2.0), scale);
            }
        }
        let tree = build(&self.title, Some(size), &items, scale);
        if self.last.lock().is_ok_and(|l| l.as_ref() == Some(&tree)) {
            return;
        }
        if let Ok(mut l) = self.last.lock() {
            *l = Some(tree.clone());
        }
        self.shown = items;
        if let Some(adapter) = &mut self.adapter {
            if let Some(events) = adapter.update_if_active(|| tree) {
                events.raise();
            }
        }
    }
}

impl Drop for Access {
    fn drop(&mut self) {
        // Dropping the adapter restores the window procedure, which fails (and panics) once the
        // window is gone; the window's end takes the subclass with it anyway.
        if let Some(a) = self.adapter.take() {
            std::mem::forget(a);
        }
    }
}

fn bounds([x, y, w, h]: [f32; 4], scale: f32) -> accesskit::Rect {
    accesskit::Rect { x0: (x * scale) as f64, y0: (y * scale) as f64, x1: ((x + w) * scale) as f64, y1: ((y + h) * scale) as f64 }
}

fn node(item: &Item, scale: f32) -> Node {
    let role = match item.role {
        Role::Label => AkRole::Label,
        Role::Link => AkRole::Link,
        Role::Button | Role::ToggleButton => AkRole::Button,
        Role::CheckBox => AkRole::CheckBox,
        Role::RadioButton => AkRole::RadioButton,
        Role::Tab => AkRole::Tab,
        Role::ListItem => AkRole::ListItem,
        Role::MenuItem => AkRole::MenuItem,
        Role::TextInput => AkRole::TextInput,
        Role::Slider => AkRole::Slider,
        Role::ProgressIndicator => AkRole::ProgressIndicator,
        Role::Image => AkRole::Image,
        Role::Group => AkRole::Group,
    };
    let mut n = Node::new(role);
    if !item.name.is_empty() {
        // A label's text is its value (UI Automation reads a text element's name from it).
        if role == AkRole::Label {
            n.set_value(item.name.clone());
        } else {
            n.set_label(item.name.clone());
        }
    }
    n.set_bounds(bounds(item.bounds, scale));
    if let Some(text) = &item.text {
        n.set_value(text.clone());
    }
    if let Some(v) = item.value {
        n.set_numeric_value(v);
        n.set_min_numeric_value(0.0);
        n.set_max_numeric_value(100.0);
    }
    if let Some(selected) = item.selected {
        n.set_selected(selected);
    }
    let toggled = item.toggled.or(match item.role {
        Role::CheckBox | Role::RadioButton | Role::ToggleButton => item.selected,
        _ => None,
    });
    if let Some(t) = toggled {
        n.set_toggled(if t { Toggled::True } else { Toggled::False });
    }
    if !item.enabled {
        n.set_disabled();
    } else if !matches!(role, AkRole::Label | AkRole::Image | AkRole::Group) {
        n.add_action(Action::Click);
        n.add_action(Action::Focus);
    }
    n
}

/// The whole tree for a window: one node per item under the window's. The focus is the focused
/// item, else the window.
pub fn build(title: &str, size: Option<(f32, f32)>, items: &[Item], scale: f32) -> TreeUpdate {
    let mut nodes = Vec::with_capacity(items.len() + 1);
    let mut children = Vec::with_capacity(items.len());
    let mut focus = ROOT;
    for item in items {
        let id = NodeId(item.id);
        if id == ROOT || children.contains(&id) {
            continue;
        }
        if item.focused {
            focus = id;
        }
        children.push(id);
        nodes.push((id, node(item, scale)));
    }
    let mut root = Node::new(AkRole::Window);
    if !title.is_empty() {
        root.set_label(title);
    }
    if let Some((w, h)) = size {
        root.set_bounds(bounds([0.0, 0.0, w, h], scale));
    }
    root.set_children(children);
    nodes.insert(0, (ROOT, root));
    TreeUpdate { nodes, tree: Some(Tree::new(ROOT)), focus }
}

/// A left click at `at` (logical px in the client area), as the window's own messages.
fn click(hwnd: isize, at: (f32, f32), scale: f32) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE};
    let (x, y) = ((at.0 * scale).round() as i32, (at.1 * scale).round() as i32);
    let pos = LPARAM((((y as u32) & 0xffff) << 16 | ((x as u32) & 0xffff)) as isize);
    let h = Some(HWND(hwnd as *mut _));
    unsafe {
        let _ = PostMessageW(h, WM_MOUSEMOVE, WPARAM(0), pos);
        let _ = PostMessageW(h, WM_LBUTTONDOWN, WPARAM(0x0001), pos);
        let _ = PostMessageW(h, WM_LBUTTONUP, WPARAM(0), pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn items_become_named_nodes_under_the_window() {
        let at = [10.0, 4.0, 30.0, 30.0];
        let items = [
            Item::new(7, at, Role::Button, "Start"),
            Item::new(8, at, Role::ListItem, "Notes").selected(true).focused(true),
            Item::new(9, at, Role::CheckBox, "Do not disturb").selected(false),
            Item::new(7, at, Role::Button, "twice"),
            Item::new(0, at, Role::Button, "the window's id"),
        ];
        let t = build("Top bar", Some((800.0, 40.0)), &items, 1.5);
        assert_eq!(t.focus, NodeId(8));
        assert_eq!(t.nodes.len(), 4);
        let get = |id| &t.nodes.iter().find(|(n, _)| *n == NodeId(id)).unwrap().1;
        assert_eq!(get(7).label(), Some("Start"));
        assert_eq!(get(7).bounds().unwrap().x0, 15.0);
        assert_eq!(get(8).is_selected(), Some(true));
        assert_eq!(get(9).toggled(), Some(Toggled::False));
    }

    #[test]
    fn a_disabled_item_cannot_be_clicked() {
        let t = build("", None, &[Item::new(3, [0.0; 4], Role::Button, "Next").enabled(false)], 1.0);
        assert!(t.nodes[1].1.is_disabled());
        assert!(!t.nodes[1].1.supports_action(Action::Click));
    }
}
