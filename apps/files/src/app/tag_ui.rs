//! Tags in the window: the store kept by the app (saved whenever it changes), the small dots on
//! cards and rows, and the rail's tag places, which list every item with a tag (`Loc::Tag`).

use super::geom::{vec2, Pos2};
use super::tab::Loc;
use crate::tags::{Store, COLOURS, COUNT};
use gpui::{div, px, AnyElement, IntoElement, ParentElement, Rgba, Styled};
use std::path::{Path, PathBuf};

/// The tags' names as last saved, for titles drawn far from the store (a tab's, the window's).
static NAMES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Tag `i`'s name, as `set_names` last left it.
pub(super) fn name_of(i: usize) -> String {
    NAMES
        .lock()
        .ok()
        .and_then(|n| n.get(i).cloned())
        .unwrap_or_else(|| Store::default().name(i).to_owned())
}

fn set_names(store: &Store) {
    if let Ok(mut n) = NAMES.lock() {
        n.clone_from(&store.names);
    }
}

/// One dot's size and the room between dots.
const DOT: f32 = 8.0;
const DOT_GAP: f32 = 3.0;

/// A tag's colour.
pub(super) fn colour(i: usize) -> Rgba {
    let [r, g, b] = COLOURS[i.min(COUNT - 1)];
    Rgba {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

/// How wide the dots for `mask` are, with room before them; 0 for none.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn dots_width(mask: u8) -> f32 {
    let n = mask.count_ones() as f32;
    if n == 0.0 {
        0.0
    } else {
        n * DOT + (n - 1.0) * DOT_GAP + 6.0
    }
}

/// The dots for `mask`, laid out in a horizontal row.
pub(super) fn render_dots(mask: u8) -> Option<AnyElement> {
    if mask == 0 {
        return None;
    }
    let mut row = div().flex().items_center().gap(px(DOT_GAP));
    for i in 0..COUNT {
        if mask & (1 << i) != 0 {
            row = row.child(
                div()
                    .w(px(DOT))
                    .h(px(DOT))
                    .rounded(px(DOT / 2.0))
                    .bg(colour(i)),
            );
        }
    }
    let _ = (vec2 as fn(f32, f32) -> _, Pos2::ZERO);
    Some(row.into_any_element())
}

/// The store, as the app keeps it: saved at once whenever it changes.
pub(crate) struct Tags {
    pub(super) store: Store,
    file: Option<PathBuf>,
}

impl Tags {
    pub(super) fn load() -> Self {
        let file = Store::file();
        let store = file.as_deref().map(Store::load).unwrap_or_default();
        set_names(&store);
        Self { store, file }
    }

    pub(super) fn mask(&self, p: &Path) -> u8 {
        self.store.mask(p)
    }

    /// Save after a change; a failure is only said, never fatal.
    pub(super) fn save(&self) -> Result<(), String> {
        match &self.file {
            Some(f) => self.store.save(f).map_err(|e| e.to_string()),
            None => Ok(()),
        }
    }
}

/// The background check of tagged items (see `tags::check`): asked for when something may have
/// moved them, run on a worker, at most every `CHECK_EVERY` seconds.
#[derive(Default)]
pub(super) struct Checking {
    pub(super) running: bool,
    wanted: bool,
    last: Option<f64>,
}

const CHECK_EVERY: f64 = 2.0;

impl super::FileMan {
    /// Ask for a check of the tagged items.
    pub(super) fn want_tag_check(&mut self) {
        self.tag_check.wanted = true;
    }

    /// Start a check that was asked for, when none is running and the last was long enough ago.
    pub(super) fn run_tag_check(&mut self, now: f64) {
        let c = &mut self.tag_check;
        if !c.wanted || c.running {
            return;
        }
        if self.tags.store.items.is_empty() {
            c.wanted = false;
            return;
        }
        if let Some(last) = c.last {
            if now - last < CHECK_EVERY {
                return;
            }
        }
        c.wanted = false;
        c.running = true;
        c.last = Some(now);
        let items: Vec<(String, crate::tags::Item)> =
            self.tags.store.items.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            use crate::tags::check;
            let results = check::run(items, &check::RealDisk);
            let _ = tx.send(super::Msg::TagCheck(results));
        });
    }

    /// Take in what a check found; `relist` lists the open tag places again when it changed
    /// anything (not when the check came from listing one).
    pub(super) fn tag_results(&mut self, results: &[(String, PathBuf, crate::tags::check::Verdict)], relist: bool) {
        if !self.tags.store.apply(results, crate::tags::now_secs()) {
            return;
        }
        set_names(&self.tags.store);
        if let Err(e) = self.tags.save() {
            self.toast(format!("Couldn't save the tags: {e}"));
        }
        if relist {
            for i in 0..self.tabs.len() {
                if matches!(self.tabs[i].loc, Loc::Tag(_)) {
                    self.load(i);
                }
            }
        }
    }

    /// Flip tag `i` on every selected item (all on when any lacks it, else all off).
    pub(super) fn toggle_tag(&mut self, i: usize) {
        let paths: Vec<PathBuf> = self.tabs[self.active]
            .selection()
            .into_iter()
            .map(|e| e.path)
            .collect();
        if paths.is_empty() || i >= COUNT {
            return;
        }
        let changed = if let [one] = paths.as_slice() {
            self.tags.store.toggle(one, i)
        } else {
            let on = paths.iter().any(|p| self.tags.mask(p) & (1 << i) == 0);
            let mut changed = false;
            for p in &paths {
                changed |= self.tags.store.set(p, i, on);
            }
            changed
        };
        if changed {
            self.tags_changed();
        }
    }

    /// Take every tag off the selection.
    pub(super) fn clear_tags(&mut self) {
        let mut changed = false;
        for p in self.selected_paths() {
            changed |= self.tags.store.clear(&p);
        }
        if changed {
            self.tags_changed();
        }
    }

    /// The tags' names, and which the selection has, for the right-click menu.
    pub(super) fn tag_menu_state(&self) -> Vec<(String, bool)> {
        let paths = self.selected_paths();
        (0..COUNT)
            .map(|i| {
                let on = !paths.is_empty() && paths.iter().all(|p| self.tags.mask(p) & (1 << i) != 0);
                (self.tags.store.name(i).to_owned(), on)
            })
            .collect()
    }

    pub(super) fn tags_changed(&mut self) {
        // New items' identities are learned soon after.
        self.want_tag_check();
        set_names(&self.tags.store);
        if let Err(e) = self.tags.save() {
            self.toast(format!("Couldn't save the tags: {e}"));
        }
        // A tag place that is open lists again.
        for i in 0..self.tabs.len() {
            if matches!(self.tabs[i].loc, Loc::Tag(_)) {
                self.load(i);
            }
        }
    }

    /// The tag places' rows on the rail: one dot per tag that is on anything (and the open one).
    pub(super) fn rail_tags(&self, current: &Loc) -> Vec<(String, Rgba, String, super::rail::Spot)> {
        let used = self.tags.store.used();
        (0..COUNT)
            .filter(|&i| used & (1 << i) != 0 || *current == Loc::Tag(i as u8))
            .map(|i| {
                (
                    format!("tag:{i}"),
                    colour(i),
                    self.tags.store.name(i).to_owned(),
                    super::rail::Spot { loc: Loc::Tag(i as u8), kind: super::rail::Kind::Tag },
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dots_take_room_only_when_there_are_tags() {
        assert_eq!(dots_width(0), 0.0);
        assert_eq!(dots_width(0b1), DOT + 6.0);
        assert_eq!(dots_width(0b101), 2.0 * DOT + DOT_GAP + 6.0);
    }
}
