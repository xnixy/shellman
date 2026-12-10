//! What the info panel and the library know about a photo: its file's size and date, when it was
//! taken and with what. A JPEG's own EXIF is read directly (quick); any other picture is asked
//! about through Windows' property system, which knows HEIC, PNG, TIFF and the rest.

use crate::exif::{self, Stamp};
use crate::group::stamp_from_filetime;
use std::path::Path;
use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::Storage::EnhancedStorage::{PKEY_Photo_CameraManufacturer, PKEY_Photo_CameraModel, PKEY_Photo_DateTaken};
use windows::Win32::Storage::FileSystem::FileTimeToLocalFileTime;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{IShellItem2, SHCreateItemFromParsingName};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Meta {
    pub bytes: u64,
    /// When it was taken, if the file says.
    pub taken: Option<Stamp>,
    /// When the file was last changed, local time.
    pub modified: Stamp,
    pub camera: Option<String>,
}

impl Meta {
    /// The date the library files it under: when it was taken, else when it was last changed.
    pub fn date(&self) -> Stamp {
        self.taken.unwrap_or(self.modified)
    }
}

fn is_jpeg(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["jpg", "jpeg", "jpe", "jfif"].iter().any(|x| x.eq_ignore_ascii_case(e)))
}

/// A file time as a local date.
pub fn local_stamp(ft: FILETIME) -> Stamp {
    let mut local = FILETIME::default();
    let ft = if unsafe { FileTimeToLocalFileTime(&ft, &mut local) }.is_ok() { local } else { ft };
    stamp_from_filetime(((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64, 0)
}

fn modified(path: &Path) -> (u64, Stamp) {
    use std::os::windows::fs::MetadataExt;
    match std::fs::metadata(path) {
        Ok(m) => {
            let t = m.last_write_time();
            (m.len(), local_stamp(FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 }))
        }
        Err(_) => (0, Stamp::default()),
    }
}

/// Reads what is known about `path`. Calls the shell for anything but a JPEG.
pub fn read(path: &Path) -> Meta {
    crate::com::ensure();
    let (bytes, modified) = modified(path);
    let mut meta = Meta { bytes, modified, ..Meta::default() };
    if is_jpeg(path) {
        if let Some(e) = exif::read_file(path) {
            meta.taken = e.taken;
            meta.camera = e.camera();
            return meta;
        }
    }
    if let Some((taken, camera)) = shell_props(path) {
        meta.taken = taken;
        meta.camera = camera;
    }
    meta
}

/// The date taken and the camera, from the shell's property handlers.
fn shell_props(path: &Path) -> Option<(Option<Stamp>, Option<String>)> {
    unsafe {
        let item: IShellItem2 = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let taken = item.GetFileTime(&PKEY_Photo_DateTaken).ok().filter(|t| t.dwHighDateTime != 0).map(local_stamp);
        let text = |key| -> Option<String> {
            let raw: PWSTR = item.GetString(key).ok()?;
            let s = raw.to_string().ok();
            CoTaskMemFree(Some(raw.0.cast()));
            s
        };
        let make = text(&PKEY_Photo_CameraManufacturer);
        let model = text(&PKEY_Photo_CameraModel);
        Some((taken, exif::camera_name(make.as_deref(), model.as_deref())))
    }
}

/// "3.2 MB".
pub fn size_label(bytes: u64) -> String {
    shellman_core::fsops::format_size(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_jpeg_is_filed_by_its_exif_date_and_others_by_their_file_date() {
        let dir = std::env::temp_dir().join(format!("shellman-photos-meta-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let jpg = dir.join("a.jpg");
        let tiff = crate::exif::tests::tiff(true, "2019:03:02 10:11:12", 1);
        std::fs::write(&jpg, crate::exif::tests::jpeg(&tiff)).unwrap();
        let m = read(&jpg);
        assert_eq!(m.date(), Stamp { year: 2019, month: 3, day: 2, hour: 10, minute: 11, second: 12 });
        assert_eq!(m.camera.as_deref(), Some("Canon EOS R6"));
        assert!(m.bytes > 0);

        let other = dir.join("b.jpg");
        std::fs::write(&other, b"not a picture").unwrap();
        let m = read(&other);
        assert_eq!(m.taken, None);
        assert!(m.date().year >= 2024, "{:?}", m.date());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
