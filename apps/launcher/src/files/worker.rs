//! The file index's own thread: it reads the folders when asked to, at background priority,
//! and again when the core folder watcher (watching the whole tree of each) says something
//! changed in one, at most every few seconds per folder. Each new state of the index is
//! published whole, so the window reads it without waiting (`snapshot`).

use super::scan;
use super::{Root, Snapshot};
use shellman_core::watch::Watcher;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A folder that changed is read again no sooner than this after its last reading, so a folder
/// being written to all the time (a download, a build) costs one reading every few seconds.
const AGAIN_AFTER: Duration = Duration::from_secs(3);

enum Msg {
    /// Index these folders (the user's choice, besides the standard ones).
    Folders(Vec<PathBuf>),
    /// The watcher has news.
    Changed,
    /// The window let the index go.
    Stop,
}

pub struct FileIndex {
    shared: Arc<Mutex<Arc<Snapshot>>>,
    tell: Sender<Msg>,
}

impl FileIndex {
    /// Start the thread; it reads the standard folders and `extra` at once. `ready` is called
    /// (from the thread) each time a new state of the index is published.
    pub fn start(extra: Vec<PathBuf>, ready: impl Fn() + Send + 'static) -> Self {
        let shared = Arc::new(Mutex::new(Arc::new(Snapshot::default())));
        let (tell, heard) = channel();
        let _ = tell.send(Msg::Folders(extra));
        let (publish, changed) = (shared.clone(), tell.clone());
        let _ = std::thread::Builder::new().name("file index".into()).spawn(move || run(heard, changed, publish, ready));
        Self { shared, tell }
    }

    /// The index as it is now.
    pub fn snapshot(&self) -> Arc<Snapshot> {
        self.shared.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Index other chosen folders (Settings changed them).
    pub fn set_folders(&self, extra: Vec<PathBuf>) {
        let _ = self.tell.send(Msg::Folders(extra));
    }
}

impl Drop for FileIndex {
    fn drop(&mut self) {
        // The watcher holds a sender too, so the thread is told rather than left waiting.
        let _ = self.tell.send(Msg::Stop);
    }
}

/// One indexed folder's state on the thread.
struct Tracked {
    root: Arc<Root>,
    read_at: Instant,
    dirty: bool,
}

fn run(heard: Receiver<Msg>, changed: Sender<Msg>, publish: Arc<Mutex<Arc<Snapshot>>>, ready: impl Fn()) {
    background();
    let _com = Com::init();
    let watcher = Watcher::notify_tree(move || {
        let _ = changed.send(Msg::Changed);
    });
    let recent_dir = scan::recent_folder();
    let mut roots: Vec<PathBuf> = Vec::new();
    let mut tracked: HashMap<PathBuf, Tracked> = HashMap::new();
    let mut recent_dirty = true;
    let mut recent: (Arc<std::collections::HashSet<String>>, Arc<Root>) = Default::default();
    let mut recent_read_at = long_ago();
    let mut generation = 0;
    loop {
        // Wait for news, or for the next folder that may be read again.
        let due = tracked
            .values()
            .filter(|t| t.dirty)
            .map(|t| t.read_at + AGAIN_AFTER)
            .chain(recent_dirty.then_some(recent_read_at + AGAIN_AFTER))
            .min();
        let msg = match due {
            None => heard.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(at) => heard.recv_timeout(at.saturating_duration_since(Instant::now())),
        };
        match msg {
            Ok(Msg::Folders(extra)) => {
                let mut dirs = scan::standard_folders();
                dirs.extend(extra);
                roots = scan::merge_roots(dirs);
                tracked.retain(|dir, _| roots.contains(dir));
                for dir in &roots {
                    tracked.entry(dir.clone()).or_insert_with(|| Tracked {
                        root: Arc::new(Root::default()),
                        read_at: long_ago(),
                        dirty: true,
                    });
                }
                recent_dirty = true;
                recent_read_at = long_ago();
                let mut watched = roots.clone();
                watched.extend(recent_dir.clone());
                watcher.set_dirs(watched);
            }
            Ok(Msg::Changed) => {
                for dir in watcher.poll() {
                    if Some(&dir) == recent_dir.as_ref() {
                        recent_dirty = true;
                    } else if let Some(t) = tracked.get_mut(&dir) {
                        t.dirty = true;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return,
        }
        // Read what is due, then publish once.
        let now = Instant::now();
        let mut any = false;
        for dir in &roots {
            let Some(t) = tracked.get_mut(dir).filter(|t| t.dirty && now >= t.read_at + AGAIN_AFTER) else { continue };
            let started = Instant::now();
            t.root = Arc::new(scan::scan(dir));
            t.read_at = Instant::now();
            t.dirty = false;
            any = true;
            let n = t.root.entries.len();
            shellman_core::timing::mark_with("file index: folder read", || {
                format!("{} ({n} entries, {} ms)", dir.display(), started.elapsed().as_millis())
            });
        }
        if recent_dirty && now >= recent_read_at + AGAIN_AFTER {
            if let Some(dir) = &recent_dir {
                let (set, root) = scan::recent(dir, &roots);
                recent = (Arc::new(set), Arc::new(root));
            }
            recent_dirty = false;
            recent_read_at = Instant::now();
            any = true;
        }
        if any {
            let mut all: Vec<Arc<Root>> = roots.iter().filter_map(|d| tracked.get(d).map(|t| t.root.clone())).collect();
            all.push(recent.1.clone());
            generation += 1;
            let snapshot = Arc::new(Snapshot { roots: all, recent: recent.0.clone(), generation });
            let n = snapshot.len();
            shellman_core::timing::mark_with("file index: published", || format!("{n} entries"));
            if let Ok(mut s) = publish.lock() {
                *s = snapshot;
            }
            ready();
        }
    }
}

/// A time long enough ago that a folder read then may be read again now.
fn long_ago() -> Instant {
    Instant::now().checked_sub(AGAIN_AFTER).unwrap_or_else(Instant::now)
}

/// Reading folders is the least of the machine's work: background priority, also for the disk.
fn background() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN};
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
    }
}

/// COM on this thread for as long as it runs (resolving recent items' shortcuts).
struct Com(bool);

impl Com {
    fn init() -> Self {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            unsafe { windows::Win32::System::Com::CoUninitialize() };
        }
    }
}
