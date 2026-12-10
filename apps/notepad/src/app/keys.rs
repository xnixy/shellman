//! The keyboard: Notepad's shortcuts, the find bar's and dialogs' keys, and moving and editing in
//! the text. Typed characters do not come here: they reach the text through the IME's input
//! handler (`editor.rs`), as everywhere in GPUI.

use super::{Cmd, Dialog, NotepadView};
use crate::history::Kind;
use crate::text::Pos;
use gpui::{Context, Focusable, KeyDownEvent, Window};

impl NotepadView {
    pub(crate) fn on_key_down(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let key = k.key.as_str();
        let (ctrl, shift, alt) = (k.modifiers.control, k.modifiers.shift, k.modifiers.alt);
        if self.dialog.is_some() {
            if self.dialog_key(key, window, cx) {
                cx.stop_propagation();
            }
            return;
        }
        if let Some(cmd) = shortcut(key, ctrl, shift, alt) {
            cx.stop_propagation();
            self.run(cmd, window, cx);
            return;
        }
        if (alt && !ctrl && matches!(key, "f" | "e" | "v")) || (key == "f10" && !shift && !ctrl && !alt) {
            cx.stop_propagation();
            let which = match key {
                "e" => "edit",
                "v" => "view",
                _ => "file",
            };
            self.open_bar_menu(which, true, window, cx);
            return;
        }
        let find_field = self.find.find_field.read(cx).focus_handle(cx);
        let replace_field = self.find.replace_field.read(cx).focus_handle(cx);
        let in_find = find_field.is_focused(window);
        if in_find || replace_field.is_focused(window) {
            match key {
                "enter" if in_find => self.find_step(shift),
                "enter" => self.replace_one(cx),
                "escape" => self.close_find(window, cx),
                "tab" if self.find.replace => {
                    let to = if in_find { replace_field } else { find_field };
                    window.focus(&to, cx);
                }
                _ => {
                    // The field takes the key; the query follows what it now holds.
                    cx.defer_in(window, |this, _, cx| {
                        this.sync_find(cx);
                        cx.notify();
                    });
                    return;
                }
            }
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if !self.focus.is_focused(window) || self.doc().loading {
            return;
        }
        if self.edit_key(key, ctrl, shift, alt, window, cx) {
            cx.stop_propagation();
            cx.notify();
        }
    }

    /// Keys while a dialog is open: Enter takes its first choice, Escape cancels.
    fn dialog_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let escape = key == "escape";
        let enter = key == "enter";
        if !escape && !enter {
            return false;
        }
        match &self.dialog {
            Some(Dialog::Unsaved { .. }) => self.answer_unsaved(enter.then_some(true), cx),
            Some(Dialog::Lossy { .. }) => self.answer_lossy(enter.then_some(true), cx),
            Some(Dialog::Error { .. }) => self.dialog = None,
            Some(Dialog::GoTo) if enter => self.go_to_line(window, cx),
            Some(Dialog::GoTo) => self.dialog = None,
            None => {}
        }
        if self.dialog.is_none() {
            window.focus(&self.focus, cx);
        }
        cx.notify();
        true
    }

    /// Moving and editing in the text. True when the key was used.
    fn edit_key(&mut self, key: &str, ctrl: bool, shift: bool, alt: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if alt {
            return false;
        }
        if let Some(cmd) = Self::text_shortcut(key, ctrl, shift) {
            self.run(cmd, window, cx);
            return true;
        }
        let d = self.doc();
        let head = d.sel.head;
        let sel = d.sel.range();
        let collapsed = d.sel.is_empty();
        let buf = &d.buf;
        let to = match key {
            "left" if !shift && !collapsed && !ctrl => Some(sel.start),
            "right" if !shift && !collapsed && !ctrl => Some(sel.end),
            "left" => Some(if ctrl { buf.word_left(head) } else { buf.prev(head) }),
            "right" => Some(if ctrl { buf.word_right(head) } else { buf.next(head) }),
            "home" if ctrl => Some(Pos::default()),
            "end" if ctrl => Some(buf.end()),
            "home" => {
                // To the text after the indent, then to the start of the line.
                let indent = buf.indent_end(head.line);
                Some(Pos::new(head.line, if head.col == indent { 0 } else { indent }))
            }
            "end" => Some(Pos::new(head.line, buf.line(head.line).len())),
            _ => None,
        };
        if let Some(to) = to {
            self.doc_mut().move_to(to, shift);
            self.doc_mut().goal = None;
            self.reveal = true;
            self.wake_caret();
            return true;
        }
        let page = self.layout.as_ref().map_or(20, |l| l.page.saturating_sub(1).max(1)) as isize;
        match key {
            "up" | "down" if ctrl => self.scroll_rows(if key == "up" { -1 } else { 1 }),
            "up" => self.move_rows(-1, shift),
            "down" => self.move_rows(1, shift),
            "pageup" if ctrl => self.run(Cmd::PrevTab, window, cx),
            "pagedown" if ctrl => self.run(Cmd::NextTab, window, cx),
            "pageup" => {
                self.scroll_rows(-page);
                self.move_rows(-page, shift);
            }
            "pagedown" => {
                self.scroll_rows(page);
                self.move_rows(page, shift);
            }
            "backspace" => {
                self.doc_mut().delete_back(ctrl);
                self.edited();
            }
            "delete" if shift && !ctrl => self.run(Cmd::Cut, window, cx),
            "delete" => {
                self.doc_mut().delete_forward(ctrl);
                self.edited();
            }
            "insert" if ctrl => self.run(Cmd::Copy, window, cx),
            "insert" if shift => self.run(Cmd::Paste, window, cx),
            "enter" if !ctrl => {
                self.doc_mut().type_text("\n");
                self.edited();
            }
            "tab" if !ctrl => {
                let r = self.doc().sel.range();
                self.doc_mut().edit(r, "\t", if collapsed { Kind::Typing } else { Kind::Other });
                self.edited();
            }
            "escape" => {
                if self.find.open {
                    self.close_find(window, cx);
                } else if !collapsed {
                    self.doc_mut().move_to(head, false);
                } else {
                    return false;
                }
            }
            "menu" | "apps" | "contextmenu" => self.open_context_menu_at_caret(window, cx),
            "f10" if shift => self.open_context_menu_at_caret(window, cx),
            _ => return false,
        }
        true
    }

