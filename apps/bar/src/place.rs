//! Putting a bar window exactly on a rectangle of physical pixels.
//!
//! Bars are placed with Windows directly rather than through the UI toolkit, whose positions are in points
//! of whichever monitor the window is on *before* the move, which is wrong as soon as monitors
//! have different scales.
//!
//! Moving a window onto a monitor with another scale makes Windows send it `WM_DPICHANGED`, and
//! the window library answers by resizing the window by the ratio of the two scales, undoing the
//! size just set. So the rectangle is checked after the move and set once more: the window is on
//! its monitor by then, and the second move does not change its scale. The window's own frames
//! then follow the new scale, so the bar draws at its monitor's size.

use std::cell::RefCell;
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOOWNERZORDER,
};

thread_local! {
    static SOON: RefCell<Vec<Box<dyn FnOnce()>>> = RefCell::new(Vec::new());
}

/// Run `f` soon, outside the toolkit's updates. Moving, sizing, showing or hiding a bar window
/// makes Windows send it messages at once (`WM_SIZE` among them), which the toolkit cannot take
/// while it is in the middle of an update (a frame, an event, a window being opened): the window
/// would never learn its new size. Everything that does so goes through here, in order; the
/// shell runs the queue from a task of its own (`run_pending`).
pub fn soon(f: impl FnOnce() + 'static) {
    SOON.with(|q| q.borrow_mut().push(Box::new(f)));
    crate::wake::wake(0);
}

pub fn pending() -> bool {
    SOON.with(|q| !q.borrow().is_empty())
}

/// Run what `soon` queued (and anything that queues meanwhile).
pub fn run_pending() {
    loop {
        let batch = SOON.with(|q| std::mem::take(&mut *q.borrow_mut()));
        if batch.is_empty() {
            return;
        }
        for f in batch {
            f();
        }
    }
}

/// Move and size `hwnd` to `rect`, keeping it above other windows (soon: see `soon`). Does
/// nothing if it is already there.
pub fn put(hwnd: isize, rect: RECT) {
    soon(move || put_now(hwnd, rect));
}

fn put_now(hwnd: isize, rect: RECT) {
    move_to(HWND(hwnd as *mut _), rect);
    // Raising the window can leave its glass backdrop above it, blurring what it shows.
    shellman_gpui::surface::keep_glass_under(hwnd);
}

fn move_to(hwnd: HWND, rect: RECT) {
    for _ in 0..2 {
        let mut now = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut now) }.is_ok() && now == rect {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                Some(HWND_TOPMOST),
                rect.left,
                rect.top,
                rect.right - rect.left,
                rect.bottom - rect.top,
                SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            );
        }
    }
}
