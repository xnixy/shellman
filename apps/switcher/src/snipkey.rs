//! Win+Shift+S and Print Screen open a snip: shellman's own snipping tool, or Windows' when the
//! user chose it ("Use Windows' Snipping Tool" in Settings, `SnipSettings::use_windows_tool`).
//!
//! Explorer handles both keys. With shellman as the shell nothing does (for Win+Shift+S, not even
//! Windows' host for modern apps: seen on 26300). The switcher's hook (`keys`) asks here on each
//! key: S pressed while a Win key and Shift are held (and no Ctrl or Alt), and Print Screen pressed
//! alone, are swallowed, their repeats and releases too, and a snip is started. Print Screen is
//! taken only while Windows' "Use the Print screen key to open screen capture" is on
//! (`HKCU\Control Panel\Keyboard`, `PrintScreenKeyForSnippingEnabled`; on when the value is absent,
//! as in Windows 11). Off, the key passes, and Windows copies the screen to the clipboard as
//! before. Alt+Print Screen, Win+Print Screen and the others pass too. For Win+Shift+S, one press
//! of the unused mask key goes in place of the S, so that Win's release is not taken for a lone
//! tap. Only while shellman is the shell, and the chosen tool (or, failing it, the other) is there.
//!
//! Shellman's tool (`shellman-snip.exe`) stays resident: its named event
//! `Local\shellman-snip-summon<instance>` is set, and it freezes the screen at once. When it is not
//! running it is started, and its first run snips.
//!
//! Windows' overlay is Snipping Tool's, opened by its link `ms-screenclip:`. Snipping Tool is a
//! packaged app, and the link reaches it only while something hosts the immersive shell: Explorer,
//! or the host shellman runs without it (`app_host`). Without one, ShellExecute answers yes and
//! nothing opens. So the link is opened when the host is up; else the host is asked for, as Windows
//! Settings does (only if the user's "Windows apps" choice allows it), and then the link is opened;
//! else Snipping Tool is started through its alias, which needs no host but opens its window, not
//! the overlay (its New button starts a snip). Tried and not working without the host (26300,
//! Snipping Tool 11.2609): the alias with the link as its argument (the window again), its own
//! `/uri` switch (nothing), the activation manager's `ActivateForProtocol` (0x80270254).

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};
use std::sync::OnceLock;
use std::time::Duration;
use windows::core::HSTRING;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VIRTUAL_KEY, VK_S, VK_SNAPSHOT};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY, SW_SHOWNORMAL};

/// What to do with a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    /// Swallow it and start a snip.
    Open,
    /// Swallow it (a repeat, or the release of a key that opened the overlay).
    Swallow,
}

/// The whole rule, kept pure. `repeat`: the key was already down (auto-repeat). `held`: the key
/// whose press was taken and whose release has not come yet, if any. `print_screen`: whether
/// Windows' setting gives Print Screen to the snip.
pub fn decide(
    vk: VIRTUAL_KEY,
    down: bool,
    repeat: bool,
    mods: crate::taskkey::Mods,
    held: Option<VIRTUAL_KEY>,
    print_screen: bool,
) -> Verdict {
    if vk != VK_S && vk != VK_SNAPSHOT {
        return Verdict::Pass;
    }
    if held == Some(vk) && (repeat || !down) {
        // Its repeats while held, and its release, whatever the modifiers do meanwhile.
        return Verdict::Swallow;
    }
    // From here: a fresh press (also of a key whose release the hook never saw, as when the
    // secure desktop took the keyboard), or a key nobody took.
    if !down || repeat {
        return Verdict::Pass;
    }
    let open = if vk == VK_S {
        mods.win && mods.shift && !mods.ctrl && !mods.alt
    } else {
        print_screen && !mods.win && !mods.shift && !mods.ctrl && !mods.alt
    };
    if open {
        Verdict::Open
    } else {
        Verdict::Pass
    }
}

/// Windows' "Use the Print screen key to open screen capture", from its registry value: on unless
/// the value is there and 0. Windows 11 turned it on for everyone and leaves the value absent.
pub fn print_screen_snips(value: Option<u32>) -> bool {
    value != Some(0)
}

/// How to open the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    /// The `ms-screenclip:` link: the overlay itself.
    Link,
    /// `SnippingTool.exe`: its window.
    Alias,
}

/// `available`: the immersive shell is hosted now. `reachable`: the host may be started (the user
/// allows it and it is on this system). `start_host` starts it and waits; asked only then.
pub fn route(available: bool, reachable: bool, start_host: impl FnOnce() -> bool) -> Route {
    if available || (reachable && start_host()) {
        Route::Link
    } else {
        Route::Alias
    }
}

