//! Everything the UI can ask for: actions, dialogs, renames, and what each action does.

use super::tab::Loc;
use shellman_core::fsops::{self, Entry, Op};
use shellman_core::recycle_bin::{BinState, Handle};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub(super) enum Action {
    Navigate(Loc),
    NewTab(Loc),
    CloseTab(usize),
    SwitchTab(usize),
    Back,
    Forward,
    Up,
    Refresh,
    OpenRow(usize),
    OpenSelected,
    Rename,
    Recycle,
    Clip(Op),
    Paste,
    /// Shortcuts to the clipboard's items, in this folder.
    PasteShortcut,
    NewFolder,
    CopyPath,
    /// In the Recycle Bin: go to the folder the selected item came from and select it there.
    BinShowOriginal,
    SelectAll,
    /// Ctrl+H, as in Explorer: show or hide hidden files.
    ToggleHidden,
    SetView(crate::settings::ViewMode),
    /// The right button went down on a row (or the background, None): start reading its menu.
    MenuPress(Option<usize>),
    /// A right click on a row (or the background, None) at this point: open its menu. With
    /// Shift held, the extra entries Explorer shows then are asked for too.
    MenuOpen(Option<usize>, super::geom::Pos2, bool),
    /// Shift+F10: the menu for the selection, or the folder.
    MenuKey,
    /// Go to the folder `path` is in and select it there ("Open file location").
    Reveal(PathBuf),
    /// Explorer's Properties sheet for the selected item, or the folder.
    Properties,
    /// In the Recycle Bin: put the selection back.
    BinRestore,
    /// In the Recycle Bin: delete the selection for good, after asking.
    BinDelete,
    /// In the Recycle Bin: delete everything for good, after asking.
    BinEmpty,
    /// Pin a folder to the sidebar, or unpin it when it is pinned.
    TogglePin(PathBuf),
    /// Hide, or bring back, an app's entry in the sidebar, by its id.
    HidePlace(String),
    ShowPlace(String),
    /// Picker mode's Esc: put away the replace question, or cancel.
    PickEscape,
    /// Put this tag (from 0) on the selection, or take it off.
    ToggleTag(usize),
    /// Take every tag off the selection.
    ClearTags,
    /// Show or hide the details box.
    ToggleDetails,
    /// Ctrl+Space: select or unselect the item under the cursor.
    ToggleCursor,
    /// Open a terminal in this folder (the one chosen in `terminal.json`).
    OpenTerminal(PathBuf),
    /// Start this program as administrator, behind the UAC prompt.
    RunAsAdmin(PathBuf),
    /// Open this file in shellman's Notepad, which sits beside Files.
    OpenInNotepad(PathBuf),
    /// Sort by this key; the key it is sorted by already turns the order around.
    SortBy(super::tab::SortKey),
    /// Sort ascending (true) or descending.
    SortOrder(bool),
    /// Move or copy the selection into this folder (Move to / Copy to).
    SendTo(Op, PathBuf),
    /// Move to / Copy to: choose the folder in Files' picker.
    ChooseDest(Op),
    /// Picker mode: show files of this type (an index into the request's types).
    PickType(usize),
}

pub(super) struct Rename {
    pub(super) path: PathBuf,
    pub(super) text: String,
    pub(super) focus: bool,
}

pub(super) enum Dialog {
    Recycle(Vec<PathBuf>),
    /// A delete of `paths`, of which `doomed` cannot go to the Recycle Bin and would be deleted
    /// for good.
    Permanent { paths: Vec<PathBuf>, doomed: Vec<PathBuf> },
    /// Items to delete for good, and their names for the question.
    BinDelete(Vec<Handle>, Vec<String>),
    /// Emptying the whole bin, with what is in it.
    BinEmpty(BinState),
}

