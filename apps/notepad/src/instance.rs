//! One Notepad window per sign-in: opening a file while Notepad is open adds a tab to the open
//! window instead of opening another (and only that window keeps the session, so two never write
//! over each other's).
//!
//! The first process holds a named mutex and marks its window with a window property; a later one
//! finds the mutex taken, finds that window, checks it is Notepad's (its process runs this same
//! program), and sends it the files to open in a `WM_COPYDATA` message, then exits. Windows'
//! integrity levels keep a less trusted process from sending it; what it carries is only a list of
//! files to open, which the window reads like any it is given on its command line.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, EnumWindows, GetPropW, GetWindowThreadProcessId, IsIconic, RemovePropW, SendMessageTimeoutW,
    SetForegroundWindow, SetPropW, ShowWindow, SMTO_ABORTIFHUNG, SW_RESTORE, WM_COPYDATA, WM_NCDESTROY,
};

/// Marks a `WM_COPYDATA` message as a list of files for Notepad.
const MAGIC: usize = 0x4E50_4144;
const SUBCLASS_ID: usize = 0x4E50_4144;
/// How long a start waits for the first window to appear (it may be starting too).
const FIND_FOR: Duration = Duration::from_secs(5);

fn prop_name() -> HSTRING {
    HSTRING::from(format!("shellman-notepad-window{}", std::env::var("SHELLMAN_INSTANCE").unwrap_or_default()))
}

pub enum Claim {
    First(Resident),
    /// Another window took the files.
    HandedOver,
}

/// The first process's claim; keeps the mutex for as long as it lives.
pub struct Resident {
    _mutex: Option<HANDLE>,
    /// Whether this window keeps the session (false when another window is open and would not
    /// take the files).
    pub keeps_session: bool,
}

impl Drop for Resident {
    fn drop(&mut self) {
        if let Some(m) = self._mutex.take() {
            unsafe {
                let _ = CloseHandle(m);
            }
        }
    }
}

/// Become the Notepad window, or give `files` to the one that is.
pub fn claim(files: &[PathBuf]) -> Claim {
    let name = HSTRING::from(format!(
        "Local\\shellman-notepad-resident{}",
        std::env::var("SHELLMAN_INSTANCE").unwrap_or_default()
    ));
    let mutex = unsafe { CreateMutexW(None, false, &name) };
    let taken = mutex.is_ok() && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    if !taken {
        return Claim::First(Resident { _mutex: mutex.ok(), keeps_session: true });
    }
    if let Ok(m) = mutex {
        unsafe {
            let _ = CloseHandle(m);
        }
    }
    let t0 = Instant::now();
    while t0.elapsed() < FIND_FOR {
        if let Some(hwnd) = find_window() {
            if send(hwnd, files) {
                return Claim::HandedOver;
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Claim::First(Resident { _mutex: None, keeps_session: false })
}

fn find_window() -> Option<HWND> {
    unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
        unsafe {
            if !GetPropW(hwnd, &prop_name()).is_invalid() && is_ours(hwnd) {
                *(found.0 as *mut Option<HWND>) = Some(hwnd);
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let mut found: Option<HWND> = None;
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize));
    }
    found
}

/// Whether `hwnd`'s process runs this same program.
fn is_ours(hwnd: HWND) -> bool {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    let Some(theirs) = image_of(pid) else { return false };
    std::env::current_exe().is_ok_and(|me| me.to_string_lossy().eq_ignore_ascii_case(&theirs))
}

fn image_of(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn send(hwnd: HWND, files: &[PathBuf]) -> bool {
    let mut payload: Vec<u16> = Vec::new();
    for f in files {
        let abs = std::path::absolute(f).unwrap_or_else(|_| f.clone());
        payload.extend(abs.to_string_lossy().encode_utf16());
        payload.push(0);
    }
    let data = COPYDATASTRUCT { dwData: MAGIC, cbData: (payload.len() * 2) as u32, lpData: payload.as_mut_ptr().cast() };
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        // The window comes to the front for the new tab: let it.
        let _ = AllowSetForegroundWindow(pid);
        let mut result = 0usize;
        let sent = SendMessageTimeoutW(
            hwnd,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&data as *const _ as isize),
            SMTO_ABORTIFHUNG,
            3000,
            Some(&mut result),
        );
        sent.0 != 0 && result == 1
    }
}

/// Files handed over by later starts, for the window to open.
pub type Inbox = Arc<Mutex<Vec<Vec<PathBuf>>>>;

struct Listener {
    inbox: Inbox,
    wake: Box<dyn Fn()>,
}

/// Marks `hwnd` as the Notepad window and listens for files handed to it; `wake` is called (on
/// the UI thread) when some arrive.
pub fn listen(hwnd: isize, wake: impl Fn() + 'static) -> Inbox {
    let inbox: Inbox = Arc::default();
    if hwnd == 0 {
        return inbox;
    }
    let listener = Box::into_raw(Box::new(Listener { inbox: inbox.clone(), wake: Box::new(wake) }));
    unsafe {
        let h = HWND(hwnd as *mut _);
        let _ = SetPropW(h, &prop_name(), Some(HANDLE(1 as *mut _)));
        let _ = SetWindowSubclass(h, Some(proc), SUBCLASS_ID, listener as usize);
    }
    inbox
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM, id: usize, data: usize) -> LRESULT {
    unsafe {
        match msg {
            WM_COPYDATA => {
                let cds = &*(lparam.0 as *const COPYDATASTRUCT);
                if cds.dwData != MAGIC {
                    return DefSubclassProc(hwnd, msg, wparam, lparam);
                }
                let units = std::slice::from_raw_parts(cds.lpData as *const u16, cds.cbData as usize / 2);
                let files: Vec<PathBuf> = units
                    .split(|&u| u == 0)
                    .filter(|s| !s.is_empty())
                    .take(256)
                    .map(|s| PathBuf::from(String::from_utf16_lossy(s)))
                    .collect();
                let listener = &*(data as *const Listener);
                if let Ok(mut inbox) = listener.inbox.lock() {
                    inbox.push(files);
                }
                (listener.wake)();
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetForegroundWindow(hwnd);
                LRESULT(1)
            }
            WM_NCDESTROY => {
                let _ = RemovePropW(hwnd, &prop_name());
                let _ = RemoveWindowSubclass(hwnd, Some(proc), id);
                drop(Box::from_raw(data as *mut Listener));
                DefSubclassProc(hwnd, msg, wparam, lparam)
            }
            _ => DefSubclassProc(hwnd, msg, wparam, lparam),
        }
    }
}
