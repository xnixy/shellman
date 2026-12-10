//! The context menu a right-click opens over the grid (Shift and a right-click, while a program
//! tracks the mouse): shellman's glass popup menu (`shellman_gpui::menu`), with the clipboard,
//! find, splitting and tabs.

use super::input::Shortcut;
use super::TerminalView;
use crate::geom::Pos2;
use crate::select;
use gpui::{Context, Window};
use shellman_gpui::menu::{self, Anchor, Entry};
use shellman_ui::theme::glyph;

/// What a row of the menu does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Copy,
    Paste,
    SelectAll,
    Find,
    SplitAcross,
    SplitDown,
    NewTab,
    Close,
}

/// The menu's rows: Copy only with a selection, Paste only with text to paste.
pub fn entries(can_copy: bool, can_paste: bool, several_panes: bool) -> Vec<Entry<Act>> {
    vec![
        Entry::item(Act::Copy, "&Copy").icon(glyph::COPY).hint("Ctrl+C").enabled(can_copy),
        Entry::item(Act::Paste, "&Paste").icon(glyph::PASTE).hint("Ctrl+V").enabled(can_paste),
        Entry::item(Act::SelectAll, "Select &all"),
        Entry::separator(),
        Entry::item(Act::Find, "&Find…").icon(glyph::SEARCH).hint("Ctrl+Shift+F"),
        Entry::separator(),
        Entry::item(Act::SplitAcross, "Split &right").hint("Alt+Shift+="),
        Entry::item(Act::SplitDown, "Split &down").hint("Alt+Shift+-"),
        Entry::item(Act::NewTab, "&New tab").icon(glyph::ADD).hint("Ctrl+Shift+T"),
        Entry::item(Act::Close, if several_panes { "C&lose pane" } else { "C&lose tab" })
            .icon(glyph::CLOSE)
            .hint("Ctrl+Shift+W"),
    ]
}

impl TerminalView {
    /// Opens the menu at `at` (logical points of the window).
    pub(super) fn open_context_menu(&mut self, at: Pos2, window: &mut Window, cx: &mut Context<Self>) {
        let can_copy = self.app.selected_text().is_some();
        let can_paste = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .or_else(crate::clip::text)
            .is_some_and(|t| !t.is_empty());
        let several = self.app.tabs.current().panes.len() > 1;
        let view = cx.entity().downgrade();
        let anchor = Anchor::in_window(window, at.x, at.y);
        menu::open(cx, anchor, entries(can_copy, can_paste, several), move |act, cx| {
            let _ = view.update(cx, |this, cx| {
                this.app.context_act(act, cx);
                cx.notify();
            });
        });
    }
}

impl super::TerminalApp {
    /// Does what the menu's row `act` says, to the focused pane.
    pub(super) fn context_act(&mut self, act: Act, cx: &mut Context<TerminalView>) {
        match act {
            Act::Copy => self.copy(true, cx),
            Act::Paste => self.paste(cx),
            Act::SelectAll => self.tabs.current().pane().session.with_term_mut(select::all),
            Act::Find => self.run(Shortcut::Find),
            Act::SplitAcross => self.run(Shortcut::SplitAcross),
            Act::SplitDown => self.run(Shortcut::SplitDown),
            Act::NewTab => self.run(Shortcut::NewTab),
            Act::Close => self.run(Shortcut::CloseTab),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enabled(entries: &[Entry<Act>], act: Act) -> bool {
        entries.iter().any(|e| matches!(e, Entry::Item(i) if i.id == act && i.enabled))
    }

    #[test]
    fn copy_and_paste_are_offered_only_when_they_can_do_something() {
        let none = entries(false, false, false);
        assert!(!enabled(&none, Act::Copy));
        assert!(!enabled(&none, Act::Paste));
        assert!(enabled(&none, Act::SelectAll));
        let both = entries(true, true, false);
        assert!(enabled(&both, Act::Copy));
        assert!(enabled(&both, Act::Paste));
    }

    #[test]
    fn close_names_the_pane_when_there_are_several() {
        let label = |several| {
            entries(false, false, several).into_iter().find_map(|e| match e {
                Entry::Item(i) if i.id == Act::Close => Some(i.label),
                _ => None,
            })
        };
        assert_eq!(label(false).as_deref(), Some("C&lose tab"));
        assert_eq!(label(true).as_deref(), Some("C&lose pane"));
    }
}
