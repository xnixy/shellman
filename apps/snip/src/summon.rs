//! One snipping tool at a time, resident, and summoned by a named event.
//!
//! The process stays resident (the session starts it with `--background`): a new GPUI process
//! takes 200 to 250 ms to show anything, too slow for a key that should freeze the screen at
//! once. Win+Shift+S and Print Screen (the switcher's hook, `snipkey`) or running
//! `shellman-snip.exe` again set `Local\shellman-snip-summon<instance>`; the resident wakes on its
//! own thread, freezes the screen there (`capture`), and only then wakes the UI with the pictures
//! ready. `SHELLMAN_INSTANCE` is added to the names, so a test copy runs beside the real one
//! without the two finding each other.

use windows::core::HSTRING;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForSingleObject, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY};

pub enum Claim {
    Resident(Instance),
    Signalled,
}

/// The resident's end of the signal; keeps the mutex for as long as the process lives.
pub struct Instance {
    event: HANDLE,
    _mutex: HANDLE,
}

/// The name of one of the tool's kernel objects. The switcher's hook signals
/// `Local\shellman-snip-summon<instance>`.
fn name(what: &str) -> HSTRING {
    let instance = std::env::var("SHELLMAN_INSTANCE").unwrap_or_default();
    HSTRING::from(format!("Local\\shellman-snip-{what}{instance}"))
}

/// Become the resident tool, or signal the one that is. The event is made before the mutex on
/// both sides, so whichever order two starts interleave in, the second finds the event. A
/// `--background` start that finds a resident leaves it alone.
pub fn claim(background: bool) -> Claim {
    unsafe {
        let Ok(event) = CreateEventW(None, false, false, &name("summon")) else {
            return Claim::Resident(Instance { event: HANDLE::default(), _mutex: HANDLE::default() });
        };
        let mutex = CreateMutexW(None, false, &name("resident"));
        if mutex.is_ok() && GetLastError() == ERROR_ALREADY_EXISTS {
            if !background {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                let _ = SetEvent(event);
            }
            return Claim::Signalled;
        }
        Claim::Resident(Instance { event, _mutex: mutex.unwrap_or_default() })
    }
}

impl Instance {
    /// Signal this very instance, as a second start would (a start without `--background`
    /// snips at once).
    pub fn summon(&self) {
        if !self.event.is_invalid() {
            unsafe {
                let _ = SetEvent(self.event);
            }
        }
    }

    /// Calls `on_summon` on a thread of its own for each signal, until the process ends.
    pub fn serve(&self, on_summon: impl Fn() + Send + 'static) {
        if self.event.is_invalid() {
            return;
        }
        let event = self.event.0 as isize;
        std::thread::Builder::new()
            .name("snip summons".into())
            .spawn(move || {
                let event = HANDLE(event as *mut _);
                while unsafe { WaitForSingleObject(event, INFINITE) }.0 == 0 {
                    on_summon();
                }
            })
            .expect("a thread for summons");
    }
}
