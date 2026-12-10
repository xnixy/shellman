//! Pasting a picked item into the window that was in front: give that window the foreground back
//! (while this process still has it, which Windows requires), put the item on the clipboard, wait
//! for the keys the pick was made with to be let go, and press Ctrl+V for the user.

use crate::item::Content;
use crate::read::Formats;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_V,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow, SetForegroundWindow};

/// How long to wait for the window to come to front, and for held keys to be let go.
const FRONT_WAIT: Duration = Duration::from_millis(500);
const KEYS_WAIT: Duration = Duration::from_millis(1000);

/// Hands the foreground back to `target`. Call while the panel still has it (before hiding).
pub fn give_back(target: isize) {
    let t = HWND(target as *mut _);
    if target != 0 && unsafe { IsWindow(Some(t)) }.as_bool() {
        let _ = unsafe { SetForegroundWindow(t) };
    }
}

/// On a thread of its own: put `content` on the clipboard (owned by `owner`) and, once `target`
/// is in front, paste it there. Nothing is pressed when the clipboard could not be set or the
/// window is gone; the item is still on the clipboard then for the user to paste.
pub fn paste(content: Content, plain: bool, owner: isize, target: isize) {
    std::thread::spawn(move || {
        let forms = crate::write::forms(&content, plain, &Formats::register());
        if !crate::write::put(HWND(owner as *mut _), &forms) {
            return;
        }
        let t = HWND(target as *mut _);
        if target == 0 || !unsafe { IsWindow(Some(t)) }.as_bool() {
            return;
        }
        let start = Instant::now();
        while unsafe { GetForegroundWindow() } != t && start.elapsed() < FRONT_WAIT {
            std::thread::sleep(Duration::from_millis(10));
        }
        if unsafe { GetForegroundWindow() } != t {
            return;
        }
        // Shift+Enter picked a plain paste; with Shift still down, Ctrl+V would be Ctrl+Shift+V.
        let mods = [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN];
        let start = Instant::now();
        while mods.iter().any(|&k| held(k)) && start.elapsed() < KEYS_WAIT {
            std::thread::sleep(Duration::from_millis(10));
        }
        // Another window may have come to the front meanwhile: Ctrl+V is never sent to it.
        if unsafe { GetForegroundWindow() } != t {
            return;
        }
        // Still held: Shift is let go for the paste. Alt and Win are not (a lone Alt or Win
        // release opens a menu bar or the launcher), nor Ctrl, which Ctrl+V holds anyway.
        let mut keys: Vec<INPUT> = if held(VK_SHIFT) { vec![key(VK_SHIFT, KEYEVENTF_KEYUP)] } else { Vec::new() };
        keys.extend([
            key(VK_CONTROL, KEYBD_EVENT_FLAGS(0)),
            key(VK_V, KEYBD_EVENT_FLAGS(0)),
            key(VK_V, KEYEVENTF_KEYUP),
            key(VK_CONTROL, KEYEVENTF_KEYUP),
        ]);
        unsafe {
            SendInput(&keys, size_of::<INPUT>() as i32);
        }
    });
}

fn held(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

fn key(vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() } } }
}
