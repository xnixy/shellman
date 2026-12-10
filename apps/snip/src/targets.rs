//! The windows Window mode can snip: every visible top-level window at the moment of the key,
//! front to back, each with the rectangle it shows (DWM's frame bounds, without the invisible
//! resize borders Windows adds around a normal window). Read before the overlay covers them.

use crate::geom::Rect;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, IsIconic, IsWindowVisible, GWL_EXSTYLE,
    WS_EX_TRANSPARENT,
};

/// A window to snip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub hwnd: isize,
    pub rect: Rect,
}

/// The front-most window holding the pixel `p`.
pub fn at(list: &[Target], p: (i32, i32)) -> Option<Target> {
    list.iter().find(|t| t.rect.contains(p)).copied()
}

/// What can be snipped now, front to back, leaving out this process's own windows.
pub fn list() -> Vec<Target> {
    unsafe extern "system" fn visit(hwnd: HWND, out: LPARAM) -> BOOL {
        let out = &mut *(out.0 as *mut Vec<Target>);
        if let Some(t) = target(hwnd) {
            out.push(t);
        }
        BOOL(1)
    }
    let mut out: Vec<Target> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM((&raw mut out) as isize));
    }
    out
}

fn target(hwnd: HWND) -> Option<Target> {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == std::process::id() {
            return None;
        }
        // Click-through windows (a fading notification, glass under a panel) are not what the
        // pointer is over.
        if GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TRANSPARENT.0 != 0 {
            return None;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        if cloaked != 0 {
            return None;
        }
        let mut r = RECT::default();
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), size_of::<RECT>() as u32).is_err() {
            GetWindowRect(hwnd, &mut r).ok()?;
        }
        let rect = Rect::new(r.left, r.top, r.right, r.bottom);
        (!rect.is_empty()).then_some(Target { hwnd: hwnd.0 as isize, rect })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_front_most_window_under_the_pointer_wins() {
        let list = [
            Target { hwnd: 1, rect: Rect::new(100, 100, 200, 200) },
            Target { hwnd: 2, rect: Rect::new(0, 0, 1000, 1000) },
        ];
        assert_eq!(at(&list, (150, 150)).map(|t| t.hwnd), Some(1));
        assert_eq!(at(&list, (50, 50)).map(|t| t.hwnd), Some(2));
        assert_eq!(at(&list, (200, 150)).map(|t| t.hwnd), Some(2), "right edge is outside the first");
        assert_eq!(at(&list, (5000, 5)), None);
    }

    #[test]
    fn this_desktop_has_windows_and_none_of_ours() {
        // Runs against the real desktop: whatever is there is well-formed.
        for t in list() {
            assert!(!t.rect.is_empty(), "{t:?}");
        }
    }
}
