//! Shell windows (the bars, the dock, the shelf, the desktop and their panels) are never left
//! minimized.
//!
//! They have no minimize box, but that only stops the minimize button and the system menu.
//! "Minimize all" (Win+D, Win+M), which Windows' own shell host runs when shellman starts it for
//! modern apps (`app_host`), calls `ShowWindow` on every visible top-level window, ours included.
//! Seen on 26300: every bar, dock, shelf and wallpaper window was left minimized, laid out as
//! small caption strips along the bottom of the primary monitor. So a shell window's window
//! procedure asks [`message`] about each message: a minimize command is refused, and a window that
//! was minimized anyway is restored at once, without taking the focus, in the place it had.

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{ShowWindowAsync, SC_MINIMIZE, SIZE_MINIMIZED, SW_SHOWNOACTIVATE, WM_SIZE, WM_SYSCOMMAND};

/// What a shell window's procedure does with `msg`: `Some(result)` to return at once, `None` to
/// handle it as it would anyway.
pub fn message(hwnd: isize, msg: u32, wparam: usize) -> Option<isize> {
    match decide(msg, wparam) {
        Verdict::Refuse => Some(0),
        Verdict::Restore => {
            // Posted, not done here: the window is still in the middle of being minimized, and a
            // GPUI window must not be shown or sized from inside its own handling of a message.
            unsafe {
                let _ = ShowWindowAsync(HWND(hwnd as *mut _), SW_SHOWNOACTIVATE);
            }
            None
        }
        Verdict::Pass => None,
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Refuse,
    Restore,
    Pass,
}

fn decide(msg: u32, wparam: usize) -> Verdict {
    match msg {
        // The low four bits of a system command are Windows' own.
        WM_SYSCOMMAND if wparam & 0xFFF0 == SC_MINIMIZE as usize => Verdict::Refuse,
        WM_SIZE if wparam == SIZE_MINIMIZED as usize => Verdict::Restore,
        _ => Verdict::Pass,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{SC_CLOSE, SC_RESTORE, SIZE_MAXIMIZED, SIZE_RESTORED, WM_MOVE};

    #[test]
    fn a_minimize_command_is_refused_whatever_its_low_bits() {
        assert_eq!(decide(WM_SYSCOMMAND, SC_MINIMIZE as usize), Verdict::Refuse);
        assert_eq!(decide(WM_SYSCOMMAND, SC_MINIMIZE as usize | 0x2), Verdict::Refuse);
    }

    #[test]
    fn other_commands_pass() {
        assert_eq!(decide(WM_SYSCOMMAND, SC_CLOSE as usize), Verdict::Pass);
        assert_eq!(decide(WM_SYSCOMMAND, SC_RESTORE as usize), Verdict::Pass);
    }

    #[test]
    fn only_a_minimized_size_is_undone() {
        assert_eq!(decide(WM_SIZE, SIZE_MINIMIZED as usize), Verdict::Restore);
        assert_eq!(decide(WM_SIZE, SIZE_RESTORED as usize), Verdict::Pass);
        assert_eq!(decide(WM_SIZE, SIZE_MAXIMIZED as usize), Verdict::Pass);
        assert_eq!(decide(WM_MOVE, SIZE_MINIMIZED as usize), Verdict::Pass);
    }
}
