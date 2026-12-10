//! The watcher: a message-only window on a thread of its own that Windows tells about each copy
//! (`AddClipboardFormatListener`). Between copies the thread sleeps in `GetMessageW`; nothing
//! polls. Each copy is read (`read`), turned into an item and added to the shared history, and
//! the panel is woken so an open list shows it.
//!
//! What this process puts on the clipboard itself (a paste from the panel) is owned by this
//! window, and the history has already moved that item to the top, so it is not read again.

use crate::read::{self, Formats};
use crate::state::{now, Shared};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{AddClipboardFormatListener, GetClipboardOwner};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW, TranslateMessage, HWND_MESSAGE,
    MSG, WINDOW_EX_STYLE, WINDOW_STYLE, WM_CLIPBOARDUPDATE, WNDCLASSW,
};

/// Start the watcher: read what was kept on disk, then listen. Returns at once.
pub fn start(shared: Arc<Shared>, dir: Option<std::path::PathBuf>) {
    let _ = std::thread::Builder::new().name("clipboard watcher".into()).spawn(move || {
        if let Some(dir) = dir {
            let (clears_seen, items) = crate::store::read(&dir);
            shared.lock().restore(clears_seen, items);
            shared.wake();
        }
        run(shared);
    });
}

thread_local! {
    /// The watcher thread's own: what its window procedure needs.
    static WATCHING: std::cell::RefCell<Option<(Arc<Shared>, Formats)>> = const { std::cell::RefCell::new(None) };
}

fn run(shared: Arc<Shared>) {
    let Some(hwnd) = window() else { return };
    shared.owner.store(hwnd.0 as isize, Ordering::Release);
    WATCHING.with(|w| *w.borrow_mut() = Some((shared, Formats::register())));
    if unsafe { AddClipboardFormatListener(hwnd) }.is_err() {
        return;
    }
    shellman_core::timing::mark_mem("clipboard watcher listening");
    let mut msg = MSG::default();
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

fn on_copy(shared: &Shared, hwnd: HWND, formats: &Formats) {
    if !shared.lock().settings.history {
        return;
    }
    // Our own paste: already at the top of the history.
    if unsafe { GetClipboardOwner() }.is_ok_and(|owner| owner == hwnd) {
        return;
    }
    let Some(found) = read::read(hwnd, formats) else { return };
    // Decoding and compressing a picture happens here, with the clipboard already closed.
    let Some(content) = read::content(found) else { return };
    if shared.lock().add(content, now()).is_some() {
        shared.wake();
    }
}

/// A message-only window: never shown, never listed, it only receives messages.
fn window() -> Option<HWND> {
    unsafe {
        let instance = GetModuleHandleW(None).ok()?;
        let class = w!("ShellmanClipboardWatcher");
        let wc = WNDCLASSW { lpfnWndProc: Some(proc_), hInstance: instance.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("shellman clipboard watcher"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            Some(instance.into()),
            None,
        )
        .ok()
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        // Taken out while it runs, so a message that arrives meanwhile cannot re-enter it.
        if let Some((shared, formats)) = WATCHING.with(|w| w.borrow_mut().take()) {
            on_copy(&shared, hwnd, &formats);
            WATCHING.with(|w| *w.borrow_mut() = Some((shared, formats)));
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
