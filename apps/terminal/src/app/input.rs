//! The keyboard: the terminal's own shortcuts (tabs, copy and paste, zoom), then keys, typed text
//! and pastes to the shown tab's shell.

use crate::keys::{self, Key, Local, Mods};
use crate::select;
use crate::splits::{Axis, Dir};
use alacritty_terminal::term::TermMode;
use gpui::{ClipboardItem, Context, KeyDownEvent};

/// Terminal key abstraction decoupled from the windowing backend so shortcuts, win32-input-mode
/// filtering (`keeps`), and unit tests stay framework-agnostic.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KeyCode {
    A, B, C, D, E, F, G, H, I, J, K, L, M, N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9,
    Tab,
    Enter,
    Backspace,
    Escape,
    Space,
    Equals,
    Plus,
    Minus,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Insert,
    Delete,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    Exclamation,
    Char(char),
}

impl KeyCode {
    fn as_char(self) -> Option<char> {
        Some(match self {
            Self::A => 'A', Self::B => 'B', Self::C => 'C', Self::D => 'D', Self::E => 'E',
            Self::F => 'F', Self::G => 'G', Self::H => 'H', Self::I => 'I', Self::J => 'J',
            Self::K => 'K', Self::L => 'L', Self::M => 'M', Self::N => 'N', Self::O => 'O',
            Self::P => 'P', Self::Q => 'Q', Self::R => 'R', Self::S => 'S', Self::T => 'T',
            Self::U => 'U', Self::V => 'V', Self::W => 'W', Self::X => 'X', Self::Y => 'Y',
            Self::Z => 'Z',
            Self::Num0 => '0', Self::Num1 => '1', Self::Num2 => '2', Self::Num3 => '3', Self::Num4 => '4',
            Self::Num5 => '5', Self::Num6 => '6', Self::Num7 => '7', Self::Num8 => '8', Self::Num9 => '9',
            Self::Equals => '=',
            Self::Plus => '+',
            Self::Minus => '-',
            Self::Exclamation => '!',
            Self::Char(c) => c,
            _ => return None,
        })
    }
}

/// A shortcut the terminal keeps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shortcut {
    NewTab,
    /// Ctrl+Shift+1..9: a new tab of the n-th profile (from 0).
    NewTabOf(usize),
    /// Ctrl+Shift+W: close the focused pane (the tab, when it is its only one).
    CloseTab,
    NextTab,
    PrevTab,
    /// Ctrl+Alt+1..9.
    TabNumber(usize),
    ZoomIn,
    ZoomOut,
    ZoomReset,
    /// Ctrl+Shift+F: find in the scrollback.
    Find,
    /// Alt+Shift+plus: split the focused pane, the new one to the right.
    SplitAcross,
    /// Alt+Shift+minus: split it, the new one below.
    SplitDown,
    /// Alt+Shift+D: split it whichever way suits its shape.
    SplitAuto,
    /// Alt+arrow: focus the pane that way (only with more than one pane).
    FocusPane(Dir),
    /// Alt+Shift+arrow: move the divider beside the focused pane (only with more than one).
    ResizePane(Dir),
    /// Ctrl+F6: focus between the terminal pane and chrome/tabs.
    FocusChrome,
}

impl Shortcut {
    /// Whether it means anything only in a tab of several panes: in a tab of one, the key is
    /// the program's (Alt+arrows are word moves in some shells).
    pub fn needs_panes(self) -> bool {
        matches!(self, Shortcut::FocusPane(_) | Shortcut::ResizePane(_))
    }
}

