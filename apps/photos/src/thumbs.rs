//! The library's thumbnails: the shell's previews (the ones Explorer and Files show, which
//! Windows keeps in its thumbnail cache, already turned upright), read on worker threads and kept
//! in memory for the photos seen most recently.
//!
//! Each frame the grid asks for the photos it lays out ([`Thumbs::request`]); only those are
//! fetched, the first on screen first, so scrolling fast never queues thousands of reads.

use gpui::RenderImage;
use image::{Frame, RgbaImage};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};

/// The size asked of the shell: enough for a tile at 150% display scale.
const THUMB_PX: u32 = 256;
const WORKERS: usize = 3;
/// About 120 MB of thumbnails at most.
const MAX_KEPT: usize = 700;

#[derive(Default)]
struct Queue {
    /// Wanted and not yet started, the next one last.
    todo: Vec<PathBuf>,
    /// Being read now.
    busy: HashSet<PathBuf>,
    /// The frame `todo` was asked for in.
    frame: u64,
}

type Shared = Arc<(Mutex<Queue>, Condvar)>;

pub struct Thumbs {
    kept: HashMap<PathBuf, Option<Arc<RenderImage>>>,
    /// Kept paths, the least recently shown first.
    order: VecDeque<PathBuf>,
    shared: Shared,
    rx: Receiver<(PathBuf, Option<Arc<RenderImage>>)>,
    /// Thumbnails let go of, for the window to free from its texture atlas.
    released: Vec<Arc<RenderImage>>,
}

impl Thumbs {
    /// Starts the workers; `wake` is called from them whenever a thumbnail is ready.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let shared: Shared = Arc::new((Mutex::new(Queue::default()), Condvar::new()));
        let (tx, rx) = channel();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        for _ in 0..WORKERS {
            let (shared, tx, wake) = (shared.clone(), tx.clone(), wake.clone());
            std::thread::spawn(move || worker(shared, tx, wake));
        }
        Self { kept: HashMap::new(), order: VecDeque::new(), shared, rx, released: Vec::new() }
    }

    /// Asks for the thumbnail of `path`, laid out in frame `frame`. The first request of a new
    /// frame drops what earlier frames asked for and have not started, so what is read is what
    /// is on screen now, in the order it was laid out.
    pub fn request(&mut self, frame: u64, path: &Path) {
        if self.kept.contains_key(path) {
            return;
        }
        let (lock, cv) = &*self.shared;
        let Ok(mut q) = lock.lock() else { return };
        if q.frame != frame {
            q.frame = frame;
            q.todo.clear();
        }
        if q.busy.contains(path) || q.todo.iter().any(|p| p == path) {
            return;
        }
        q.todo.insert(0, path.to_path_buf());
        cv.notify_one();
    }

    /// The thumbnail of `path` when it has been read; None while it is being read or when the
    /// shell has none. Marks it as recently shown.
    pub fn get(&mut self, path: &Path) -> Option<Arc<RenderImage>> {
        let found = self.kept.get(path)?.clone();
        if let Some(i) = self.order.iter().rposition(|p| p == path) {
            if i + 1 != self.order.len() {
                let p = self.order.remove(i).expect("index is in range");
                self.order.push_back(p);
            }
        }
        found
    }

    /// Takes in the thumbnails read since last time; true when any arrived.
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok((path, image)) = self.rx.try_recv() {
            any = true;
            if self.kept.insert(path.clone(), image).is_none() {
                self.order.push_back(path);
            }
        }
        while self.order.len() > MAX_KEPT {
            if let Some(old) = self.order.pop_front() {
                if let Some(Some(image)) = self.kept.remove(&old) {
                    self.released.push(image);
                }
            }
        }
        any
    }

    /// Forgets `path` (it was deleted or changed).
    pub fn forget(&mut self, path: &Path) {
        if let Some(Some(image)) = self.kept.remove(path) {
            self.released.push(image);
        }
        self.order.retain(|p| p != path);
    }

    /// Thumbnails no longer kept: the window frees them (`Window::drop_image`).
    pub fn take_released(&mut self) -> Vec<Arc<RenderImage>> {
        std::mem::take(&mut self.released)
    }
}

fn worker(shared: Shared, tx: Sender<(PathBuf, Option<Arc<RenderImage>>)>, wake: Arc<dyn Fn() + Send + Sync>) {
    unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
    }
    loop {
        let path = {
            let (lock, cv) = &*shared;
            let Ok(mut q) = lock.lock() else { return };
            loop {
                if let Some(p) = q.todo.pop() {
                    q.busy.insert(p.clone());
                    break p;
                }
                q = match cv.wait(q) {
                    Ok(q) => q,
                    Err(_) => return,
                };
            }
        };
        let image = shellman_core::thumbs::extract_path_rgba(&path, THUMB_PX, false).and_then(|(w, h, rgba)| to_image(w, h, rgba));
        if let Ok(mut q) = shared.0.lock() {
            q.busy.remove(&path);
        }
        if tx.send((path, image)).is_err() {
            return;
        }
        wake();
    }
}

/// Straight RGBA as a GPUI image (which is BGRA).
pub fn to_image(w: u32, h: u32, mut rgba: Vec<u8>) -> Option<Arc<RenderImage>> {
    for px in rgba.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    let buffer = RgbaImage::from_raw(w, h, rgba)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(buffer)])))
}
