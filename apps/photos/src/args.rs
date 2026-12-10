//! What the command line asks Photos to open: a picture (Photos as the app for a file type, or
//! "Open with"), a folder's pictures, or the library.

use std::ffi::OsString;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Start {
    /// The library: Pictures and the folders added to it.
    Library,
    /// This picture, with the others in its folder either side.
    Picture(PathBuf),
    /// The first picture in this folder.
    Folder(PathBuf),
}

/// Reads the arguments after the program name. The first that names a file or folder counts;
/// flags and anything that does not exist are passed over, so a stray argument never keeps the
/// window from opening. A file is taken whatever its type: WIC may know types Photos does not
/// list.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Start {
    for arg in args {
        if arg.to_string_lossy().starts_with("--") {
            continue;
        }
        let path = PathBuf::from(&arg);
        let path = std::path::absolute(&path).unwrap_or(path);
        if path.is_file() {
            return Start::Picture(path);
        }
        if path.is_dir() {
            return Start::Folder(path);
        }
    }
    Start::Library
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_a_folder_or_the_library() {
        let dir = std::env::temp_dir().join(format!("shellman-photos-args-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pic = dir.join("a.jpg");
        std::fs::write(&pic, b"x").unwrap();
        let os = |v: &[&std::path::Path]| v.iter().map(|p| p.as_os_str().to_owned()).collect::<Vec<_>>();
        assert_eq!(parse(os(&[&pic])), Start::Picture(pic.clone()));
        assert_eq!(parse(os(&[std::path::Path::new("--x"), &dir])), Start::Folder(dir.clone()));
        assert_eq!(parse(os(&[&dir.join("missing.jpg")])), Start::Library);
        assert_eq!(parse(Vec::<OsString>::new()), Start::Library);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
