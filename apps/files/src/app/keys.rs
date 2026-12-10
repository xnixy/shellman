//! Keyboard shortcuts for Files (GPUI `KeyDownEvent` dispatch).

use super::actions::Action;
use super::tab::Loc;
use super::ROW_H;
use crate::settings::ViewMode;
use shellman_core::fsops::Op;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ClipOp {
    Copy,
    Cut,
    Paste,
}

/// Resolves Copy / Copy as path (`Some(true)`), Cut, and Paste from modifier + key state.
pub(super) fn clip_keys_state(ctrl: bool, shift: bool, op: Option<ClipOp>) -> (Option<bool>, bool, bool) {
    let shift_delete = shift && !ctrl;
    let mut copy = None;
    let mut cut = false;
    let mut paste = false;
    match op {
        Some(ClipOp::Copy) => copy = Some(shift && ctrl),
        Some(ClipOp::Cut) if !shift_delete => cut = true,
        Some(ClipOp::Paste) => paste = true,
        _ => {}
    }
    (copy, cut, paste)
}

/// Whether the Menu (application) key went down since the last poll while this window is active.
pub(super) fn menu_key_pressed(focused: bool) -> bool {
    use std::sync::atomic::{AtomicBool, Ordering};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_APPS};
    static WAS_DOWN: AtomicBool = AtomicBool::new(false);
    let down = unsafe { GetAsyncKeyState(i32::from(VK_APPS.0)) } as u16 & 0x8000 != 0;
    let was = WAS_DOWN.swap(down, Ordering::Relaxed);
    down && !was && focused
}

impl super::FileMan {
    /// Handle one GPUI keydown event. Returns `true` when handled so callers can stop propagation.
    pub(super) fn handle_key_down(
        &mut self,
        ev: &gpui::KeyDownEvent,
        typing: bool,
        actions: &mut Vec<Action>,
    ) -> bool {
        let key = ev.keystroke.key.as_str();
        let mods = &ev.keystroke.modifiers;
        let ctrl = mods.control || mods.platform;
        let shift = mods.shift;
        let alt = mods.alt;
        let plain = !ctrl && !shift && !alt;

        // Picker Escape closes menus/replace confirmation first, else cancels the picker.
        if key == "escape" && plain && self.pick.is_some() {
            if self.menu.is_open() {
                self.menu.close();
                return true;
            }
            if !self.dialog.is_some() && !typing {
                actions.push(Action::PickEscape);
                return true;
            }
            return false;
        }

        if self.dialog.is_some() || self.menu.is_open() {
            if key == "escape" && self.menu.is_open() {
                self.menu.close();
                return true;
            }
            return false;
        }

        // Global shortcuts active even while a text field has focus.
        if ctrl && !alt && !shift && key == "l" {
            self.focus_path = true;
            return true;
        }
        if ctrl && !alt && !shift && key == "f" {
            self.focus_search = true;
            return true;
        }
        if ctrl && !alt && !shift && key == "h" {
            actions.push(Action::ToggleHidden);
            return true;
        }
        if ctrl && !alt && !shift && key == "t" {
            actions.push(Action::NewTab(self.tabs[self.active].loc.clone()));
            return true;
        }
        if ctrl && !alt && !shift && key == "w" {
            actions.push(Action::CloseTab(self.active));
            return true;
        }
        if ctrl && shift && !alt && key == "tab" {
            let n = self.tabs.len();
            actions.push(Action::SwitchTab((self.active + n - 1) % n));
            return true;
        }
        if ctrl && !shift && !alt && key == "tab" {
            actions.push(Action::SwitchTab((self.active + 1) % self.tabs.len()));
            return true;
        }
        if alt && !ctrl && !shift && key == "left" {
            actions.push(Action::Back);
            return true;
        }
        if alt && !ctrl && !shift && key == "right" {
            actions.push(Action::Forward);
            return true;
        }
        if alt && !ctrl && !shift && key == "up" {
            actions.push(Action::Up);
            return true;
        }
        if plain && key == "f5" {
            actions.push(Action::Refresh);
            return true;
        }
        if ctrl && shift && !alt && key == "n" {
            actions.push(Action::NewFolder);
            return true;
        }
        if shift && !ctrl && !alt && key == "f10" {
            actions.push(Action::MenuKey);
            return true;
        }
        if alt && !ctrl && !shift && key == "enter" {
            actions.push(Action::Properties);
            return true;
        }
        if ctrl && !alt && !shift && key == "1" {
            actions.push(Action::SetView(ViewMode::List));
            return true;
        }
        if ctrl && !alt && !shift && key == "2" {
            actions.push(Action::SetView(ViewMode::Grid));
            return true;
        }

        if typing {
            return false;
        }

        match key {
            "backspace" if plain => {
                actions.push(Action::Back);
                return true;
            }
            "enter" if plain => {
                actions.push(Action::OpenSelected);
                return true;
            }
            "f2" if plain => {
                actions.push(Action::Rename);
                return true;
            }
            "delete" if plain => {
                actions.push(if self.tabs[self.active].loc == Loc::Bin {
                    Action::BinDelete
                } else {
                    Action::Recycle
                });
                return true;
            }
            "a" if ctrl && !shift && !alt => {
                actions.push(Action::SelectAll);
                return true;
            }
            "c" if ctrl && !alt => {
                let (copy, _, _) = clip_keys_state(ctrl, shift, Some(ClipOp::Copy));
                match copy {
                    Some(true) => actions.push(Action::CopyPath),
                    Some(false) => actions.push(Action::Clip(Op::Copy)),
                    None => {}
                }
                return true;
            }
            "x" if ctrl && !alt => {
                let (_, cut, _) = clip_keys_state(ctrl, shift, Some(ClipOp::Cut));
                if cut {
                    actions.push(Action::Clip(Op::Move));
                }
                return true;
            }
            "v" if ctrl && !shift && !alt => {
                let (_, _, paste) = clip_keys_state(ctrl, shift, Some(ClipOp::Paste));
                if paste {
                    actions.push(Action::Paste);
                }
                return true;
            }
            "insert" if shift && !ctrl && !alt => {
                actions.push(Action::Paste);
                return true;
            }
            "space" if ctrl && !shift && !alt => {
                actions.push(Action::ToggleCursor);
                return true;
            }
            _ => {}
        }

        // The bin is always a list, whatever the view is set to.
        let grid = !self.listed();
        let (line, line_h) = if grid {
            (self.grid_cols.max(1), self.grid_line_h)
        } else {
            (1, ROW_H)
        };
        let tab = &mut self.tabs[self.active];
        let n = tab.view.len();
        if n == 0 {
            return false;
        }
        let page = ((tab.list_height / line_h) as usize).max(1) * line;
        let cur = tab.cursor;
        let shift_mode = if shift && !ctrl && !alt {
            Some(true)
        } else if ctrl && !shift && !alt {
            None
        } else if plain {
            Some(false)
        } else {
            return false;
        };

        let target = match key {
            "down" => Some(cur.map_or(0, |c| line_down(c, line, n))),
            "up" => Some(cur.map_or(0, |c| line_up(c, line))),
            "right" if grid => Some(cur.map_or(0, |c| (c + 1).min(n - 1))),
            "left" if grid => Some(cur.map_or(0, |c| c.saturating_sub(1))),
            "pagedown" => Some(cur.map_or(0, |c| (c + page).min(n - 1))),
            "pageup" => Some(cur.map_or(0, |c| c.saturating_sub(page))),
            "home" => Some(0),
            "end" => Some(n - 1),
            "escape" if plain => {
                tab.selected.clear();
                return true;
            }
            _ => None,
        };
        if let Some(t) = target {
            match shift_mode {
                Some(true) => tab.select_range(t),
                Some(false) => tab.select_only(t),
                None => tab.cursor = Some(t),
            }
            tab.scroll_to_cursor = true;
            return true;
        }
        false
    }
}

