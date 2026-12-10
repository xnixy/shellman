//! Which windows need a frame (a shellman patch, see `third_party/gpui_platform_windows/PATCHED.md`).
//!
//! The vsync thread used to invalidate every window on every vsync, so each window took a
//! WM_PAINT per refresh (240 a second on a 240 Hz display) only to find, most of the time,
//! nothing to draw. GPUI says when a window needs a frame through
//! [`gpui::PlatformWindow::frame_waker`]: when it becomes dirty, when a next-frame callback or an
//! animation is waiting, when a throttled frame must be retried. The vsync thread now invalidates
//! only windows that asked, plus those in a touchpad gesture, which DirectManipulation drives from
//! the paint (its `Update`) and which reports its own progress only from there.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

pub(crate) struct FrameDemand {
    /// A frame was asked for since the vsync thread last looked.
    wanted: AtomicBool,
    /// Until when (milliseconds from [`epoch`]) the window takes a paint every vsync whether or
    /// not it asked: a touchpad gesture is in progress, or may be about to start.
    gesture_until: AtomicU64,
}

impl FrameDemand {
    /// A new window wants its first frame.
    pub(crate) fn new() -> Self {
        Self { wanted: AtomicBool::new(true), gesture_until: AtomicU64::new(0) }
    }

    /// Ask for a frame at the next vsync.
    pub(crate) fn want(&self) {
        self.wanted.store(true, Ordering::Release);
    }

    /// Whether to invalidate the window at this vsync; an ask is used up.
    pub(crate) fn take(&self) -> bool {
        let asked = self.wanted.swap(false, Ordering::AcqRel);
        asked || now() < self.gesture_until.load(Ordering::Acquire)
    }

    /// A touchpad touched the window: paint every vsync for a while, so DirectManipulation is
    /// updated and can tell whether a gesture starts.
    pub(crate) fn touched(&self, grace: Duration) {
        let until = now().saturating_add(grace.as_millis() as u64);
        self.gesture_until.fetch_max(until, Ordering::AcqRel);
    }

    /// A gesture (or its inertia) is running: paint every vsync until it ends.
    pub(crate) fn gesture_running(&self) {
        self.gesture_until.store(u64::MAX, Ordering::Release);
    }

    /// The gesture is over: one more frame delivers its last events, then idle again.
    pub(crate) fn gesture_over(&self) {
        self.gesture_until.store(0, Ordering::Release);
        self.want();
    }
}

fn now() -> u64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}
