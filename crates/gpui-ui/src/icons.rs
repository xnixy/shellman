//! Shared asynchronous shell thumbnail and app icon cache for GPUI windows.

use gpui::{Image, ImageFormat};
pub use shellman_icons::Kind;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

const WORKERS: usize = 2;
const MAX_CACHED: usize = 4000;
/// The size shellman's own icons are drawn at unless a caller asks for one.
const SHELLMAN_ICON_PX: u32 = 64;
/// Sizes asked for are rounded up to a step of this, so a cache holds a few sizes, not every one.
const SHELLMAN_ICON_STEP: u32 = 32;
const SHELLMAN_ICON_MAX: u32 = 256;

/// The size shellman's own icons are drawn at for a box `px` device pixels across: rounded up to
/// a step of 32, from 32 to 256.
pub fn shellman_icon_px(px: f32) -> u32 {
    let px = px.max(1.0).ceil() as u32;
    px.div_ceil(SHELLMAN_ICON_STEP).saturating_mul(SHELLMAN_ICON_STEP).clamp(SHELLMAN_ICON_STEP, SHELLMAN_ICON_MAX)
}

enum Slot {
    Pending,
    Ready(Arc<Image>),
    Missing,
}

type Key = (PathBuf, bool);
type Queue = Arc<(Mutex<Vec<Key>>, Condvar)>;

/// Background COM-STA icon and shell thumbnail cache emitting `Arc<gpui::Image>`.
pub struct GpuiIcons {
    cache: HashMap<Key, Slot>,
    mapped: HashMap<PathBuf, PathBuf>,
    /// [`GpuiIcons::pack_tile`]'s answers, by program, id and name; cleared with `mapped`.
    tiles: HashMap<(Option<PathBuf>, String, String), Option<PathBuf>>,
    mapped_generation: u64,
    shellman_accent: [u8; 3],
    shellman_cache: HashMap<(Kind, u32), Arc<Image>>,
    queue: Queue,
    rx: Receiver<(Key, Option<Arc<Image>>)>,
}

impl Default for GpuiIcons {
    fn default() -> Self {
        Self::new()
    }
}

impl GpuiIcons {
    pub fn new() -> Self {
        Self::start(None)
    }

    /// A cache that calls `wake` (from a worker thread) whenever an icon is ready, so a view can
    /// redraw then and call [`GpuiIcons::poll`] instead of polling on a timer. A
    /// [`crate::wake::Waker`]'s `as_fn` fits.
    pub fn with_waker(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::start(Some(Arc::new(wake)))
    }

    fn start(wake: Option<Wake>) -> Self {
        let queue: Queue = Arc::new((Mutex::new(Vec::new()), Condvar::new()));
        let (tx, rx) = channel();
        for _ in 0..WORKERS {
            let queue = queue.clone();
            let tx = tx.clone();
            let wake = wake.clone();
            std::thread::spawn(move || worker(queue, tx, wake));
        }
        Self {
            cache: HashMap::new(),
            mapped: HashMap::new(),
            tiles: HashMap::new(),
            mapped_generation: 0,
            shellman_accent: [0, 0, 0],
            shellman_cache: HashMap::new(),
            queue,
            rx,
        }
    }

