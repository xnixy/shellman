//! Win+S opens the launcher's search instead of nothing.
//!
//! With shellman as the shell, Windows' own Win+S opens nothing: search belongs to Explorer's
//! Start. The switcher's hook (`keys`) asks here on each key: S pressed while a Win key is held
//! (and no Ctrl, Alt or Shift: Win+Shift+S is the snip, `snipkey`) is swallowed, its release too,
//! and the launcher is told through its named event for search
//! (`shellman_core::summon::launcher_search`). Windows saw Win go down; so that its release is
//! not taken for a lone tap, one press of the unused mask key goes in place of the S. Only while
//! shellman is the shell; next to Explorer, Win+S stays Windows'.

use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_S};

/// What to do with a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    /// Swallow it and open the search.
    Open,
    /// Swallow it (a repeat, or the release of an S that opened it).
    Swallow,
}

/// The whole rule, kept pure. `held`: an S press was taken and its release has not come yet.
pub fn decide(vk: VIRTUAL_KEY, down: bool, mods: crate::taskkey::Mods, held: bool) -> Verdict {
    if vk != VK_S {
        return Verdict::Pass;
    }
    if !down {
        return if held { Verdict::Swallow } else { Verdict::Pass };
    }
    if mods.win && !mods.ctrl && !mods.alt && !mods.shift {
        return if held { Verdict::Swallow } else { Verdict::Open };
    }
    Verdict::Pass
}

static HELD: AtomicBool = AtomicBool::new(false);

/// Called by the hook for every key (S is the only one looked at). True: swallow it.
pub fn on_key(vk: VIRTUAL_KEY, down: bool, mods: impl FnOnce() -> crate::taskkey::Mods) -> bool {
    if vk != VK_S {
        return false;
    }
    let held = HELD.load(Ordering::Acquire);
    let mods = if down { mods() } else { crate::taskkey::Mods::default() };
    match decide(vk, down, mods, held) {
        Verdict::Pass => false,
        Verdict::Swallow => {
            if !down {
                HELD.store(false, Ordering::Release);
            }
            true
        }
        Verdict::Open => {
            if !crate::winkey::shellman_is_shell() {
                return false;
            }
            HELD.store(true, Ordering::Release);
            // Windows must see a key while Win is down, or Win's release opens Start.
            crate::keys::send_mask();
            std::thread::spawn(|| {
                shellman_core::summon::launcher_search();
            });
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskkey::Mods;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_E, VK_S};

    const WIN: Mods = Mods { ctrl: false, shift: false, alt: false, win: true };

    #[test]
    fn win_s_opens_and_its_release_is_kept_too() {
        assert_eq!(decide(VK_S, true, WIN, false), Verdict::Open);
        assert_eq!(decide(VK_S, true, WIN, true), Verdict::Swallow, "auto-repeat");
        assert_eq!(decide(VK_S, false, Mods::default(), true), Verdict::Swallow);
    }

    #[test]
    fn win_shift_s_is_left_for_the_snip() {
        assert_eq!(decide(VK_S, true, Mods { shift: true, ..WIN }, false), Verdict::Pass);
    }

    #[test]
    fn everything_else_passes() {
        assert_eq!(decide(VK_S, true, Mods::default(), false), Verdict::Pass, "plain S");
        assert_eq!(decide(VK_S, true, Mods { ctrl: true, ..WIN }, false), Verdict::Pass);
        assert_eq!(decide(VK_S, false, WIN, false), Verdict::Pass, "a release nobody took");
        assert_eq!(decide(VK_E, true, WIN, false), Verdict::Pass, "Win+E stays Windows'");
    }
}