impl super::FileMan {
    pub(super) fn apply(&mut self, action: Action) {
        let Some(action) = self.pick_action(action) else {
            return;
        };
        let show_hidden = self.settings.show_hidden;
        if self.tabs[self.active].loc == Loc::Bin && super::bin::blocked(&action) {
            return;
        }
        match action {
            Action::SortBy(key) => {
                let tab = &mut self.tabs[self.active];
                (tab.sort, tab.ascending) = super::controls::sort_by((tab.sort, tab.ascending), key);
                tab.dirty = true;
            }
            Action::SortOrder(ascending) => {
                let tab = &mut self.tabs[self.active];
                tab.ascending = ascending;
                tab.dirty = true;
            }
            Action::SendTo(op, dest) => self.send_to(op, self.selected_paths(), dest),
            Action::ChooseDest(op) => self.choose_dest(op),
            Action::PickType(i) => self.pick_set_type(i),
            Action::TogglePin(p) => self.toggle_pin(p),
            Action::HidePlace(id) => self.set_place_hidden(&id, true),
            Action::ShowPlace(id) => self.set_place_hidden(&id, false),
            Action::BinRestore => self.bin_restore(),
            Action::BinShowOriginal => self.bin_show_original(),
            Action::BinDelete => self.bin_ask_delete(),
            Action::BinEmpty => self.bin_ask_empty(),
            Action::CopyPath if self.tabs[self.active].loc == Loc::Bin => self.bin_copy_paths(),
            Action::Navigate(loc) => self.navigate(loc),
            Action::NewTab(loc) => {
                self.commit_rename();
                self.active = self.push_tab(loc);
                self.shown_tab();
                self.save_pending = true;
            }
            Action::CloseTab(i) => {
                if self.tabs.len() > 1 && i < self.tabs.len() {
                    self.commit_rename();
                    self.tabs.remove(i);
                    if self.active > i || self.active >= self.tabs.len() {
                        self.active = self.active.saturating_sub(1);
                    }
                    self.shown_tab();
                    self.save_pending = true;
                }
            }
            Action::SwitchTab(i) => {
                if i < self.tabs.len() && i != self.active {
                    self.commit_rename();
                    self.active = i;
                    self.shown_tab();
                }
            }
            Action::Back => {
                let tab = &mut self.tabs[self.active];
                if let Some(prev) = tab.back.pop() {
                    let cur = std::mem::replace(&mut tab.loc, prev);
                    tab.fwd.push(cur.clone());
                    self.arrive();
                    // Land on the folder we came out of.
                    if let Loc::Dir(p) = cur {
                        self.tabs[self.active].select_after_load = Some((p, false));
                    }
                }
            }
            Action::Forward => {
                let tab = &mut self.tabs[self.active];
                if let Some(next) = tab.fwd.pop() {
                    let cur = std::mem::replace(&mut tab.loc, next);
                    tab.back.push(cur);
                    self.arrive();
                }
            }
            Action::Up => {
                let cur = self.tabs[self.active].loc.clone();
                if let Some(parent) = cur.parent() {
                    self.navigate(parent);
                    if let Loc::Dir(p) = cur {
                        self.tabs[self.active].select_after_load = Some((p, false));
                    }
                }
            }
            Action::Refresh => self.load(self.active),
            Action::OpenRow(r) => {
                // The row is from the frame that was clicked; a listing that came in since may
                // have fewer.
                if let Some(e) = self.tabs[self.active].view.get(r).map(|&i| self.tabs[self.active].entries[i].clone()) {
                    self.open_entry(&e, false);
                }
            }
            Action::OpenSelected => {
                let sel = self.tabs[self.active].selection();
                let many = sel.len() > 1;
                for e in &sel {
                    self.open_entry(e, many);
                }
            }
            Action::Rename => {
                let tab = &mut self.tabs[self.active];
                let row = tab.cursor.filter(|&c| c < tab.view.len() && tab.selected.contains(&tab.entry(c).path));
                let row = row.or_else(|| tab.selection().first().and_then(|e| tab.row_of(&e.path)));
                if let Some(r) = row {
                    // The box is drawn in the item's row, so the row is brought into view.
                    tab.cursor = Some(r);
                    tab.scroll_to_cursor = true;
                    let e = tab.entry(r);
                    self.rename = Some(Rename {
                        path: e.path.clone(),
                        text: e.name.clone(),
                        focus: true,
                    });
                }
            }
            Action::Recycle => {
                let paths: Vec<PathBuf> = self.tabs[self.active]
                    .selection()
                    .into_iter()
                    .map(|e| e.path)
                    .collect();
                self.recycle(paths, true);
            }
            Action::Clip(op) => self.clip_put(op == Op::Move),
            Action::Paste => self.paste(),
            Action::PasteShortcut => self.paste_shortcut(),
            Action::NewFolder => {
                let Some(dir) = self.tabs[self.active].loc.dir().map(Path::to_path_buf) else {
                    return;
                };
                match fsops::create_new_dir(&dir, "New folder") {
                    Ok(path) => {
                        self.tabs[self.active].select_after_load = Some((path, true));
                        self.load(self.active);
                    }
                    Err(e) => self.toast(format!("Couldn't make a folder: {e}")),
                }
            }
            Action::CopyPath => {
                let tab = &self.tabs[self.active];
                let sel = tab.selection();
                let text = if sel.is_empty() {
                    tab.loc
                        .dir()
                        .map(|d| d.display().to_string())
                        .unwrap_or_default()
                } else {
                    sel.iter()
                        .map(|e| format!("\"{}\"", e.path.display()))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                if !text.is_empty() {
                    self.pending_clipboard_text = Some(text);
                    self.toast("Path copied");
                }
            }
            Action::ToggleHidden => {
                self.settings.show_hidden = !self.settings.show_hidden;
                for t in &mut self.tabs {
                    t.dirty = true;
                }
                self.save_pending = true;
            }
            Action::SelectAll => {
                let tab = &mut self.tabs[self.active];
                tab.selected = tab
                    .view
                    .iter()
                    .map(|&i| tab.entries[i].path.clone())
                    .collect();
                // Shift+arrows go on from the first item, as in Explorer.
                if !tab.view.is_empty() {
                    tab.anchor = Some(0);
                    tab.cursor = tab.cursor.or(Some(0));
                }
            }
            Action::MenuPress(row) => {
                if let Some(t) = self.menu_target(row, false) {
                    self.menu.warm(&t);
                }
            }
            Action::MenuOpen(row, pos, extended) => self.open_menu(row, pos, extended),
            Action::MenuKey => {
                let tab = &self.tabs[self.active];
                let row = tab.cursor.filter(|&c| c < tab.view.len() && tab.selected.contains(&tab.entry(c).path));
                let at = row
                    .and_then(|r| self.row_rects.get(&r).copied())
                    .filter(|r| r.intersects(tab.view_rect));
                let pos = super::menu::key_point(at, self.last_pointer, self.viewport_rect);
                self.open_menu(row, pos, false);
            }
            Action::OpenTerminal(dir) => {
                std::thread::spawn(move || {
                    if let Err(e) = shellman_core::terminal::open_at(&dir) {
                        eprintln!("files: {e}");
                    }
                });
            }
            Action::OpenInNotepad(file) => {
                let notepad = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|d| d.join("shellman-notepad.exe")));
                if let Some(notepad) = notepad {
                    if let Err(e) = std::process::Command::new(notepad).arg(&file).spawn() {
                        eprintln!("files: could not start Notepad: {e}");
                    }
                }
            }
            Action::RunAsAdmin(program) => {
                // The worker waits for the prompt; the shell's `runas` wants COM on its thread.
                std::thread::spawn(move || {
                    unsafe {
                        let _ = windows::Win32::System::Com::CoInitializeEx(
                            None,
                            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                        );
                    }
                    shellman_core::apps_index::admin::launch(&program.to_string_lossy());
                });
            }
            // Whether its folder is there is looked at on a worker (see `probed`).
            Action::Reveal(path) => self.probe(super::Probed::Reveal(path)),
            Action::Properties => {
                let tab = &self.tabs[self.active];
                let target = match tab.selection().first() {
                    Some(e) => Some(e.path.clone()),
                    None => tab.loc.dir().map(Path::to_path_buf),
                };
                if let Some(p) = target {
                    shellman_core::shell_menu::properties(self.hwnd, &p);
                }
            }
            // Only picker mode has it, and `pick_action` took it.
            Action::PickEscape => {}
            Action::ToggleTag(i) => self.toggle_tag(i),
            Action::ClearTags => self.clear_tags(),
            Action::ToggleDetails => self.toggle_details(),
            Action::ToggleCursor => {
                let tab = &mut self.tabs[self.active];
                let sel = super::select::toggle_cursor(&tab.sel());
                tab.set_sel(sel);
            }
            Action::SetView(view) => {
                self.settings.view = view;
                self.tabs[self.active].scroll_to_cursor = true;
                self.save_pending = true;
            }
        }
        let _ = show_hidden;
    }

    /// In picker mode some actions mean something else (Enter and double clicks choose; a new
    /// tab is the same tab) and some are not there (tabs, the bin). None when it is handled.
    fn pick_action(&mut self, action: Action) -> Option<Action> {
        if self.pick.is_none() {
            return Some(action);
        }
        match action {
            Action::NewTab(Loc::Bin) | Action::Navigate(Loc::Bin) => None,
            Action::NewTab(loc) => Some(Action::Navigate(loc)),
            Action::CloseTab(_) | Action::SwitchTab(_) => None,
            Action::OpenSelected => {
                self.pick_submit();
                None
            }
            Action::OpenRow(r) => {
                self.pick_open_row(r);
                None
            }
            Action::PickEscape => {
                self.pick_escape();
                None
            }
            other => Some(other),
        }
    }

    fn navigate(&mut self, loc: Loc) {
        let tab = &mut self.tabs[self.active];
        if tab.loc == loc {
            self.load(self.active);
            return;
        }
        let old = std::mem::replace(&mut tab.loc, loc);
        tab.back.push(old);
        tab.fwd.clear();
        self.arrive();
    }

    /// After another tab is brought to the front: it scrolls back to where it was left (the
    /// scrolled view is shared by every tab), and nothing of the last tab's is still being edited.
    fn shown_tab(&mut self) {
        let tab = &mut self.tabs[self.active];
        tab.scroll_to = Some(tab.list_offset);
        tab.band = None;
        self.rename = None;
        self.editing_path = None;
    }

    /// Reset the active tab for the folder it now shows, and list it.
    pub(super) fn arrive(&mut self) {
        let tab = &mut self.tabs[self.active];
        tab.entries.clear();
        tab.bin.clear();
        tab.view.clear();
        tab.selected.clear();
        tab.cursor = None;
        tab.anchor = None;
        tab.filter.clear();
        tab.expect_new = None;
        // Every tab shares the one scrolled view: a new folder starts at its top, not where the
        // last one was left.
        tab.list_offset = 0.0;
        tab.scroll_to = Some(0.0);
        self.thumbs.cancel_pending();
        self.counts.cancel();
        self.bin_sort(self.active);
        self.rename = None;
        self.editing_path = None;
        self.save_pending = true;
        self.load(self.active);
    }

    /// What the menu for `row` (or the background) acts on: the selection when the row is in it,
    /// else just the row. `extended` asks for the extra shell entries.
    pub(super) fn menu_target(&self, row: Option<usize>, extended: bool) -> Option<shellman_core::shell_menu::Target> {
        let tab = &self.tabs[self.active];
        // A tag place has no folder: the item's own stands in, for an item's menu only.
        let folder = match (&tab.loc, row) {
            (Loc::Tag(_), Some(r)) if r < tab.view.len() => tab.entry(r).path.parent()?.to_path_buf(),
            _ => tab.loc.dir()?.to_path_buf(),
        };
        let items: Vec<PathBuf> = match row {
            None => Vec::new(),
            Some(r) if r >= tab.view.len() => return None,
            Some(r) if tab.selected.contains(&tab.entry(r).path) => {
                tab.selection().into_iter().map(|e| e.path).collect()
            }
            Some(r) => vec![tab.entry(r).path.clone()],
        };
        Some(shellman_core::shell_menu::Target { folder, items, extended })
    }

    /// Open the menu for `row` (or the background) at `pos`. Files' own entries show this frame;
    /// the shell's join them as they arrive.
    fn open_menu(&mut self, row: Option<usize>, pos: super::geom::Pos2, extended: bool) {
        let Some(target) = self.menu_target(row, extended) else { return };
        let background = row.is_none();
        if background {
            self.tabs[self.active].selected.clear();
        }
        let has_clip = (self.clip.can_paste(), self.clip.has_files());
        // Whether the one item is a folder, from the listing: the disk is not asked here.
        let tab = &self.tabs[self.active];
        let is_dir = match target.items.as_slice() {
            [one] => tab.row_of(one).is_some_and(|r| tab.entry(r).is_dir),
            _ => false,
        };
        let pinned = self.settings.pins.clone();
        let tags = self.tag_menu_state();
        self.menu.open(pos, target, is_dir, background, has_clip, &pinned, &tags, self.scale);
    }

    fn open_entry(&mut self, e: &Entry, many: bool) {
        if e.is_dir {
            if many {
                self.push_tab(Loc::Dir(e.path.clone()));
            } else {
                self.navigate(Loc::Dir(e.path.clone()));
            }
        } else {
            fsops::open(&e.path);
        }
    }

    pub(super) fn commit_rename(&mut self) {
        let Some(r) = self.rename.take() else { return };
        let new_name = r.text.trim();
        let old_name = r.path.file_name().map(|n| n.to_string_lossy().into_owned());
        if Some(new_name) == old_name.as_deref() {
            return;
        }
        if let Err(why) = fsops::check_name(new_name) {
            self.toast(why);
            return;
        }
        let Some(parent) = r.path.parent() else {
            return;
        };
        let target = parent.join(new_name);
        // Never over another item: no look first (something can appear between the look and the
        // rename), the rename itself refuses. A change of case only renames the same item.
        match fsops::rename_no_replace(&r.path, &target) {
            Ok(()) => {
                if self.tags.store.rekey(&r.path, &target) {
                    self.tags_changed();
                }
                // The item stays selected under its new name; alone, the cursor goes to it too.
                let tab = &mut self.tabs[self.active];
                if tab.renamed(&r.path, &target) {
                    tab.select_after_load = Some((target, false));
                }
                self.load(self.active);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                self.toast(format!("There is already an item named {new_name}"))
            }
            Err(e) => self.toast(format!("Couldn't rename: {e}")),
        }
    }

    // ---------------------------------------------------------------- drawing
}
