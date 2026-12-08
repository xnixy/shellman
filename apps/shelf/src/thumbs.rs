//! The shell's pictures for the shelf's items, the same ones Explorer shows: photo and video
//! previews, and each program's own icon (or the icon pack's). Two worker threads ask the shell
//! (`shellman_core::thumbs::extract_path_rgba`), newest request first, and wake the shelf when
//! one is ready; the pixels are kept here as plain RGBA for `cards` to draw from.
//!
//! Only what is on screen is asked for: the stacks' three newest items and an open fan's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

const WORKERS: usize = 2;
/// Past this many, the cache is cleared rather than grown.
const MAX_CACHED: usize = 2000;

/// A picture: straight (not premultiplied) RGBA, rows top to bottom.
#[derive(Debug, PartialEq, Eq)]
pub struct Pic {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
    /// Counts up per picture made, so a card drawn from it knows when it changed.
    pub serial: u64,
}

impl Pic {
    /// The pixel at (x, y) as straight RGBA 0 to 1; transparent outside.
    pub fn at(&self, x: i64, y: i64) -> [f32; 4] {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return [0.0; 4];
        }
        let i = (y as usize * self.w as usize + x as usize) * 4;
        let p = &self.rgba[i..i + 4];
        [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, p[3] as f32 / 255.0]
    }

    /// Bilinear sample at (u, v), 0 to 1 across the picture, premultiplied; transparent past the
    /// edges (an icon laid on a card fades out at its sides rather than smearing).
    pub fn sample(&self, u: f32, v: f32, clamp: bool) -> [f32; 4] {
        let (fx, fy) = (u * self.w as f32 - 0.5, v * self.h as f32 - 0.5);
        let (fx, fy) = if clamp { (fx.clamp(0.0, self.w as f32 - 1.0), fy.clamp(0.0, self.h as f32 - 1.0)) } else { (fx, fy) };
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let (x0, y0) = (x0 as i64, y0 as i64);
        let mut out = [0.0f32; 4];
        for (dx, dy, w) in [(0, 0, (1.0 - tx) * (1.0 - ty)), (1, 0, tx * (1.0 - ty)), (0, 1, (1.0 - tx) * ty), (1, 1, tx * ty)] {
            let p = self.at(x0 + dx, y0 + dy);
            out[0] += p[0] * p[3] * w;
            out[1] += p[1] * p[3] * w;
            out[2] += p[2] * p[3] * w;
            out[3] += p[3] * w;
        }
        out
    }
}

enum Slot {
    Pending,
    Ready(Arc<Pic>),
    /// The shell had nothing better than a generic icon.
    Missing,
}

type Queue = Arc<(Mutex<Vec<PathBuf>>, Condvar)>;

pub struct Thumbs {
    cache: HashMap<PathBuf, Slot>,
    /// Which file each item is drawn from (its icon pack's picture, or itself), until the icon
    /// settings change.
    mapped: HashMap<PathBuf, PathBuf>,
    mapped_generation: u64,
    queue: Queue,
    rx: Receiver<(PathBuf, Option<Pic>)>,
}

impl Thumbs {
    /// Starts the workers; `wake` runs (on a worker) whenever a picture is ready, or the icon
    /// pack changed.
    pub fn new(wake: impl Fn() + Send + Sync + Clone + 'static) -> Self {
        let queue: Queue = Arc::new((Mutex::new(Vec::new()), Condvar::new()));
        let (tx, rx) = channel();
        shellman_core::icon_pack::on_change(wake.clone());
        for _ in 0..WORKERS {
            let (queue, tx, wake) = (queue.clone(), tx.clone(), wake.clone());
            std::thread::spawn(move || worker(queue, tx, wake));
        }
        Self { cache: HashMap::new(), mapped: HashMap::new(), mapped_generation: 0, queue, rx }
    }

    /// The large picture for `path` if it is ready; otherwise asks for it, once.
    pub fn get(&mut self, path: &Path) -> Option<Arc<Pic>> {
        let generation = shellman_core::icon_pack::generation();
        if generation != self.mapped_generation || self.mapped.len() > 8000 {
            self.mapped.clear();
            self.mapped_generation = generation;
        }
        let source = match self.mapped.get(path) {
            Some(found) => found.clone(),
            None => {
                let source = shellman_core::icon_pack::resolve_path(path, None).unwrap_or_else(|| path.to_path_buf());
                self.mapped.insert(path.to_path_buf(), source.clone());
                source
            }
        };
        if !self.cache.contains_key(&source) {
            if self.cache.len() >= MAX_CACHED {
                self.cache.retain(|_, s| matches!(s, Slot::Pending));
            }
            self.cache.insert(source.clone(), Slot::Pending);
            let (lock, cv) = &*self.queue;
            lock.lock().unwrap_or_else(|e| e.into_inner()).push(source.clone());
            cv.notify_one();
        }
        match self.cache.get(&source) {
            Some(Slot::Ready(p)) => Some(p.clone()),
            _ => None,
        }
    }

    /// Takes in finished pictures. True if any arrived (or turned out to be missing).
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok((path, pic)) = self.rx.try_recv() {
            any = true;
            let slot = match pic {
                Some(p) => Slot::Ready(Arc::new(p)),
                None => Slot::Missing,
            };
            self.cache.insert(path, slot);
        }
        any
    }
}

fn serial() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::Relaxed)
}

fn worker(queue: Queue, tx: Sender<(PathBuf, Option<Pic>)>, wake: impl Fn()) {
    // Shell thumbnail providers expect a single-threaded apartment.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    loop {
        let path = {
            let (lock, cv) = &*queue;
            let mut q = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if let Some(p) = q.pop() {
                    break p;
                }
                q = cv.wait(q).unwrap_or_else(|e| e.into_inner());
            }
        };
        let pic = shellman_core::thumbs::extract_path_rgba(&path, shellman_core::thumbs::LARGE_PX, false).map(|(w, h, rgba)| Pic { w, h, rgba, serial: serial() });
        if tx.send((path, pic)).is_err() {
            return;
        }
        wake();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_blends_neighbours_and_fades_past_the_edge() {
        let pic = Pic { w: 2, h: 1, rgba: vec![255, 0, 0, 255, 0, 0, 255, 255], serial: 1 };
        let mid = pic.sample(0.5, 0.5, true);
        assert!((mid[0] - 0.5).abs() < 1e-4 && (mid[2] - 0.5).abs() < 1e-4 && (mid[3] - 1.0).abs() < 1e-4);
        let left = pic.sample(0.25, 0.5, true);
        assert!((left[0] - 1.0).abs() < 1e-4);
        // Past the left edge, unclamped: half of it is outside.
        let out = pic.sample(0.0, 0.5, false);
        assert!(out[3] < 0.6 && out[3] > 0.4);
    }
}