/// Maps a GPUI key name (from `Keystroke::key`) to [`KeyCode`].
pub fn gpui_key(key: &str) -> Option<KeyCode> {
    use KeyCode as K;
    Some(match key {
        "a" | "A" => K::A, "b" | "B" => K::B, "c" | "C" => K::C, "d" | "D" => K::D,
        "e" | "E" => K::E, "f" | "F" => K::F, "g" | "G" => K::G, "h" | "H" => K::H,
        "i" | "I" => K::I, "j" | "J" => K::J, "k" | "K" => K::K, "l" | "L" => K::L,
        "m" | "M" => K::M, "n" | "N" => K::N, "o" | "O" => K::O, "p" | "P" => K::P,
        "q" | "Q" => K::Q, "r" | "R" => K::R, "s" | "S" => K::S, "t" | "T" => K::T,
        "u" | "U" => K::U, "v" | "V" => K::V, "w" | "W" => K::W, "x" | "X" => K::X,
        "y" | "Y" => K::Y, "z" | "Z" => K::Z,
        "0" => K::Num0, "1" => K::Num1, "2" => K::Num2, "3" => K::Num3, "4" => K::Num4,
        "5" => K::Num5, "6" => K::Num6, "7" => K::Num7, "8" => K::Num8, "9" => K::Num9,
        "tab" => K::Tab,
        "enter" => K::Enter,
        "backspace" => K::Backspace,
        "escape" => K::Escape,
        "space" | " " => K::Space,
        "=" | "equals" => K::Equals,
        "+" | "plus" => K::Plus,
        "-" | "_" | "minus" => K::Minus,
        "!" => K::Exclamation,
        "left" => K::Left,
        "right" => K::Right,
        "up" => K::Up,
        "down" => K::Down,
        "home" => K::Home,
        "end" => K::End,
        "pageup" => K::PageUp,
        "pagedown" => K::PageDown,
        "insert" => K::Insert,
        "delete" => K::Delete,
        "f1" => K::F1, "f2" => K::F2, "f3" => K::F3, "f4" => K::F4,
        "f5" => K::F5, "f6" => K::F6, "f7" => K::F7, "f8" => K::F8,
        "f9" => K::F9, "f10" => K::F10, "f11" => K::F11, "f12" => K::F12,
        other => {
            let mut ch = other.chars();
            match (ch.next(), ch.next()) {
                (Some(c), None) => K::Char(c),
                _ => return None,
            }
        }
    })
}

/// Maps US shifted digit row glyphs back to their physical digit key when GPUI sends punctuation.
fn physical_digit(key: &str) -> Option<KeyCode> {
    use KeyCode as K;
    Some(match key {
        "1" | "!" => K::Num1,
        "2" | "@" => K::Num2,
        "3" | "#" => K::Num3,
        "4" | "$" => K::Num4,
        "5" | "%" => K::Num5,
        "6" | "^" => K::Num6,
        "7" | "&" => K::Num7,
        "8" | "*" => K::Num8,
        "9" | "(" => K::Num9,
        _ => return None,
    })
}

