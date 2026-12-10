//! Decoding the picture on show, and the ones either side of it so the arrow keys are instant, on
//! a worker thread. Only the pictures last asked for are kept.
//!
//! A still picture is kept at its full size and at halves of it down to about 1000 pixels: the
//! GPU draws a picture shrunk to the window from the nearest half rather than from the whole, so
//! a fitted photo looks smooth instead of grainy.

use crate::decode::{self, Decoded};
use gpui::RenderImage;
use image::{Frame, RgbaImage};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Condvar, Mutex};

/// A picture and how far it is turned (quarter turns clockwise).
pub type Key = (PathBuf, u8);

/// The smallest half kept, by its longest side.
const SMALLEST: u32 = 1024;

/// A picture ready to show.
pub struct Shown {
    /// Its full size first, then each half.
    pub levels: Vec<Arc<RenderImage>>,
    /// Its size as shown (after turning).
    pub size: (u32, u32),
    /// The size of `levels[0]`'s pixels (smaller than `size` for a picture too large to keep whole).
    pub pixels: (u32, u32),
}

impl Shown {
    /// The level to draw at `device_scale` device pixels per pixel of `levels[0]`: the smallest
    /// that still has at least one pixel per screen pixel.
    pub fn level_for(&self, device_scale: f32) -> &Arc<RenderImage> {
        let k = if device_scale > 0.0 { (1.0 / device_scale).log2().floor().max(0.0) as usize } else { 0 };
        &self.levels[k.min(self.levels.len() - 1)]
    }
}

type Shared = Arc<(Mutex<Vec<Key>>, Condvar)>;

pub struct Loader {
    shared: Shared,
    rx: Receiver<(Key, Result<Shown, String>)>,
    kept: Vec<(Key, Result<Shown, String>)>,
    wanted: Vec<Key>,
    released: Vec<Arc<RenderImage>>,
}

impl Loader {
    pub fn new(wake: impl Fn() + Send + 'static) -> Self {
        let shared: Shared = Arc::new((Mutex::new(Vec::new()), Condvar::new()));
        let (tx, rx) = channel();
        let worker_shared = shared.clone();
        std::thread::spawn(move || {
            crate::com::ensure();
            let Some(factory) = decode::factory() else { return };
            loop {
                let key = {
                    let (lock, cv) = &*worker_shared;
                    let Ok(mut q) = lock.lock() else { return };
                    loop {
                        if let Some(k) = q.pop() {
                            break k;
                        }
                        q = match cv.wait(q) {
                            Ok(q) => q,
                            Err(_) => return,
                        };
                    }
                };
                let shown = decode::decode(&factory, &key.0, key.1).map(pyramid);
                if tx.send((key, shown)).is_err() {
                    return;
                }
                wake();
            }
        });
        Self { shared, rx, kept: Vec::new(), wanted: Vec::new(), released: Vec::new() }
    }

    /// The pictures wanted now, the one on show first. Anything else kept is let go of.
    pub fn want(&mut self, keys: Vec<Key>) {
        if keys == self.wanted {
            return;
        }
        self.wanted = keys;
        self.release_unwanted();
        let (lock, cv) = &*self.shared;
        if let Ok(mut q) = lock.lock() {
            *q = self.wanted.iter().rev().filter(|k| !self.kept.iter().any(|(have, _)| have == *k)).cloned().collect();
            cv.notify_one();
        }
    }

    /// The decoded picture, or why it could not be shown; None while it is being decoded.
    pub fn get(&self, key: &Key) -> Option<&Result<Shown, String>> {
        self.kept.iter().find(|(k, _)| k == key).map(|(_, s)| s)
    }