    fn open_context_menu_at_caret(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let entries = super::chrome::edit_entries(self, cx, true);
        let at = self
            .layout
            .as_ref()
            .and_then(|l| l.rows.iter().find(|r| r.line == self.doc().sel.head.line).map(|r| (l.text_left, r.y + l.line_h)))
            .or_else(|| self.layout.as_ref().map(|l| (l.text_left, l.bounds.top())));
        if let Some((x, y)) = at {
            let anchor = shellman_gpui::menu::Anchor::in_window(window, f32::from(x), f32::from(y));
            self.open_menu(entries, anchor, true, cx);
        }
    }
}

/// The shortcuts that work wherever the focus is (except the clipboard's, which a field keeps).
fn shortcut(key: &str, ctrl: bool, shift: bool, alt: bool) -> Option<Cmd> {
    Some(match (key, ctrl, shift, alt) {
        ("n", true, false, false) => Cmd::New,
        ("t", true, false, false) => Cmd::New,
        ("o", true, false, false) => Cmd::Open,
        ("s", true, false, false) => Cmd::Save,
        ("s", true, true, false) => Cmd::SaveAs,
        ("s", true, false, true) => Cmd::SaveAll,
        ("p", true, false, false) => Cmd::Print,
        ("w", true, false, false) | ("f4", true, false, false) => Cmd::CloseTab,
        ("f", true, false, false) => Cmd::Find,
        ("h", true, false, false) => Cmd::Replace,
        ("g", true, false, false) => Cmd::GoTo,
        ("f3", false, false, false) => Cmd::FindNext,
        ("f3", false, true, false) => Cmd::FindPrev,
        ("f5", false, false, false) => Cmd::TimeDate,
        ("z", false, false, true) => Cmd::WordWrap,
        ("tab", true, false, false) => Cmd::NextTab,
        ("tab", true, true, false) => Cmd::PrevTab,
        ("=" | "+" | "plus" | "add", true, _, false) => Cmd::ZoomIn,
        ("-" | "minus" | "subtract", true, _, false) => Cmd::ZoomOut,
        ("0", true, false, false) => Cmd::ZoomReset,
        _ => return None,
    })
}

impl NotepadView {
    /// The text's own Ctrl shortcuts, run only while the text has the focus.
    pub(crate) fn text_shortcut(key: &str, ctrl: bool, shift: bool) -> Option<Cmd> {
        if !ctrl {
            return None;
        }
        Some(match (key, shift) {
            ("z", false) => Cmd::Undo,
            ("y", false) | ("z", true) => Cmd::Redo,
            ("x", false) => Cmd::Cut,
            ("c", false) => Cmd::Copy,
            ("v", false) => Cmd::Paste,
            ("a", false) => Cmd::SelectAll,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_name_their_commands() {
        assert_eq!(shortcut("s", true, true, false), Some(Cmd::SaveAs));
        assert_eq!(shortcut("f3", false, true, false), Some(Cmd::FindPrev));
        assert_eq!(shortcut("=", true, false, false), Some(Cmd::ZoomIn));
        assert_eq!(shortcut("c", true, false, false), None, "a field keeps its own Ctrl+C");
        assert_eq!(NotepadView::text_shortcut("z", true, true), Some(Cmd::Redo));
        assert_eq!(NotepadView::text_shortcut("v", false, false), None);
    }
}