/// The shortcut for a key, if it is one. `physical` is the key's place on the keyboard, for the
/// digit row (Shift turns it into punctuation on most layouts).
pub fn shortcut(key: KeyCode, physical: Option<KeyCode>, m: Mods) -> Option<Shortcut> {
    use KeyCode as K;
    let digit = |k: Option<K>| -> Option<usize> {
        Some(match k? {
            K::Num1 => 1,
            K::Num2 => 2,
            K::Num3 => 3,
            K::Num4 => 4,
            K::Num5 => 5,
            K::Num6 => 6,
            K::Num7 => 7,
            K::Num8 => 8,
            K::Num9 => 9,
            _ => return None,
        })
    };
    let ctrl_shift = m.ctrl && m.shift && !m.alt;
    let ctrl_only = m.ctrl && !m.shift && !m.alt;
    let alt_shift = m.alt && m.shift && !m.ctrl;
    let alt_only = m.alt && !m.shift && !m.ctrl;
    let arrow = match key {
        K::Left => Some(Dir::Left),
        K::Right => Some(Dir::Right),
        K::Up => Some(Dir::Up),
        K::Down => Some(Dir::Down),
        _ => None,
    };
    if let Some(d) = arrow {
        return if alt_only {
            Some(Shortcut::FocusPane(d))
        } else if alt_shift {
            Some(Shortcut::ResizePane(d))
        } else {
            None
        };
    }
    Some(match key {
        K::Equals | K::Plus if alt_shift => Shortcut::SplitAcross,
        K::Minus if alt_shift => Shortcut::SplitDown,
        K::D if alt_shift => Shortcut::SplitAuto,
        K::F6 if ctrl_only => Shortcut::FocusChrome,
        K::T if ctrl_shift => Shortcut::NewTab,
        K::W if ctrl_shift => Shortcut::CloseTab,
        K::F if ctrl_shift => Shortcut::Find,
        K::Tab if m.ctrl && !m.alt => {
            if m.shift {
                Shortcut::PrevTab
            } else {
                Shortcut::NextTab
            }
        }
        K::Equals | K::Plus if m.ctrl && !m.alt => Shortcut::ZoomIn,
        K::Minus if ctrl_only => Shortcut::ZoomOut,
        K::Num0 if ctrl_only => Shortcut::ZoomReset,
        _ => {
            let n = digit(physical.or(Some(key)))?;
            if m.ctrl && m.alt && !m.shift {
                Shortcut::TabNumber(n)
            } else if ctrl_shift {
                Shortcut::NewTabOf(n - 1)
            } else {
                return None;
            }
        }
    })
}

/// Key code for a Win32 virtual-key code, for the keys the terminal's shortcuts use.
fn vk_key(vk: u16) -> Option<KeyCode> {
    use KeyCode as K;
    const LETTERS: [K; 26] = [
        K::A, K::B, K::C, K::D, K::E, K::F, K::G, K::H, K::I, K::J, K::K, K::L, K::M, K::N, K::O,
        K::P, K::Q, K::R, K::S, K::T, K::U, K::V, K::W, K::X, K::Y, K::Z,
    ];
    const DIGITS: [K; 10] = [
        K::Num0, K::Num1, K::Num2, K::Num3, K::Num4, K::Num5, K::Num6, K::Num7, K::Num8, K::Num9,
    ];
    Some(match vk {
        0x41..=0x5A => LETTERS[(vk - 0x41) as usize],
        0x30..=0x39 => DIGITS[(vk - 0x30) as usize],
        0x60..=0x69 => DIGITS[(vk - 0x60) as usize],
        0x09 => K::Tab,
        0xBB => K::Equals,
        0x6B => K::Plus,
        0xBD | 0x6D => K::Minus,
        0x25 => K::Left,
        0x26 => K::Up,
        0x27 => K::Right,
        0x28 => K::Down,
        0x75 => K::F6,
        _ => return None,
    })
}

/// Whether the terminal keeps a key while the console takes whole key events (win32-input-mode):
/// its shortcuts, paste, copying its own selection (Ctrl+C, Ctrl+Insert, Enter, Escape only while
/// there is one), paging through the history, and Alt+F4 / Alt+Space for the window. Everything
/// else goes to the console. `vk` is the virtual-key code; `panes`: the shown tab has more than
/// one pane (the keys between panes are the terminal's only then).
pub fn keeps(vk: u16, m: Mods, selection: bool, panes: bool) -> bool {
    const ENTER: u16 = 0x0D;
    const ESCAPE: u16 = 0x1B;
    const SPACE: u16 = 0x20;
    const PAGE_UP: u16 = 0x21;
    const PAGE_DOWN: u16 = 0x22;
    const INSERT: u16 = 0x2D;
    const F4: u16 = 0x73;
    let only = |shift: bool, ctrl: bool, alt: bool| m == Mods { shift, ctrl, alt };
    if let Some(k) = vk_key(vk) {
        if let Some(s) = shortcut(k, Some(k), m) {
            if panes || !s.needs_panes() {
                return true;
            }
        }
    }
    match vk {
        // Paste.
        0x56 if only(false, true, false) || only(true, true, false) => true,
        INSERT if only(true, false, false) => true,
        // Copy: Ctrl+Shift+C always; Ctrl+C and Ctrl+Insert when there is a selection.
        0x43 if only(true, true, false) => true,
        0x43 | INSERT if only(false, true, false) => selection,
        ENTER | ESCAPE if only(false, false, false) => selection,
        PAGE_UP | PAGE_DOWN if only(true, false, false) => true,
        F4 | SPACE if only(false, false, true) => true,
        _ => false,
    }
}

