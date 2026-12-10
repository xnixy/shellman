//! The Recycle Bin as a place: loading it, restoring and deleting its items, emptying it, and the
//! buttons and menus for that.

use super::actions::{Action, Dialog};
use super::menu::item;
use super::popup::Entry;
use super::tab::{Loc, SortKey};
use super::{FileMan, FilesView, Msg};
use gpui::{
    div, px, AnyElement, Context, InteractiveElement, IntoElement, ParentElement,
    StatefulInteractiveElement, Styled,
};
use shellman_core::recycle_bin::{self, BinItem, BinState, Handle};
use shellman_gpui::Palette;
use shellman_ui::theme::glyph;

/// Width of the header's slot the two buttons take, in place of the view switch; and the least
/// it makes do with in a narrow header, the buttons showing only their glyphs.
pub(super) const BUTTONS_W: f32 = 268.0;
pub(super) const BUTTONS_LEAST_W: f32 = 76.0;

/// Which bin actions make sense now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) struct Enabled {
    pub restore: bool,
    pub delete: bool,
    pub empty: bool,
}

/// `selected` items are chosen out of `total` in the bin (before any search filter).
pub(super) fn enabled(selected: usize, total: usize) -> Enabled {
    Enabled { restore: selected > 0, delete: selected > 0, empty: total > 0 }
}

/// Actions that mean nothing to the bin: there is nothing to open, rename, paste into or make a
/// folder in, and the Windows menu and Properties would act on the bin's stored copy.
pub(super) fn blocked(action: &Action) -> bool {
    matches!(
        action,
        Action::OpenRow(_)
            | Action::OpenSelected
            | Action::Rename
            | Action::Recycle
            | Action::Clip(_)
            | Action::Paste
            | Action::NewFolder
            | Action::MenuPress(_)
            | Action::MenuOpen(..)
            | Action::MenuKey
            | Action::Properties
    )
}

/// The question asked before items are deleted for good.
pub(super) fn delete_title(names: &[String]) -> String {
    match names {
        [one] => format!("Permanently delete \"{one}\"?"),
        many => format!("Permanently delete {} items?", many.len()),
    }
}

/// "Restored 3 items", "Deleted 1 item".
pub(super) fn done_text(verb: &str, count: usize) -> String {
    format!("{verb} {count} item{}", if count == 1 { "" } else { "s" })
}

impl FileMan {
    /// List the bin on a worker thread, and tell the folder watcher which folders to follow.
    pub(super) fn load_bin(&mut self, i: usize) {
        let tab = &mut self.tabs[i];
        let (tx, id, gen) = (self.tx.clone(), tab.id, tab.gen);
        std::thread::spawn(move || {
            let result = recycle_bin::list();
            let dirs = recycle_bin::watch_dirs();
            let _ = tx.send(Msg::Bin { tab: id, gen, dirs, result });
        });
    }

