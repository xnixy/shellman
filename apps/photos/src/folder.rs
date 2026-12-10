//! The pictures in a folder, in the order Files and Explorer show them (by name, with numbers
//! compared as numbers), and stepping through them with the arrow keys.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

/// The file types Photos opens. HEIC, HEIF and AVIF need Windows' codecs for them (the HEIF and
/// AV1 extensions); without those a file is listed but shows a message instead of the picture.
pub const EXTENSIONS: [&str; 16] = [
    "jpg", "jpeg", "jpe", "jfif", "png", "gif", "webp", "bmp", "dib", "ico", "heic", "heif", "avif", "tif", "tiff",
    "jxr",
];

/// Whether `path` names a picture Photos opens, by its extension.
pub fn is_picture(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// Compares two names the way Files and Explorer do: ignoring case, and with each run of digits
/// compared as a number, so `IMG_2` comes before `IMG_10`. Names equal but for case or leading
/// zeros fall back to plain order, so the order is total.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    shellman_core::fsops::natural_cmp(&a.to_lowercase(), &b.to_lowercase()).then_with(|| a.cmp(b))
}

/// Sorts `paths` by file name, as [`natural_cmp`] orders them.
pub fn sort(paths: &mut [PathBuf]) {
    let name = |p: &PathBuf| p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    paths.sort_by(|a, b| natural_cmp(&name(a), &name(b)));
}

/// The pictures in `dir` (not in its subfolders), sorted. Hidden and system files are left out,
/// as Files leaves them out by default.
pub fn pictures_in(dir: &Path) -> Vec<PathBuf> {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
    let Ok(read) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = read
        .filter_map(Result::ok)
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.file_attributes() & HIDDEN_OR_SYSTEM == 0))
        .map(|e| e.path())
        .filter(|p| is_picture(p))
        .collect();
    sort(&mut out);
    out
}

/// The pictures beside the one shown, and which one that is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Siblings {
    pub items: Vec<PathBuf>,
    pub at: usize,
}

impl Siblings {
    /// `items` with `current` shown. A picture not among them (a file the listing left out, or
    /// one of a type it does not know) is put in its place in the order, so stepping still works.
    pub fn new(mut items: Vec<PathBuf>, current: &Path) -> Self {
        let same = |p: &PathBuf| p.as_os_str().eq_ignore_ascii_case(current.as_os_str());
        let at = match items.iter().position(same) {
            Some(i) => i,
            None => {
                items.push(current.to_path_buf());
                sort(&mut items);
                items.iter().position(same).unwrap_or(0)
            }
        };
        Self { items, at }
    }

    pub fn current(&self) -> Option<&Path> {
        self.items.get(self.at).map(PathBuf::as_path)
    }

    /// Moves `by` places (negative for back), wrapping round at either end. False when there is
    /// nothing else to go to.
    pub fn step(&mut self, by: isize) -> bool {
        let n = self.items.len() as isize;
        if n < 2 {
            return false;
        }
        self.at = (self.at as isize + by).rem_euclid(n) as usize;
        true
    }

    /// Goes to the first (`last` false) or the last picture.
    pub fn jump(&mut self, last: bool) -> bool {
        let to = if last { self.items.len().saturating_sub(1) } else { 0 };
        let moved = to != self.at;
        self.at = to;
        moved && !self.items.is_empty()
    }

    /// Takes the current picture out of the list (it was deleted) and shows the one after it, or
    /// the one before when it was the last. False when none is left.
    pub fn remove_current(&mut self) -> bool {
        if self.at < self.items.len() {
            self.items.remove(self.at);
        }
        if self.items.is_empty() {
            self.at = 0;
            return false;
        }
        self.at = self.at.min(self.items.len() - 1);
        true
    }