/// Which snipping tool a key starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Shellman,
    Windows,
}

/// The tool for a key: the one the user chose when it is there, else the other, else none (the
/// key passes). `own`: `shellman-snip.exe` is beside the switcher; `windows`: Snipping Tool is
/// installed.
pub fn pick(use_windows: bool, own: bool, windows: bool) -> Option<Tool> {
    match (use_windows, own, windows) {
        (false, true, _) | (true, true, false) => Some(Tool::Shellman),
        (_, _, true) => Some(Tool::Windows),
        _ => None,
    }
}

/// The key taken (its code), 0 for none.
static HELD: AtomicU16 = AtomicU16::new(0);

/// Called by the hook for every key (S and Print Screen are the only ones looked at). True:
/// swallow it.
pub fn on_key(vk: VIRTUAL_KEY, down: bool, mods: impl FnOnce() -> crate::taskkey::Mods) -> bool {
    if vk != VK_S && vk != VK_SNAPSHOT {
        return false;
    }
    let held = Some(VIRTUAL_KEY(HELD.load(Ordering::Acquire))).filter(|k| k.0 != 0);
    let mods = if down { mods() } else { crate::taskkey::Mods::default() };
    // During the hook Windows has not yet recorded this event, so "already down" is a repeat.
    let repeat = down && unsafe { GetAsyncKeyState(vk.0 as i32) } < 0;
    // The setting is read only for a fresh Print Screen press.
    let print_screen = vk == VK_SNAPSHOT && down && !repeat && print_screen_setting();
    match decide(vk, down, repeat, mods, held, print_screen) {
        Verdict::Pass => {
            // A fresh press of the key still marked held: its release was missed. Forget it.
            if held == Some(vk) {
                HELD.store(0, Ordering::Release);
            }
            false
        }
        Verdict::Swallow => {
            if !down {
                HELD.store(0, Ordering::Release);
            }
            true
        }
        Verdict::Open => {
            let Some(tool) = chosen() else {
                return false;
            };
            HELD.store(vk.0, Ordering::Release);
            // With Win down, Windows must see a key, or Win's release opens Start. For both keys,
            // it makes this process the last input's sender, so it may hand on the foreground.
            crate::keys::send_mask();
            shellman_core::timing::mark("snip key");
            match tool {
                Tool::Shellman => {
                    std::thread::spawn(summon_own);
                }
                Tool::Windows => {
                    std::thread::spawn(open);
                }
            }
            true
        }
    }
}

fn print_screen_setting() -> bool {
    use shellman_core::registry::{Hive, Real, Registry, Value};
    let value = match Real.get(Hive::Hkcu, r"Control Panel\Keyboard", "PrintScreenKeyForSnippingEnabled") {
        Some(Value::Dword(v)) => Some(v),
        _ => None,
    };
    print_screen_snips(value)
}

/// Snipping Tool's app execution alias.
fn alias() -> Option<std::path::PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(std::path::PathBuf::from(local).join(r"Microsoft\WindowsApps\SnippingTool.exe"))
}

/// The tool the keys start, or none when they are not shellman's: it is not the shell, or no tool
/// is there to start.
fn chosen() -> Option<Tool> {
    static SNIPPING_TOOL: OnceLock<bool> = OnceLock::new();
    if !crate::winkey::shellman_is_shell() {
        return None;
    }
    // The alias is a reparse point (an app execution link): look at the link itself.
    let windows = *SNIPPING_TOOL.get_or_init(|| alias().is_some_and(|a| std::fs::symlink_metadata(a).is_ok()));
    let own = own_exe().is_some_and(|p| p.exists());
    // Read at each press, so a change in Settings counts at once (a small file, read in well
    // under a millisecond).
    let use_windows = shellman_core::settings::snip::SnipSettings::load().use_windows_tool;
    pick(use_windows, own, windows)
}

/// `shellman-snip.exe`, beside this program.
fn own_exe() -> Option<std::path::PathBuf> {
    std::env::current_exe().ok()?.parent().map(|d| d.join("shellman-snip.exe"))
}