    /// A listing arrived.
    pub(super) fn bin_loaded(&mut self, tab: u64, gen: u64, result: Result<Vec<BinItem>, String>) {
        let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab && t.gen == gen) else {
            return;
        };
        t.loading = false;
        match result {
            Ok(items) => {
                t.set_entries(items.iter().map(BinItem::to_entry).collect());
                t.bin = items.into_iter().map(|i| (i.path.clone(), i)).collect();
                t.rebuild_view(false);
            }
            Err(e) => {
                t.error = Some(e);
                t.entries.clear();
                t.view.clear();
                t.bin.clear();
                t.selected.clear();
                t.cursor = None;
                t.anchor = None;
            }
        }
    }

    /// Re-list every tab that shows the bin.
    pub(super) fn reload_bins(&mut self) {
        for i in 0..self.tabs.len() {
            if self.tabs[i].loc == Loc::Bin {
                self.load(i);
            }
        }
    }

    /// Opening the bin lists newest first, which is what you look for there; leaving it puts the
    /// tab's own sort back.
    pub(super) fn bin_sort(&mut self, i: usize) {
        let tab = &mut self.tabs[i];
        if tab.loc == Loc::Bin {
            if tab.sort_before_bin.is_none() {
                tab.sort_before_bin = Some((tab.sort, tab.ascending));
            }
            (tab.sort, tab.ascending) = (SortKey::Modified, false);
            tab.dirty = true;
        } else if let Some((sort, ascending)) = tab.sort_before_bin.take() {
            (tab.sort, tab.ascending) = (sort, ascending);
            tab.dirty = true;
        }
    }

    /// The handles of the selected items.
    fn bin_selection(&self) -> Vec<(String, Handle)> {
        let tab = &self.tabs[self.active];
        tab.selection()
            .iter()
            .filter_map(|e| tab.bin.get(&e.path))
            .map(|i| (i.name.clone(), i.handle.clone()))
            .collect()
    }

    pub(super) fn bin_restore(&mut self) {
        let items = self.bin_selection();
        if items.is_empty() {
            return;
        }
        let (count, hwnd) = (items.len(), self.hwnd);
        let handles: Vec<Handle> = items.into_iter().map(|(_, h)| h).collect();
        self.run_bin(done_text("Restored", count), move || recycle_bin::restore(hwnd, &handles));
    }

    /// Ask before deleting the selection for good.
    pub(super) fn bin_ask_delete(&mut self) {
        let items = self.bin_selection();
        if !items.is_empty() {
            let (names, handles) = items.into_iter().unzip();
            self.dialog = Some(Dialog::BinDelete(handles, names));
        }
    }

    pub(super) fn bin_delete(&mut self, handles: Vec<Handle>) {
        let (count, hwnd) = (handles.len(), self.hwnd);
        self.run_bin(done_text("Deleted", count) + " for good", move || recycle_bin::delete(hwnd, &handles));
    }

    /// Ask how much is in the bin, then confirm. The count comes back as `Msg::BinState`.
    pub(super) fn bin_ask_empty(&self) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Msg::BinState(recycle_bin::state()));
        });
    }

    pub(super) fn bin_empty(&mut self) {
        let hwnd = self.hwnd;
        self.run_bin("Recycle Bin emptied".into(), move || recycle_bin::empty(hwnd));
    }

    /// Run a bin operation on a worker thread; its result arrives as `Msg::BinDone`.
    fn run_bin(&self, done: String, work: impl FnOnce() -> Result<(), String> + Send + 'static) {
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = work().map(|()| done);
            let _ = tx.send(Msg::BinDone(result));
        });
    }

    /// What the bin says about itself, for the confirmation of an empty.
    pub(super) fn bin_state_arrived(&mut self, state: Option<BinState>) {
        match state {
            Some(s) if !s.is_empty() => self.dialog = Some(Dialog::BinEmpty(s)),
            Some(_) => self.toast("Recycle Bin is already empty"),
            None => self.toast("Couldn't read the Recycle Bin"),
        }
    }

    /// Go to the folder the first selected item was deleted from and select the item's name there.
    pub(super) fn bin_show_original(&mut self) {
        let tab = &self.tabs[self.active];
        let original = tab
            .selection()
            .first()
            .and_then(|e| tab.bin.get(&e.path))
            .map(|i| i.original.clone());
        let Some(original) = original else { return };
        if original.parent().is_none() {
            return self.toast("That folder no longer exists");
        }
        self.probe(super::Probed::BinOriginal(original));
    }

    /// The original locations of the selection, one per line, for the clipboard.
    pub(super) fn bin_copy_paths(&mut self) {
        let tab = &self.tabs[self.active];
        let text: Vec<String> = tab
            .selection()
            .iter()
            .filter_map(|e| tab.bin.get(&e.path))
            .map(|i| format!("\"{}\"", i.original.display()))
            .collect();
        if !text.is_empty() {
            self.pending_clipboard_text = Some(text.join(" "));
            self.toast("Original path copied");
        }
    }
}