    /// "3 of 12", for the title bar.
    pub fn position_label(&self) -> String {
        if self.items.is_empty() {
            return String::new();
        }
        format!("{} of {}", self.at + 1, self.items.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(paths: &[PathBuf]) -> Vec<String> {
        paths.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn numbers_sort_as_numbers_and_case_is_ignored() {
        let mut v: Vec<PathBuf> =
            ["IMG_10.jpg", "img_2.JPG", "IMG_1.jpg", "b.png", "A.png", "IMG_9.jpg"].map(PathBuf::from).to_vec();
        sort(&mut v);
        assert_eq!(names(&v), ["A.png", "b.png", "IMG_1.jpg", "img_2.JPG", "IMG_9.jpg", "IMG_10.jpg"]);
        assert_ne!(natural_cmp("IMG_002", "IMG_2"), Ordering::Equal);
        assert_eq!(natural_cmp("x", "x1"), Ordering::Less);
        assert_eq!(natural_cmp("2024-01-05", "2024-1-6"), Ordering::Less);
        assert_eq!(natural_cmp("a", "A"), "a".cmp("A"));
    }

    #[test]
    fn only_pictures_are_taken() {
        for yes in ["a.JPG", "b.jpeg", "c.png", "d.gif", "e.webp", "f.heic", "g.avif", "h.bmp", "i.ico", "j.tif"] {
            assert!(is_picture(Path::new(yes)), "{yes}");
        }
        for no in ["a.txt", "b", "c.jpg.lnk", "d.mp4", ".png.bak"] {
            assert!(!is_picture(Path::new(no)), "{no}");
        }
    }

    #[test]
    fn the_folder_is_listed_in_order_without_other_files() {
        let dir = std::env::temp_dir().join(format!("shellman-photos-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub.jpg")).unwrap();
        for f in ["p10.jpg", "p9.png", "notes.txt", "p1.gif"] {
            std::fs::write(dir.join(f), b"x").unwrap();
        }
        assert_eq!(names(&pictures_in(&dir)), ["p1.gif", "p9.png", "p10.jpg"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stepping_wraps_round_both_ways() {
        let items: Vec<PathBuf> = ["a.jpg", "b.jpg", "c.jpg"].map(PathBuf::from).to_vec();
        let mut s = Siblings::new(items, Path::new("b.jpg"));
        assert_eq!(s.at, 1);
        assert_eq!(s.position_label(), "2 of 3");
        assert!(s.step(1));
        assert_eq!(s.current(), Some(Path::new("c.jpg")));
        assert!(s.step(1));
        assert_eq!(s.current(), Some(Path::new("a.jpg")));
        assert!(s.step(-1));
        assert_eq!(s.current(), Some(Path::new("c.jpg")));
        assert!(s.jump(false));
        assert_eq!(s.at, 0);
        assert!(!s.jump(false));
        let mut one = Siblings::new(vec![PathBuf::from("a.jpg")], Path::new("a.jpg"));
        assert!(!one.step(1));
    }

    #[test]
    fn a_picture_not_listed_is_put_in_its_place() {
        let items: Vec<PathBuf> = ["a.jpg", "c.jpg"].map(PathBuf::from).to_vec();
        let s = Siblings::new(items, Path::new("b.raw"));
        assert_eq!(names(&s.items), ["a.jpg", "b.raw", "c.jpg"]);
        assert_eq!(s.at, 1);
        let s = Siblings::new(vec![PathBuf::from(r"C:\P\A.JPG")], Path::new(r"c:\p\a.jpg"));
        assert_eq!(s.items.len(), 1);
    }

    #[test]
    fn deleting_shows_the_next_then_the_previous() {
        let items: Vec<PathBuf> = ["a.jpg", "b.jpg", "c.jpg"].map(PathBuf::from).to_vec();
        let mut s = Siblings::new(items, Path::new("b.jpg"));
        assert!(s.remove_current());
        assert_eq!(s.current(), Some(Path::new("c.jpg")));
        assert!(s.remove_current());
        assert_eq!(s.current(), Some(Path::new("a.jpg")));
        assert!(!s.remove_current());
        assert_eq!(s.current(), None);
        assert_eq!(s.position_label(), "");
    }
}