    /// Takes in what was decoded; true when anything arrived.
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok((key, shown)) = self.rx.try_recv() {
            any = true;
            self.kept.retain(|(k, _)| *k != key);
            self.kept.push((key, shown));
        }
        if any {
            self.release_unwanted();
        }
        any
    }

    /// Forgets every kept turn of `path` (it was deleted).
    pub fn forget(&mut self, path: &std::path::Path) {
        let (gone, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut self.kept).into_iter().partition(|(k, _)| k.0 == path);
        self.kept = kept;
        for (_, s) in gone {
            if let Ok(s) = s {
                self.released.extend(s.levels);
            }
        }
    }

    fn release_unwanted(&mut self) {
        let wanted = &self.wanted;
        let (keep, gone): (Vec<_>, Vec<_>) = std::mem::take(&mut self.kept).into_iter().partition(|(k, _)| wanted.contains(k));
        self.kept = keep;
        for (_, s) in gone {
            if let Ok(s) = s {
                self.released.extend(s.levels);
            }
        }
    }

    /// Pictures no longer kept: the window frees them (`Window::drop_image`).
    pub fn take_released(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.released)
    }
}

/// A decoded picture with its halves.
fn pyramid(d: Decoded) -> Shown {
    let animated = d.image.frame_count() > 1;
    let mut levels = vec![d.image.clone()];
    if !animated {
        let (mut w, mut h) = d.pixels;
        let mut bytes = d.image.as_bytes(0).map(<[u8]>::to_vec).unwrap_or_default();
        while w.max(h) > SMALLEST && w >= 2 && h >= 2 {
            let (nw, nh, half) = halve(w, h, &bytes);
            let Some(buffer) = RgbaImage::from_raw(nw, nh, half.clone()) else { break };
            levels.push(Arc::new(RenderImage::new(vec![Frame::new(buffer)])));
            (w, h, bytes) = (nw, nh, half);
        }
    }
    Shown { levels, size: d.size, pixels: d.pixels }
}

/// Halves a 4-byte-per-pixel picture, each new pixel the average of two by two old ones (the last
/// odd row or column is dropped).
pub fn halve(w: u32, h: u32, px: &[u8]) -> (u32, u32, Vec<u8>) {
    let (nw, nh) = (w / 2, h / 2);
    let stride = w as usize * 4;
    let mut out = vec![0u8; nw as usize * nh as usize * 4];
    for y in 0..nh as usize {
        let (r0, r1) = (2 * y * stride, (2 * y + 1) * stride);
        for x in 0..nw as usize {
            let (a, b) = (r0 + 8 * x, r1 + 8 * x);
            for c in 0..4 {
                let sum = px[a + c] as u32 + px[a + 4 + c] as u32 + px[b + c] as u32 + px[b + 4 + c] as u32;
                out[(y * nw as usize + x) * 4 + c] = ((sum + 2) / 4) as u8;
            }
        }
    }
    (nw, nh, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halving_averages_each_square_of_four() {
        // 3 x 2: the third column is dropped.
        let px = [
            0, 0, 0, 255, 100, 100, 100, 255, 9, 9, 9, 9, //
            200, 200, 200, 255, 100, 100, 100, 255, 9, 9, 9, 9,
        ];
        assert_eq!(halve(3, 2, &px), (1, 1, vec![100, 100, 100, 255]));
    }

    #[test]
    fn the_level_drawn_has_a_pixel_for_every_screen_pixel() {
        let img = |s: u32| Arc::new(RenderImage::new(vec![Frame::new(RgbaImage::new(s, s))]));
        let shown = Shown { levels: vec![img(8), img(4), img(2)], size: (8, 8), pixels: (8, 8) };
        let size = |s: f32| shown.level_for(s).size(0).width.0;
        assert_eq!(size(2.0), 8);
        assert_eq!(size(1.0), 8);
        assert_eq!(size(0.6), 8);
        assert_eq!(size(0.5), 4);
        assert_eq!(size(0.3), 4);
        assert_eq!(size(0.25), 2);
        assert_eq!(size(0.01), 2);
    }

    #[test]
    fn big_stills_get_halves_down_to_about_a_thousand_pixels() {
        let d = Decoded {
            image: Arc::new(RenderImage::new(vec![Frame::new(RgbaImage::new(4000, 3000))])),
            size: (4000, 3000),
            pixels: (4000, 3000),
        };
        let s = pyramid(d);
        let sides: Vec<i32> = s.levels.iter().map(|l| l.size(0).width.0).collect();
        assert_eq!(sides, [4000, 2000, 1000]);
    }
}
