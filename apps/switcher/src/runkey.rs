//! Win+R opens the launcher's run mode (shellman's Run box) instead of nothing.
//!
//! With shellman as the shell, Windows' own Win+R opens nothing: the Run box belongs to
//! Explorer. The switcher's hook (`keys`) asks here on each key: R pressed while a Win key is held
//! (and no Ctrl, Alt or Shift) is swallowed, its release too, and the launcher is told through its
//! named event for run mode (`shellman_core::summon::launcher_run`). Windows saw Win go down; so
//! that its release is not taken for a lone tap, one press of the unused mask key goes in place of
//! the R. Only while shellman is the shell; next to Explorer, Win+R stays Windows'.

use std::sync::atomic::{AtomicBool, Ordering};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_R};

/// What to do with a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    /// Swallow it and open the run mode.
    Open,
    /// Swallow it (a repeat, or the release of an R that opened it).
    Swallow,
}

/// The whole rule, kept pure. `held`: an R press was taken and its release has not come yet.
pub fn decide(vk: VIRTUAL_KEY, down: bool, mods: crate::taskkey::Mods, held: bool) -> Verdict {
    if vk != VK_R {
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

/// Called by the hook for every key (R is the only one looked at). True: swallow it.
pub fn on_key(vk: VIRTUAL_KEY, down: bool, mods: impl FnOnce() -> crate::taskkey::Mods) -> bool {
    if vk != VK_R {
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
                shellman_core::summon::launcher_run();
            });
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskkey::Mods;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_E, VK_R};

    const WIN: Mods = Mods { ctrl: false, shift: false, alt: false, win: true };

    #[test]
    fn win_r_opens_and_its_release_is_kept_too() {
        assert_eq!(decide(VK_R, true, WIN, false), Verdict::Open);
        assert_eq!(decide(VK_R, true, WIN, true), Verdict::Swallow, "auto-repeat");
        assert_eq!(decide(VK_R, false, Mods::default(), true), Verdict::Swallow);
    }

    #[test]
    fn everything_else_passes() {
        assert_eq!(decide(VK_R, true, Mods::default(), false), Verdict::Pass, "plain R");
        assert_eq!(decide(VK_R, true, Mods { shift: true, ..WIN }, false), Verdict::Pass, "Win+Shift+R");
        assert_eq!(decide(VK_R, true, Mods { ctrl: true, ..WIN }, false), Verdict::Pass);
        assert_eq!(decide(VK_R, true, Mods { alt: true, ..WIN }, false), Verdict::Pass, "Win+Alt+R records the screen");
        assert_eq!(decide(VK_R, false, WIN, false), Verdict::Pass, "a release nobody took");
        assert_eq!(decide(VK_E, true, WIN, false), Verdict::Pass, "Win+E stays Windows'");
    }
}