/// The open tab whose id is `id`: where input typed into it goes. None once it closed (input
/// for it is dropped, never sent to whichever tab is shown now).
#[cfg(test)]
pub fn typing_tab<T>(tabs: &crate::tabs::Tabs<T>, id: u64, id_of: impl Fn(&T) -> u64) -> Option<&T> {
    tabs.iter().find(|t| id_of(t) == id)
}

impl super::TerminalApp {
    /// Drains keys already encoded by the Win32 subclass hook (`win32_input`) into the focused
    /// pane. Returns `true` if any bytes were sent.
    pub(super) fn drain_win32_keys(&mut self) -> bool {
        let Some(gate) = &self.win32_keys else {
            return false;
        };
        let bytes = gate.take();
        if bytes.is_empty() {
            return false;
        }
        let target = self.tabs.current().pane().id;
        let mut out = bytes;
        let mut typed = true;
        self.flush(&mut out, &mut typed, target);
        true
    }

    /// Handles a GPUI key-down event. Returns `true` when the event was consumed by the terminal
    /// (and propagation should stop).
    pub(super) fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        find_focused: bool,
        cx: &mut Context<super::TerminalView>,
    ) -> bool {
        let ks = &event.keystroke;
        let mods = Mods {
            shift: ks.modifiers.shift,
            ctrl: ks.modifiers.control,
            alt: ks.modifiers.alt,
        };
        let key_opt = gpui_key(&ks.key);

        if self.strip.menu_open {
            if key_opt == Some(KeyCode::Escape) {
                self.strip.close_menu();
                return true;
            }
            return false;
        }

        let panes = self.tabs.current().panes.len() > 1;
        let matched_shortcut = key_opt.and_then(|k| {
            let phys = physical_digit(&ks.key);
            shortcut(k, phys, mods).filter(|s| panes || !s.needs_panes())
        });

        if find_focused {
            if let Some(s) = matched_shortcut {
                self.run(s);
                return true;
            }
            if key_opt == Some(KeyCode::Escape) {
                self.find.close();
                self.tabs.current().pane().session.mark_dirty();
                return true;
            }
            if key_opt == Some(KeyCode::Enter) {
                let up = !mods.shift;
                let pane = self.tabs.current().pane();
                let (id, seq) = (pane.id, pane.session.output_seq());
                let find = &mut self.find;
                pane.session.with_term_quiet(|t| {
                    find.step(t, id, seq, false);
                    find.go(t, up);
                });
                return true;
            }
            return false;
        }

        let target = self.tabs.current().pane().id;
        if let Some(s) = matched_shortcut {
            self.run(s);
            return true;
        }

        let Some(tab) = super::typing_pane(&self.tabs, target) else {
            return false;
        };
        let session = &tab.session;
        let mode = session.mode();
        let app_cursor = mode.contains(TermMode::APP_CURSOR);
        let whole_keys = self.win32_keys.as_ref().is_some_and(|g| g.active());
        let has_selection = session.with_term(select::has);

        // Clipboard Copy: Ctrl+Shift+C always copies selection; Ctrl+C / Ctrl+Insert copies if selected.
        let is_copy_chord = matches!(
            (key_opt, mods.ctrl, mods.shift, mods.alt),
            (Some(KeyCode::C), true, true, false)
                | (Some(KeyCode::C), true, false, false)
                | (Some(KeyCode::Insert), true, false, false)
        );
        if is_copy_chord {
            if has_selection {
                if let Some(text) = session.with_term(select::text).filter(|t| !t.is_empty()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
                if !mods.shift {
                    session.with_term_mut(|t| t.selection = None);
                }
                return true;
            } else if mods.ctrl && !mods.shift && !mods.alt && key_opt == Some(KeyCode::C) && !whole_keys {
                let mut out = vec![0x03];
                let mut typed = true;
                self.flush(&mut out, &mut typed, target);
                return true;
            } else if mods.shift {
                return true;
            }
        }

        // Clipboard Paste: Ctrl+V, Ctrl+Shift+V, Shift+Insert
        let is_paste_chord = matches!(
            (key_opt, mods.ctrl, mods.shift, mods.alt),
            (Some(KeyCode::V), true, false, false)
                | (Some(KeyCode::V), true, true, false)
                | (Some(KeyCode::Insert), false, true, false)
        );
        if is_paste_chord {
            self.paste(cx);
            return true;
        }

        // Enter copies a selection, Escape drops it.
        if has_selection
            && mods == Mods::NONE
            && matches!(key_opt, Some(KeyCode::Enter | KeyCode::Escape))
        {
            if key_opt == Some(KeyCode::Enter) {
                if let Some(text) = session.with_term(select::text).filter(|t| !t.is_empty()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                }
            }
            session.with_term_mut(|t| t.selection = None);
            return true;
        }

        // Cut / Shift+Delete
        if !whole_keys && key_opt == Some(KeyCode::X) && mods == (Mods { ctrl: true, shift: false, alt: false }) {
            let mut out = vec![0x18];
            let mut typed = true;
            self.flush(&mut out, &mut typed, target);
            return true;
        }
        if !whole_keys && key_opt == Some(KeyCode::Delete) && mods == (Mods { ctrl: false, shift: true, alt: false }) {
            let mut out = keys::key_bytes(Key::Delete, mods, app_cursor).unwrap_or_default();
            let mut typed = true;
            self.flush(&mut out, &mut typed, target);
            return true;
        }

        if whole_keys {
            if let Some(k) = key_opt.and_then(|kc| map_key(kc, mods)) {
                if let Some(Local::ScrollPage(dir)) = keys::local(k, mods) {
                    session.scroll(dir * (session.size().rows as i32 - 1).max(1));
                    return true;
                }
            }
            return false;
        }

        let mut out = Vec::new();
        let mut typed = false;

        if let Some(k) = key_opt.and_then(|kc| map_key(kc, mods)) {
            match keys::local(k, mods) {
                Some(Local::ScrollPage(dir)) => {
                    session.scroll(dir * (session.size().rows as i32 - 1).max(1));
                    return true;
                }
                None => {
                    if let Key::Char(c) = k {
                        if mods.alt && !mods.ctrl {
                            let s = ks
                                .key_char
                                .clone()
                                .unwrap_or_else(|| if mods.shift { c } else { c.to_ascii_lowercase() }.to_string());
                            out.extend(keys::text_bytes(&s, true));
                            typed = true;
                        } else if let Some(bytes) = keys::key_bytes(k, mods, app_cursor) {
                            out.extend(bytes);
                            typed = true;
                        }
                    } else if let Some(bytes) = keys::key_bytes(k, mods, app_cursor) {
                        out.extend(bytes);
                        typed = true;
                    }
                }
            }
        } else if !mods.ctrl {
            if let Some(text) = &ks.key_char {
                if !text.is_empty() {
                    out.extend(keys::text_bytes(text, mods.alt));
                    typed = true;
                }
            }
        }

        if typed {
            self.flush(&mut out, &mut typed, target);
            true
        } else {
            false
        }
    }

    /// Send what was typed to tab `target` (by id), if it is still open; typing drops a
    /// selection and shows the cursor.
    fn flush(&mut self, out: &mut Vec<u8>, typed: &mut bool, target: u64) {
        let bytes = std::mem::take(out);
        let was_typed = std::mem::take(typed);
        let Some(tab) = super::typing_pane(&self.tabs, target) else {
            return;
        };
        let s = &tab.session;
        if was_typed && s.with_term(|t| t.selection.is_some()) {
            s.with_term_mut(|t| t.selection = None);
        }
        s.write(bytes);
        if was_typed && target == self.tabs.current().pane().id {
            self.view.restart_blink();
        }
    }

    /// Paste the clipboard's text into the focused pane, as typed (bracketed when the program
    /// asked for that).
    pub(super) fn paste(&mut self, cx: &mut Context<super::TerminalView>) {
        let text = cx.read_from_clipboard().and_then(|item| item.text()).or_else(crate::clip::text);
        let Some(text) = text else { return };
        let pane = self.tabs.current().pane();
        let bracketed = pane.session.mode().contains(TermMode::BRACKETED_PASTE);
        let target = pane.id;
        let mut out = keys::paste_bytes(&text.replace("\r\n", "\n"), bracketed);
        let mut typed = true;
        self.flush(&mut out, &mut typed, target);
    }

    /// Copy the focused pane's selection to the clipboard. With `clear`, the selection goes.
    pub(super) fn copy(&mut self, clear: bool, cx: &mut Context<super::TerminalView>) {
        if let Some(text) = self.selected_text() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        if clear {
            self.tabs.current().pane().session.with_term_mut(|t| t.selection = None);
        }
    }

    /// Returns selected text from the active pane, if non-empty.
    pub(super) fn selected_text(&self) -> Option<String> {
        self.tabs
            .current()
            .pane()
            .session
            .with_term(select::text)
            .filter(|t| !t.is_empty())
    }

    pub(super) fn run(&mut self, s: Shortcut) {
        match s {
            Shortcut::NewTab => self.new_tab(None),
            Shortcut::NewTabOf(i) => {
                if i < self.profiles.len() {
                    self.new_tab(Some(i));
                }
            }
            Shortcut::CloseTab => self.close_pane(),
            Shortcut::NextTab | Shortcut::PrevTab => {
                let to = self.tabs.stepped(s == Shortcut::NextTab);
                self.select_tab(to);
            }
            Shortcut::TabNumber(n) => self.select_tab(self.tabs.numbered(n)),
            Shortcut::ZoomIn => self.zoom(Some(1.0)),
            Shortcut::ZoomOut => self.zoom(Some(-1.0)),
            Shortcut::ZoomReset => self.zoom(None),
            Shortcut::Find => self.find.show(),
            Shortcut::SplitAcross => self.split(Some(Axis::Across)),
            Shortcut::SplitDown => self.split(Some(Axis::Down)),
            Shortcut::SplitAuto => self.split(None),
            Shortcut::FocusPane(d) => self.focus_towards(d),
            Shortcut::ResizePane(d) => self.nudge_pane(d),
            Shortcut::FocusChrome => self.toggle_chrome_focus(),
        }
    }
}