    /// Drains finished icon loads. Returns `true` if any image became ready.
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok((key, img)) = self.rx.try_recv() {
            any = true;
            let slot = match img {
                Some(image) => Slot::Ready(image),
                None => Slot::Missing,
            };
            self.cache.insert(key, slot);
        }
        any
    }

    /// Returns a file's thumbnail or icon, queueing an async read if not yet cached.
    pub fn get(&mut self, path: &Path, large: bool) -> Option<Arc<Image>> {
        self.sync_generation();
        let source = match self.mapped.get(path) {
            Some(found) => found.clone(),
            None => {
                let resolved = shellman_core::icon_pack::resolve_path(path, None).unwrap_or_else(|| path.to_path_buf());
                self.mapped.insert(path.to_path_buf(), resolved.clone());
                resolved
            }
        };
        self.fetch(source, large)
    }

    /// The icon pack's tile for an app known by its program, id and name, or None when the pack
    /// has none. For an icon whose own file names nothing a pack knows (a browser profile's
    /// picture), so the app still gets its tile. Answers are kept until the pack changes.
    pub fn pack_tile(&mut self, exe: Option<&Path>, id: &str, name: &str, large: bool) -> Option<Arc<Image>> {
        self.sync_generation();
        let key = (exe.map(Path::to_path_buf), id.to_owned(), name.to_owned());
        let tile = match self.tiles.get(&key) {
            Some(found) => found.clone(),
            None => {
                let found = shellman_core::icon_pack::resolve_app(exe, id, name);
                self.tiles.insert(key, found.clone());
                found
            }
        }?;
        self.fetch(tile, large)
    }

    /// Forgets pack lookups once the pack changed (or they grew past bounds).
    fn sync_generation(&mut self) {
        let generation = shellman_core::icon_pack::generation();
        if generation != self.mapped_generation || self.mapped.len() > 8000 || self.tiles.len() > 8000 {
            self.mapped.clear();
            self.tiles.clear();
            self.mapped_generation = generation;
        }
    }

    /// Returns an app icon resolved by optional path, AUMID/id, and display name, using shellman's
    /// accent icon when the exe belongs to shellman and is not overridden by an icon pack.
    pub fn get_app(
        &mut self,
        path: Option<&Path>,
        id: &str,
        name: &str,
        large: bool,
        accent: [u8; 3],
    ) -> Option<Arc<Image>> {
        if let Some(p) = path {
            if let Some(kind) = kind_for_exe(p) {
                if let Some(pack_img) = shellman_core::icon_pack::resolve_path(p, None) {
                    return self.fetch(pack_img, large);
                }
                return Some(self.shellman_image(kind, accent, SHELLMAN_ICON_PX));
            }
        }
        let source = shellman_core::icon_pack::resolve_app(path, id, name).or_else(|| path.map(Path::to_path_buf))?;
        self.fetch(source, large)
    }

    /// Returns the icon for an executable or shortcut path: an icon pack's, shellman's own (for
    /// its apps, in `accent`), or the shell's.
    pub fn get_exe(&mut self, path: &Path, large: bool, accent: [u8; 3]) -> Option<Arc<Image>> {
        self.get_exe_px(path, large, accent, SHELLMAN_ICON_PX as f32)
    }

    /// [`GpuiIcons::get_exe`] for a box `px` device pixels across: shellman's own icons are drawn
    /// at that size (see [`shellman_icon_px`]), so they stay crisp at a large scale. Other icons
    /// come as the shell gives them (up to 256 px).
    pub fn get_exe_px(&mut self, path: &Path, large: bool, accent: [u8; 3], px: f32) -> Option<Arc<Image>> {
        if let Some(kind) = kind_for_exe(path) {
            return match shellman_core::icon_pack::resolve_path(path, None) {
                Some(pack_img) => self.fetch(pack_img, large),
                None => Some(self.shellman_image(kind, accent, shellman_icon_px(px))),
            };
        }
        self.get(path, large)
    }

    /// Shellman's own icon `kind` in `accent`, drawn for a box `px` device pixels across (see
    /// [`shellman_icon_px`]).
    pub fn shellman_icon(&mut self, kind: Kind, accent: [u8; 3], px: f32) -> Arc<Image> {
        self.shellman_image(kind, accent, shellman_icon_px(px))
    }

    /// Drops queued requests that are no longer needed (e.g., on folder navigation).
    pub fn cancel_pending(&mut self) {
        let (lock, _) = &*self.queue;
        let dropped: Vec<Key> = std::mem::take(&mut *lock.lock().unwrap());
        for key in dropped {
            if matches!(self.cache.get(&key), Some(Slot::Pending)) {
                self.cache.remove(&key);
            }
        }
    }

    /// Invalidates cached images belonging to `dir`.
    pub fn invalidate_dir(&mut self, dir: &Path) {
        self.cache.retain(|(p, _), s| matches!(s, Slot::Pending) || p.parent() != Some(dir));
    }

    fn shellman_image(&mut self, kind: Kind, accent: [u8; 3], px: u32) -> Arc<Image> {
        if self.shellman_accent != accent {
            self.shellman_cache.clear();
            self.shellman_accent = accent;
        }
        self.shellman_cache
            .entry((kind, px))
            .or_insert_with(|| {
                let rgba = shellman_icons::render(kind, px, accent);
                encode_png(px, px, &rgba)
                    .map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
                    .expect("valid png icon")
            })
            .clone()
    }

    fn fetch(&mut self, source: PathBuf, large: bool) -> Option<Arc<Image>> {
        let key = (source, large);
        if !self.cache.contains_key(&key) {
            if self.cache.len() >= MAX_CACHED {
                self.cache.retain(|_, s| matches!(s, Slot::Pending));
            }
            self.cache.insert(key.clone(), Slot::Pending);
            let (lock, cv) = &*self.queue;
            lock.lock().unwrap().push(key.clone());
            cv.notify_one();
        }
        match self.cache.get(&key) {
            Some(Slot::Ready(img)) => Some(img.clone()),
            _ => None,
        }
    }
}

