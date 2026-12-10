//! The frozen screen a snip is chosen from: each monitor's picture made ready for GPUI, the
//! windows Window mode can pick, where the pointer was and which window was in front. Made on
//! the summon thread (or a delayed snip's), never on the UI thread, which only takes it.

use crate::bitmap::{Bitmap, Pixels};
use crate::capture::{self, Capturer};
use crate::geom::{self, Rect, Screen};
use crate::targets::{self, Target};
use gpui::RenderImage;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetForegroundWindow};

pub struct Frozen {
    pub screens: Vec<Screen>,
    /// One per screen, in the same order: what the overlay shows and the snip is cut from.
    pub images: Vec<Arc<RenderImage>>,
    pub targets: Vec<Target>,
    pub pointer: (i32, i32),
    /// The window that was in front (the keyboard's choice in Window mode).
    pub front: Option<isize>,
    /// When the summon came (`shellman_core::timing::now`), for measuring.
    pub asked: u64,
}

impl Frozen {
    /// The screen the pointer was on, else the first.
    pub fn pointer_screen(&self) -> usize {
        geom::screen_at(&self.screens, self.pointer).unwrap_or(0)
    }

    /// The desktop's pixels in `rect` (cut to the monitors), with what lies outside every
    /// monitor left transparent.
    pub fn cut(&self, rect: &Rect) -> Option<(Rect, Bitmap)> {
        let rect = geom::on_screens(rect, &self.screens)?;
        let pieces = geom::pieces(&rect, &self.screens);
        let sources: Vec<Pixels> = self
            .images
            .iter()
            .map(|img| {
                let size = img.size(0);
                Pixels { width: size.width.0 as u32, height: size.height.0 as u32, bgra: img.as_bytes(0).unwrap_or(&[]) }
            })
            .collect();
        Some((rect, Bitmap::stitch((rect.width(), rect.height()), &pieces, &sources)))
    }

    /// A window's snip: its frame, and in front of it nothing (what covered it is in the frozen
    /// picture too, as Windows' own tool does).
    pub fn window(&self, hwnd: isize) -> Option<(Rect, Bitmap)> {
        let t = self.targets.iter().find(|t| t.hwnd == hwnd)?;
        self.cut(&t.rect)
    }
}

/// A capture turned into an image GPUI can draw without copying it again (both are BGRA).
fn render_image(b: Bitmap) -> Option<Arc<RenderImage>> {
    let buffer = image::RgbaImage::from_raw(b.width, b.height, b.bgra)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buffer)])))
}

/// Freezes the screen when asked, one snip at a time.
#[derive(Default)]
pub struct Freezer {
    capturer: Mutex<Capturer>,
    ready: Mutex<Option<Frozen>>,
    /// A snip is being chosen (or frozen).
    busy: AtomicBool,
    /// A summon came while a snip was being chosen: the UI gives that one up.
    cancel: AtomicBool,
}

impl Freezer {
    /// Makes the capture devices now, so the first snip does not wait for them.
    pub fn warm_up(&self) {
        if let Ok(mut c) = self.capturer.lock() {
            c.warm_up();
        }
    }

    /// Freezes the screen for the UI to take, and says whether the UI should wake: true when
    /// the screen was frozen, or when a snip was under way already (the UI then gives it up, so
    /// the keys pressed again cancel, and a snip can never be stuck). False when nothing could
    /// be captured.
    pub fn freeze(&self, asked: u64) -> bool {
        if self.busy.swap(true, Ordering::AcqRel) {
            self.cancel.store(true, Ordering::Release);
            return true;
        }
        // Read before anything of ours shows.
        let front = unsafe { GetForegroundWindow() };
        let mut p = POINT::default();
        let _ = unsafe { GetCursorPos(&mut p) };
        let targets = targets::list();
        let screens = capture::screens();
        let shots = match self.capturer.lock() {
            Ok(mut c) => c.grab(&screens),
            Err(_) => Vec::new(),
        };
        shellman_core::timing::mark("captured");
        let mut kept_screens = Vec::new();
        let mut images = Vec::new();
        for shot in shots {
            if let Some(img) = render_image(shot.image) {
                kept_screens.push(shot.screen);
                images.push(img);
            }
        }
        if images.is_empty() {
            self.busy.store(false, Ordering::Release);
            return false;
        }
        let frozen = Frozen {
            screens: kept_screens,
            images,
            targets,
            pointer: (p.x, p.y),
            front: (!front.is_invalid()).then_some(front.0 as isize),
            asked,
        };
        if let Ok(mut r) = self.ready.lock() {
            *r = Some(frozen);
        }
        true
    }

    /// Whether a summon asked to give up the snip under way (once).
    pub fn take_cancel(&self) -> bool {
        self.cancel.swap(false, Ordering::AcqRel)
    }

    /// The frozen screen, once.
    pub fn take(&self) -> Option<Frozen> {
        self.ready.lock().ok()?.take()
    }

    /// The snip was taken or given up: the next summon freezes again.
    pub fn done(&self) {
        self.busy.store(false, Ordering::Release);
    }
}