/// KeyCode as the terminal's [`Key`]: keys with sequences of their own, and character keys
/// (which matter only with Ctrl or Alt; plain typing comes via `key_char`).
pub fn map_key(key: KeyCode, mods: Mods) -> Option<Key> {
    use KeyCode as E;
    Some(match key {
        E::Enter => Key::Enter,
        E::Backspace => Key::Backspace,
        E::Tab => Key::Tab,
        E::Escape => Key::Escape,
        // Plain Space types a space as text.
        E::Space if mods.ctrl => Key::Space,
        E::Up => Key::Up,
        E::Down => Key::Down,
        E::Left => Key::Left,
        E::Right => Key::Right,
        E::Home => Key::Home,
        E::End => Key::End,
        E::PageUp => Key::PageUp,
        E::PageDown => Key::PageDown,
        E::Insert => Key::Insert,
        E::Delete => Key::Delete,
        E::F1 => Key::F(1),
        E::F2 => Key::F(2),
        E::F3 => Key::F(3),
        E::F4 => Key::F(4),
        E::F5 => Key::F(5),
        E::F6 => Key::F(6),
        E::F7 => Key::F(7),
        E::F8 => Key::F(8),
        E::F9 => Key::F(9),
        E::F10 => Key::F(10),
        E::F11 => Key::F(11),
        E::F12 => Key::F(12),
        _ if mods.ctrl || mods.alt => Key::Char(key.as_char()?),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyCode as K;

    /// A frame's keys follow the tab they were typed into, not whichever tab is shown once
    /// closed tabs are reaped and handed-over tabs open (both happen before input is read).
    #[test]
    fn typed_keys_never_reach_another_tab() {
        use crate::tabs::Tabs;
        let id = |t: &u64| *t;
        let mut tabs = Tabs::new(1u64);
        tabs.open(2);
        tabs.select(0);
        let typed_into = *tabs.current();
        tabs.open(3);
        assert_eq!(*tabs.current(), 3);
        assert_eq!(typing_tab(&tabs, typed_into, id), Some(&1));
        tabs.select(0);
        assert!(tabs.retain(|&t| t != 1));
        assert_ne!(*tabs.current(), 1);
        assert_eq!(typing_tab(&tabs, typed_into, id), None);
    }

    const CTRL_SHIFT: Mods = Mods { shift: true, ctrl: true, alt: false };
    const CTRL_ALT: Mods = Mods { shift: false, ctrl: true, alt: true };
    const CTRL: Mods = Mods { shift: false, ctrl: true, alt: false };

    #[test]
    fn tab_shortcuts() {
        assert_eq!(shortcut(K::T, None, CTRL_SHIFT), Some(Shortcut::NewTab));
        assert_eq!(shortcut(K::W, None, CTRL_SHIFT), Some(Shortcut::CloseTab));
        assert_eq!(shortcut(K::Tab, None, CTRL), Some(Shortcut::NextTab));
        assert_eq!(shortcut(K::Tab, None, CTRL_SHIFT), Some(Shortcut::PrevTab));
        // Ctrl+T and Ctrl+W alone are the shell's (readline's transpose, delete word).
        assert_eq!(shortcut(K::T, None, CTRL), None);
        assert_eq!(shortcut(K::W, None, CTRL), None);
        assert_eq!(shortcut(K::F, None, CTRL_SHIFT), Some(Shortcut::Find));
        assert_eq!(shortcut(K::F, None, CTRL), None);
    }

    #[test]
    fn digits_by_their_place_whatever_shift_makes_of_them() {
        assert_eq!(shortcut(K::Num3, Some(K::Num3), CTRL_ALT), Some(Shortcut::TabNumber(3)));
        // Shift+1 is "!" on US, but its place is still 1.
        assert_eq!(shortcut(K::Exclamation, Some(K::Num1), CTRL_SHIFT), Some(Shortcut::NewTabOf(0)));
        assert_eq!(shortcut(K::Num1, Some(K::Num1), CTRL), None);
        assert_eq!(shortcut(K::Num1, Some(K::Num1), Mods::NONE), None);
    }

    #[test]
    fn zoom_keys() {
        assert_eq!(shortcut(K::Equals, None, CTRL), Some(Shortcut::ZoomIn));
        assert_eq!(shortcut(K::Plus, None, CTRL_SHIFT), Some(Shortcut::ZoomIn));
        assert_eq!(shortcut(K::Minus, None, CTRL), Some(Shortcut::ZoomOut));
        assert_eq!(shortcut(K::Num0, Some(K::Num0), CTRL), Some(Shortcut::ZoomReset));
    }

    #[test]
    fn altgr_characters_are_text_not_keys() {
        assert_eq!(map_key(K::Q, Mods::NONE), None);
        assert_eq!(shortcut(K::Q, Some(K::Q), Mods::NONE), None);
        assert_eq!(keys::key_bytes(Key::Char('q'), CTRL_ALT, false), None);
        assert_eq!(shortcut(K::Num7, Some(K::Num7), Mods::NONE), None);
    }

    #[test]
    fn with_whole_key_events_the_terminal_keeps_only_its_own_keys() {
        const SHIFT: Mods = Mods { shift: true, ctrl: false, alt: false };
        const ALT: Mods = Mods { shift: false, ctrl: false, alt: true };
        assert!(keeps(0x54, CTRL_SHIFT, false, false)); // Ctrl+Shift+T
        assert!(keeps(0x09, CTRL, false, false)); // Ctrl+Tab
        assert!(keeps(0x33, CTRL_ALT, false, false)); // Ctrl+Alt+3
        assert!(keeps(0xBB, CTRL, false, false)); // Ctrl+=
        assert!(keeps(0x21, SHIFT, false, false)); // Shift+PgUp
        assert!(keeps(0x56, CTRL, false, false) && keeps(0x2D, SHIFT, false, false)); // paste
        assert!(keeps(0x73, ALT, false, false)); // Alt+F4
        assert!(!keys_kept(0x43, CTRL));
        assert!(keeps(0x43, CTRL, true, false));
        assert!(keeps(0x43, CTRL_SHIFT, false, false));
        assert!(!keeps(0x0D, Mods::NONE, false, false) && keeps(0x0D, Mods::NONE, true, false));
        assert!(!keys_kept(0x25, SHIFT));
        assert!(!keys_kept(0x41, CTRL_ALT));
        assert!(!keys_kept(0x41, Mods::NONE));
        assert!(!keys_kept(0x54, CTRL));
    }

    fn keys_kept(vk: u16, m: Mods) -> bool {
        keeps(vk, m, false, false)
    }

    #[test]
    fn pane_keys() {
        const ALT: Mods = Mods { shift: false, ctrl: false, alt: true };
        const ALT_SHIFT: Mods = Mods { shift: true, ctrl: false, alt: true };
        assert_eq!(shortcut(K::Plus, None, ALT_SHIFT), Some(Shortcut::SplitAcross));
        assert_eq!(shortcut(K::Equals, None, ALT_SHIFT), Some(Shortcut::SplitAcross));
        assert_eq!(shortcut(K::Minus, None, ALT_SHIFT), Some(Shortcut::SplitDown));
        assert_eq!(shortcut(K::D, None, ALT_SHIFT), Some(Shortcut::SplitAuto));
        assert_eq!(shortcut(K::Left, None, ALT), Some(Shortcut::FocusPane(Dir::Left)));
        assert_eq!(shortcut(K::Down, None, ALT_SHIFT), Some(Shortcut::ResizePane(Dir::Down)));
        assert_eq!(shortcut(K::Left, None, Mods::NONE), None);
        assert_eq!(shortcut(K::Left, None, CTRL), None);
        assert!(keeps(0xBB, ALT_SHIFT, false, false));
        assert!(keeps(0x44, ALT_SHIFT, false, false));
        assert!(!keeps(0x25, ALT, false, false));
        assert!(keeps(0x25, ALT, false, true));
        assert!(keeps(0x28, ALT_SHIFT, false, true));
        assert!(!keeps(0x25, Mods::NONE, false, true));
        assert_eq!(shortcut(K::F6, None, CTRL), Some(Shortcut::FocusChrome));
        assert_eq!(shortcut(K::F6, None, Mods::NONE), None);
        assert!(keeps(0x75, CTRL, false, false));
        assert!(!keys_kept(0x75, Mods::NONE));
    }

    #[test]
    fn ctrl_letters_map_to_their_keys() {
        assert_eq!(map_key(K::C, CTRL), Some(Key::Char('C')));
        assert_eq!(map_key(K::Up, Mods::NONE), Some(Key::Up));
        assert_eq!(map_key(K::A, Mods::NONE), None);
    }
}
