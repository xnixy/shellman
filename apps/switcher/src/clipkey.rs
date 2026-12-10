//! Win+V opens shellman's clipboard history instead of nothing.
//!
//! Windows' own history (Win+V) is drawn by Explorer's shell; with shellman as the shell, the key
//! does nothing. The switcher's hook (`keys`) asks here on each key: V pressed while a Win key is
//! held (and no Ctrl, Alt or Shift) is swallowed, its repeats and release too, and the resident
//! history (`shellman-clipboard`) is told through its named event
//! (`Local\shellman-clipboard-summon<instance>`), or started when it is not running. So that Win's
//! release is not taken for a lone tap (which would open the launcher or Start), one press of the
//! unused mask key goes in place of the V. Only while shellman is the shell and
//! `shellman-clipboard.exe` is beside the switcher; next to Explorer, Win+V stays Windows'.

use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::HSTRING;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_V};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

/// What to do with a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    /// Swallow it and open the history.
    Open,
    /// Swallow it (a repeat, or the release of a V that opened the history).
    Swallow,
}

/// The whole rule, kept pure. `held`: a V press was taken and its release has not come yet.
pub fn decide(vk: VIRTUAL_KEY, down: bool, mods: crate::taskkey::Mods, held: bool) -> Verdict {
    if vk != VK_V {
        return Verdict::Pass;
    }
    if !down {
        return if held { Verdict::Swallow } else { Verdict::Pass };
    }
    if held {
        // Its auto-repeat, whatever the modifiers do meanwhile.
        return Verdict::Swallow;
    }
    if mods.win && !mods.ctrl && !mods.alt && !mods.shift {
        Verdict::Open
    } else {
        Verdict::Pass
    }
}

static HELD: AtomicBool = AtomicBool::new(false);

/// Called by the hook for every key (V is the only one looked at). True: swallow it.
pub fn on_key(vk: VIRTUAL_KEY, down: bool, mods: impl FnOnce() -> crate::taskkey::Mods) -> bool {
    if vk != VK_V {
        return false;
    }
    let held = HELD.load(Ordering::Acquire);
    let mods = if down && !held { mods() } else { crate::taskkey::Mods::default() };
    match decide(vk, down, mods, held) {
        Verdict::Pass => false,
        Verdict::Swallow => {
            if !down {
                HELD.store(false, Ordering::Release);
            }
            true
        }
        Verdict::Open => {
            if !crate::winkey::shellman_is_shell() || !installed() {
                return false;
            }
            HELD.store(true, Ordering::Release);
            // Windows must see a key while Win is down, or Win's release opens Start.
            crate::keys::send_mask();
            std::thread::spawn(summon);
            true
        }
    }
}

/// Whether `shellman-clipboard.exe` is beside this program.
fn installed() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("shellman-clipboard.exe").exists()))
        .unwrap_or(false)
}

/// Signal the resident history, or start it (a start without `--background` shows the panel).
fn summon() {
    // The history takes the foreground for its panel; this process just got the key.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let instance = std::env::var("SHELLMAN_INSTANCE").unwrap_or_default();
    let name = HSTRING::from(format!("Local\\shellman-clipboard-summon{instance}"));
    match unsafe { OpenEventW(EVENT_MODIFY_STATE, false, &name) } {
        Ok(event) => unsafe {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
        },
        Err(_) => {
            shellman_core::sibling::start("clipboard");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskkey::Mods;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_C, VK_V};

    const WIN: Mods = Mods { ctrl: false, shift: false, alt: false, win: true };

    #[test]
    fn win_v_opens_and_its_repeats_and_release_are_kept_too() {
        assert_eq!(decide(VK_V, true, WIN, false), Verdict::Open);
        assert_eq!(decide(VK_V, true, Mods::default(), true), Verdict::Swallow, "auto-repeat, Win let go first");
        assert_eq!(decide(VK_V, false, Mods::default(), true), Verdict::Swallow);
    }

    #[test]
    fn everything_else_passes() {
        assert_eq!(decide(VK_V, true, Mods::default(), false), Verdict::Pass, "plain V");
        assert_eq!(decide(VK_V, true, Mods { ctrl: true, ..Mods::default() }, false), Verdict::Pass, "Ctrl+V pastes");
        assert_eq!(decide(VK_V, true, Mods { shift: true, ..WIN }, false), Verdict::Pass, "Win+Shift+V");
        assert_eq!(decide(VK_V, true, Mods { alt: true, ..WIN }, false), Verdict::Pass, "Win+Alt+V");
        assert_eq!(decide(VK_V, false, WIN, false), Verdict::Pass, "a release nobody took");
        assert_eq!(decide(VK_C, true, WIN, false), Verdict::Pass);
    }
}