/// Identifies which shellman built-in icon matches an exe path.
pub fn kind_for_exe(path: &Path) -> Option<Kind> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    match name.strip_prefix("shellman-")?.strip_suffix(".exe")? {
        "" => None,
        "files" => Some(Kind::Files),
        "settings" => Some(Kind::Settings),
        "tasks" => Some(Kind::Tasks),
        "terminal" => Some(Kind::Terminal),
        "installer" => Some(Kind::Installer),
        "launcher" => Some(Kind::Launcher),
        "control" => Some(Kind::Control),
        "photos" => Some(Kind::Photos),
        "update" | "updater" => Some(Kind::Updater),
        "snip" => Some(Kind::Snip),
        "notepad" => Some(Kind::Notepad),
        _ => Some(Kind::Shellman),
    }
}

/// Called from a worker thread when an icon is ready.
pub type Wake = Arc<dyn Fn() + Send + Sync>;

fn worker(queue: Queue, tx: Sender<(Key, Option<Arc<Image>>)>, wake: Option<Wake>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    loop {
        let key = {
            let (lock, cv) = &*queue;
            let mut q = lock.lock().unwrap();
            loop {
                if let Some(p) = q.pop() {
                    break p;
                }
                q = cv.wait(q).unwrap();
            }
        };
        let encoded = shellman_core::thumbs::extract_path_rgba(&key.0, shellman_core::thumbs::JUMBO_PX, true)
            .and_then(|(w, h, rgba)| image_from_rgba(w, h, &rgba));
        let sent = tx.send((key, encoded));
        if let Some(wake) = &wake {
            wake();
        }
        if sent.is_err() {
            break;
        }
    }
}

/// Encodes straight RGBA bytes (`w` x `h`) into an `Arc<gpui::Image>`.
pub fn image_from_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Arc<Image>> {
    encode_png(w, h, rgba).map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes)))
}

fn encode_png(w: u32, h: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if w == 0 || h == 0 || rgba.len() != (w * h * 4) as usize {
        return None;
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(rgba).ok()?;
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shellman_icons_come_in_steps_of_32_up_to_256() {
        assert_eq!(shellman_icon_px(0.0), 32);
        assert_eq!(shellman_icon_px(32.0), 32);
        assert_eq!(shellman_icon_px(33.0), 64);
        assert_eq!(shellman_icon_px(120.0), 128);
        assert_eq!(shellman_icon_px(1000.0), 256);
    }
}