/// The item under `c` on the next line of `line` items, out of `n`: the last item when the next
/// line is short of this column, and `c` itself on the last line.
fn line_down(c: usize, line: usize, n: usize) -> usize {
    if c + line < n {
        c + line
    } else if c / line < (n - 1) / line {
        n - 1
    } else {
        c.min(n - 1)
    }
}

/// The item over `c` on the line before; `c` itself on the first line.
fn line_up(c: usize, line: usize) -> usize {
    if c >= line { c - line } else { c }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_and_down_move_by_a_line_and_stop_at_the_edges() {
        // Cards four to a line, ten of them: lines 0-3, 4-7, 8-9.
        assert_eq!(line_down(1, 4, 10), 5);
        assert_eq!(line_down(6, 4, 10), 9, "the short last line: its last card");
        assert_eq!(line_down(9, 4, 10), 9, "the last line: no move");
        assert_eq!(line_down(8, 4, 10), 8);
        assert_eq!(line_up(5, 4), 1);
        assert_eq!(line_up(2, 4), 2, "the first line: no move sideways");
        // A list: one to a line.
        assert_eq!(line_down(3, 1, 10), 4);
        assert_eq!(line_down(9, 1, 10), 9);
        assert_eq!(line_up(0, 1), 0);
    }

    #[test]
    fn clipboard_events_are_the_clipboard_keys() {
        assert_eq!(clip_keys_state(true, false, Some(ClipOp::Copy)), (Some(false), false, false));
        assert_eq!(clip_keys_state(true, true, Some(ClipOp::Copy)), (Some(true), false, false), "copy as path");
        assert_eq!(clip_keys_state(true, false, Some(ClipOp::Cut)), (None, true, false));
        assert_eq!(clip_keys_state(false, false, Some(ClipOp::Cut)), (None, true, false));
        assert_eq!(clip_keys_state(false, false, Some(ClipOp::Copy)).0, Some(false));
        assert_eq!(clip_keys_state(false, true, Some(ClipOp::Cut)), (None, false, false));
        assert!(clip_keys_state(true, false, Some(ClipOp::Paste)).2);
        assert_eq!(clip_keys_state(false, false, None), (None, false, false));
    }
}
