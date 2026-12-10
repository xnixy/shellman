//! COM for the threads that read pictures and their details. A thread joins the multithreaded
//! apartment the first time it asks, and leaves it when it ends; one already in an apartment of
//! its own keeps that one.

use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

struct Joined(bool);

impl Drop for Joined {
    fn drop(&mut self) {
        if self.0 {
            unsafe { CoUninitialize() };
        }
    }
}

thread_local! {
    static JOINED: Joined = Joined(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok());
}

/// Makes sure this thread can use COM objects.
pub fn ensure() {
    JOINED.with(|_| {});
}