impl FilesView {
    /// Restore and Empty Recycle Bin pills for the header.
    pub(super) fn render_bin_buttons(
        &self,
        avail_w: f32,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tab = &self.app.tabs[self.app.active];
        let on = enabled(tab.selected.len(), tab.entries.len());
        let compact = avail_w <= (BUTTONS_W + BUTTONS_LEAST_W) / 2.0;

        let pill_btn = |id: &'static str, g: char, label: &'static str, is_on: bool, danger: bool, action: Action| {
            let bg = if danger && is_on {
                p.danger_bg
            } else {
                p.surface0
            };
            let border = if p.high_contrast {
                p.text
            } else if danger && is_on {
                p.danger
            } else {
                p.border
            };
            let fg = if !is_on {
                p.muted
            } else if danger {
                p.danger_text
            } else {
                p.text
            };
            let mut el = div()
                .id(id)
                .h(px(30.0))
                .px(px(if compact { 10.0 } else { 12.0 }))
                .rounded(px(8.0))
                .bg(bg)
                .border_1()
                .border_color(border)
                .opacity(if is_on { 1.0 } else { 0.45 })
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    div()
                        .font_family("Segoe Fluent Icons")
                        .text_size(px(12.5))
                        .text_color(if is_on && !danger { p.accent_text } else { fg })
                        .child(g.to_string()),
                );
            if !compact {
                el = el.child(div().text_size(px(12.5)).text_color(fg).child(label));
            }
            if is_on {
                el = el
                    .cursor_pointer()
                    .hover(|s| s.bg(if danger { p.danger_bg } else { p.surface1 }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.queue_action(action.clone());
                    }));
            }
            el
        };

        div()
            .flex()
            .items_center()
            .gap(px(8.0))
            .child(pill_btn(
                "bin-restore",
                glyph::UNDO,
                "Restore",
                on.restore,
                false,
                Action::BinRestore,
            ))
            .child(pill_btn(
                "bin-empty",
                glyph::DELETE,
                "Empty Recycle Bin",
                on.empty,
                true,
                Action::BinEmpty,
            ))
            .into_any_element()
    }
}

/// The right-click menu of an item in the bin.
pub(super) fn item_entries() -> Vec<Entry<Action>> {
    vec![
        item(Action::BinRestore, glyph::UNDO, "Restore"),
        Entry::separator(),
        item(Action::BinDelete, glyph::DELETE, "Delete permanently").hint("Del").danger(),
        item(Action::BinShowOriginal, glyph::FOLDER, "Show in original folder"),
        item(Action::CopyPath, glyph::COPY, "Copy original path").hint("Ctrl+Shift+C"),
    ]
}

/// The right-click menu of the empty space in the bin.
pub(super) fn backdrop_entries(no_items: bool) -> Vec<Entry<Action>> {
    let mut e = Vec::new();
    if !no_items {
        e.push(item(Action::BinEmpty, glyph::DELETE, "Empty Recycle Bin").danger());
    }
    e.push(item(Action::Refresh, glyph::REFRESH, "Refresh").hint("F5"));
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_follow_selection_and_contents() {
        assert_eq!(enabled(0, 0), Enabled { restore: false, delete: false, empty: false });
        assert_eq!(enabled(0, 5), Enabled { restore: false, delete: false, empty: true });
        assert_eq!(enabled(2, 5), Enabled { restore: true, delete: true, empty: true });
    }

    #[test]
    fn nothing_in_the_bin_opens_or_changes() {
        for a in [Action::OpenSelected, Action::OpenRow(0), Action::Rename, Action::Paste, Action::NewFolder] {
            assert!(blocked(&a), "{a:?}");
        }
        assert!(blocked(&Action::MenuKey) && blocked(&Action::MenuPress(None)) && blocked(&Action::Properties));
        for a in [Action::Refresh, Action::SelectAll, Action::BinDelete, Action::BinRestore, Action::BinEmpty, Action::CopyPath] {
            assert!(!blocked(&a), "{a:?}");
        }
    }

    #[test]
    fn confirmation_and_result_text() {
        assert_eq!(delete_title(&["a.txt".into()]), "Permanently delete \"a.txt\"?");
        assert_eq!(delete_title(&["a".into(), "b".into()]), "Permanently delete 2 items?");
        assert_eq!(done_text("Restored", 1), "Restored 1 item");
        assert_eq!(done_text("Restored", 3), "Restored 3 items");
    }

    #[test]
    fn the_bins_menus() {
        let labels = |e: Vec<Entry<Action>>| -> Vec<(String, bool)> {
            e.into_iter()
                .map(|e| match e {
                    Entry::Item(i) => (i.label, i.danger),
                    _ => ("-".into(), false),
                })
                .collect()
        };
        assert_eq!(
            labels(item_entries()),
            [
                ("Restore".into(), false),
                ("-".into(), false),
                ("Delete permanently".into(), true),
                ("Show in original folder".into(), false),
                ("Copy original path".into(), false)
            ]
        );
        assert_eq!(labels(backdrop_entries(false)), [("Empty Recycle Bin".into(), true), ("Refresh".into(), false)]);
        assert_eq!(labels(backdrop_entries(true)), [("Refresh".to_string(), false)]);
    }
}
