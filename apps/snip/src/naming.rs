//! What a saved snip is called and where it goes: `Screenshot 2026-12-10 142305.png` in
//! Windows' Screenshots folder (`Pictures\Screenshots`), the name Windows' own tools give, with
//! ` (2)`, ` (3)` ... added when a snip of the same second is there already.

use std::path::{Path, PathBuf};

/// A local date and time, to the second.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}

impl Stamp {
    /// Now, in local time.
    pub fn now() -> Stamp {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        Stamp { year: t.wYear, month: t.wMonth, day: t.wDay, hour: t.wHour, minute: t.wMinute, second: t.wSecond }
    }
}

/// `Screenshot 2026-12-10 142305.<ext>`.
pub fn file_name(t: Stamp, ext: &str) -> String {
    format!(
        "Screenshot {:04}-{:02}-{:02} {:02}{:02}{:02}.{ext}",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

/// `name` in `dir`, or the first of `name (2)`, `name (3)` ... that `exists` says is free.
pub fn unique(dir: &Path, name: &str, exists: impl Fn(&Path) -> bool) -> PathBuf {
    let first = dir.join(name);
    if !exists(&first) {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) => (s, format!(".{e}")),
        None => (name, String::new()),
    };
    (2..)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !exists(p))
        .expect("some number is free")
}

/// Windows' Screenshots folder (made if it is not there yet), or `Pictures\Screenshots` under the
/// profile when Windows will not say.
pub fn screenshots_folder() -> Option<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Screenshots, SHGetKnownFolderPath, KF_FLAG_CREATE};
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Screenshots, KF_FLAG_CREATE, None) {
            let path = p.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(p.0 as *const _));
            if path.is_some() {
                return path;
            }
        }
    }
    std::env::var_os("USERPROFILE").map(|u| PathBuf::from(u).join("Pictures").join("Screenshots"))
}

/// Where snips are saved: the chosen folder, else Windows' Screenshots folder.
pub fn folder(chosen: Option<&Path>) -> Option<PathBuf> {
    chosen.map(Path::to_path_buf).or_else(screenshots_folder)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const T: Stamp = Stamp { year: 2026, month: 12, day: 3, hour: 9, minute: 5, second: 7 };

    #[test]
    fn names_are_windows_own_kind() {
        assert_eq!(file_name(T, "png"), "Screenshot 2026-12-03 090507.png");
        assert_eq!(file_name(T, "jpg"), "Screenshot 2026-12-03 090507.jpg");
    }

    #[test]
    fn a_taken_name_gets_the_next_free_number() {
        let dir = Path::new(r"C:\shots");
        let taken: HashSet<PathBuf> = [
            dir.join("Screenshot 2026-12-03 090507.png"),
            dir.join("Screenshot 2026-12-03 090507 (2).png"),
        ]
        .into_iter()
        .collect();
        let name = file_name(T, "png");
        assert_eq!(unique(dir, &name, |p| taken.contains(p)), dir.join("Screenshot 2026-12-03 090507 (3).png"));
        assert_eq!(unique(dir, "free.png", |p| taken.contains(p)), dir.join("free.png"));
        assert_eq!(unique(dir, "noext", |p| p.ends_with("noext")), dir.join("noext (2)"));
    }

    #[test]
    fn a_chosen_folder_wins() {
        assert_eq!(folder(Some(Path::new(r"D:\x"))), Some(PathBuf::from(r"D:\x")));
        let default = folder(None).expect("Windows names a Screenshots folder");
        assert!(default.ends_with("Screenshots"), "{default:?}");
    }
}