/// Shellman's snipping tool: signal the resident one, or start it (its first run snips).
fn summon_own() {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
    let instance = std::env::var("SHELLMAN_INSTANCE").unwrap_or_default();
    let name = HSTRING::from(format!("Local\\shellman-snip-summon{instance}"));
    // SAFETY: the handle is closed once set.
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if let Ok(event) = OpenEventW(EVENT_MODIFY_STATE, false, &name) {
            let _ = SetEvent(event);
            let _ = CloseHandle(event);
            return;
        }
    }
    shellman_core::sibling::start("snip");
}

/// How long a press waits for the host to come up; it took half a second when measured.
const HOST_WAIT: Duration = Duration::from_secs(5);

/// Open Windows' overlay, or Snipping Tool's window: see the module's note. Blocks while the host
/// starts, so it runs on a thread of its own; a press meanwhile is dropped.
fn open() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    use shellman_core::app_host;
    let how = route(app_host::modern_apps_available(), app_host::modern_apps_reachable(), || app_host::want_now(HOST_WAIT));
    // SAFETY: COM initialised on this thread first; the strings outlive the calls.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        let execute = |file: &HSTRING| ShellExecuteW(None, &HSTRING::from("open"), file, None, None, SW_SHOWNORMAL).0 as usize > 32;
        let linked = how == Route::Link && execute(&HSTRING::from("ms-screenclip:"));
        if !linked {
            if let Some(alias) = alias() {
                execute(&HSTRING::from(alias.as_os_str()));
            }
        }
    }
    BUSY.store(false, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::taskkey::Mods;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_E, VK_N, VK_TAB};

    const WIN_SHIFT: Mods = Mods { ctrl: false, shift: true, alt: false, win: true };
    const NONE: Mods = Mods { ctrl: false, shift: false, alt: false, win: false };

    /// A fresh press, an auto-repeat, and a release.
    fn press(vk: VIRTUAL_KEY, mods: Mods, held: Option<VIRTUAL_KEY>, print_screen: bool) -> Verdict {
        decide(vk, true, false, mods, held, print_screen)
    }
    fn repeat(vk: VIRTUAL_KEY, mods: Mods, held: Option<VIRTUAL_KEY>) -> Verdict {
        decide(vk, true, true, mods, held, true)
    }
    fn release(vk: VIRTUAL_KEY, held: Option<VIRTUAL_KEY>) -> Verdict {
        decide(vk, false, false, NONE, held, true)
    }

    #[test]
    fn win_shift_s_opens_and_its_repeats_and_release_are_kept_too() {
        assert_eq!(press(VK_S, WIN_SHIFT, None, true), Verdict::Open);
        assert_eq!(repeat(VK_S, WIN_SHIFT, Some(VK_S)), Verdict::Swallow);
        // Win and Shift let go first, then S: its release is still ours.
        assert_eq!(repeat(VK_S, NONE, Some(VK_S)), Verdict::Swallow);
        assert_eq!(release(VK_S, Some(VK_S)), Verdict::Swallow);
        // The Print Screen setting has nothing to do with Win+Shift+S.
        assert_eq!(press(VK_S, WIN_SHIFT, None, false), Verdict::Open);
    }

    #[test]
    fn other_s_chords_pass() {
        assert_eq!(press(VK_S, NONE, None, true), Verdict::Pass, "plain S");
        assert_eq!(press(VK_S, Mods { shift: false, ..WIN_SHIFT }, None, true), Verdict::Pass, "Win+S is search");
        assert_eq!(press(VK_S, Mods { win: false, ..WIN_SHIFT }, None, true), Verdict::Pass, "Shift+S types S");
        assert_eq!(press(VK_S, Mods { ctrl: true, ..WIN_SHIFT }, None, true), Verdict::Pass, "Win+Ctrl+Shift+S");
        assert_eq!(press(VK_S, Mods { alt: true, ..WIN_SHIFT }, None, true), Verdict::Pass, "Win+Alt+Shift+S");
        assert_eq!(release(VK_S, None), Verdict::Pass, "a release nobody took");
        // S held down first, then Win and Shift: its repeats are not a press.
        assert_eq!(repeat(VK_S, WIN_SHIFT, None), Verdict::Pass);
    }

    #[test]
    fn print_screen_opens_when_the_setting_says_so() {
        assert_eq!(press(VK_SNAPSHOT, NONE, None, true), Verdict::Open);
        assert_eq!(repeat(VK_SNAPSHOT, NONE, Some(VK_SNAPSHOT)), Verdict::Swallow);
        assert_eq!(release(VK_SNAPSHOT, Some(VK_SNAPSHOT)), Verdict::Swallow);
        // Off: Windows copies the screen to the clipboard, as it always did.
        assert_eq!(press(VK_SNAPSHOT, NONE, None, false), Verdict::Pass);
        assert_eq!(release(VK_SNAPSHOT, None), Verdict::Pass);
    }

    #[test]
    fn print_screen_with_modifiers_passes() {
        let with = |m: Mods| press(VK_SNAPSHOT, m, None, true);
        assert_eq!(with(Mods { alt: true, ..NONE }), Verdict::Pass, "Alt+Print Screen copies the window");
        assert_eq!(with(Mods { win: true, ..NONE }), Verdict::Pass, "Win+Print Screen");
        assert_eq!(with(Mods { ctrl: true, ..NONE }), Verdict::Pass);
        assert_eq!(with(Mods { shift: true, ..NONE }), Verdict::Pass);
        assert_eq!(with(WIN_SHIFT), Verdict::Pass);
        // Alt+Print Screen held, then Alt let go: the repeats stay Windows'.
        assert_eq!(repeat(VK_SNAPSHOT, NONE, None), Verdict::Pass);
    }

    #[test]
    fn one_key_held_does_not_keep_the_other() {
        // S was taken; Print Screen is a fresh press, and S's release (no longer held) passes.
        assert_eq!(press(VK_SNAPSHOT, NONE, Some(VK_S), true), Verdict::Open);
        assert_eq!(release(VK_S, Some(VK_SNAPSHOT)), Verdict::Pass);
        assert_eq!(release(VK_SNAPSHOT, Some(VK_S)), Verdict::Pass, "a release nobody took");
    }

    #[test]
    fn a_missed_release_does_not_stick() {
        // Win+Shift+S taken, its release never seen (the secure desktop had the keyboard). The next
        // S is a fresh press, not a repeat: typed as usual, or a new Win+Shift+S.
        assert_eq!(press(VK_S, NONE, Some(VK_S), true), Verdict::Pass);
        assert_eq!(press(VK_S, WIN_SHIFT, Some(VK_S), true), Verdict::Open);
        assert_eq!(press(VK_SNAPSHOT, NONE, Some(VK_SNAPSHOT), true), Verdict::Open);
        assert_eq!(press(VK_SNAPSHOT, NONE, Some(VK_SNAPSHOT), false), Verdict::Pass);
    }

    #[test]
    fn other_keys_pass() {
        for vk in [VK_E, VK_N, VK_TAB] {
            assert_eq!(press(vk, WIN_SHIFT, None, true), Verdict::Pass);
            assert_eq!(repeat(vk, NONE, Some(VK_S)), Verdict::Pass);
            assert_eq!(release(vk, Some(VK_S)), Verdict::Pass);
        }
    }

    #[test]
    fn the_setting_is_on_unless_set_to_zero() {
        assert!(print_screen_snips(None), "absent, as in Windows 11 out of the box");
        assert!(print_screen_snips(Some(1)));
        assert!(!print_screen_snips(Some(0)));
    }

    #[test]
    fn the_link_needs_the_host_and_the_alias_does_not() {
        let never = || -> bool { panic!("the host is not asked for") };
        assert_eq!(route(true, true, never), Route::Link, "Explorer or the host is up");
        assert_eq!(route(false, false, never), Route::Alias, "the user said Never, or no host here");
        assert_eq!(route(false, true, || true), Route::Link, "started on demand");
        assert_eq!(route(false, true, || false), Route::Alias, "it did not come up in time");
    }

    #[test]
    fn the_chosen_tool_is_used_when_it_is_there_else_the_other() {
        assert_eq!(pick(false, true, true), Some(Tool::Shellman));
        assert_eq!(pick(false, true, false), Some(Tool::Shellman));
        assert_eq!(pick(true, true, true), Some(Tool::Windows));
        assert_eq!(pick(true, false, true), Some(Tool::Windows));
        // The chosen one missing: the other.
        assert_eq!(pick(true, true, false), Some(Tool::Shellman));
        assert_eq!(pick(false, false, true), Some(Tool::Windows));
        assert_eq!(pick(false, false, false), None);
        assert_eq!(pick(true, false, false), None);
    }

    #[test]
    fn the_alias_is_under_local_app_data() {
        let a = alias().expect("LOCALAPPDATA is set");
        assert!(a.ends_with(r"Microsoft\WindowsApps\SnippingTool.exe"));
    }

    #[test]
    #[ignore = "needs Snipping Tool installed on this machine"]
    fn snipping_tool_is_found() {
        assert!(alias().is_some_and(|a| std::fs::symlink_metadata(a).is_ok()));
    }
}
