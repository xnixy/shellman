//! What the viewer does to a picture beyond showing it: to the Recycle Bin, onto the clipboard,
//! into Files, onto the desktop; and asking for a folder to add to the library. Each may block
//! (Windows' own dialogs and progress), so each runs on a thread of its own and says how it went
//! through a channel.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

/// What finished, for the view to act on (or to say why it did not).
pub enum Done {
    /// Gone to the Recycle Bin (or not, when the user said no).
    Deleted { path: PathBuf, ok: Result<bool, String> },
    Copied(Result<(), String>),
    Wallpaper(Result<(), String>),
    FolderPicked(Option<PathBuf>),
}

/// Moves `path` to the Recycle Bin. Windows asks first only when it cannot go there.
pub fn delete(hwnd: isize, path: PathBuf, tx: Sender<Done>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        // The Recycle Bin is the shell's: its thread wants an apartment, as Files' do.
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        }
        let ok = shellman_core::fsops::shell_op(hwnd, shellman_core::fsops::Op::Recycle, std::slice::from_ref(&path), None)
            .map(|done| done && !path.exists());
        let _ = tx.send(Done::Deleted { path, ok });
        wake();
    });
}

/// Puts the file on the clipboard, as Files' Copy does, so it pastes into a folder, a chat or a
/// document.
pub fn copy(path: PathBuf, tx: Sender<Done>, wake: impl Fn() + Send + 'static) {
    std::thread::spawn(move || {
        let _ = tx.send(Done::Copied(shellman_core::transfer::clip::put(vec![path], false)));
        wake();
    });
}

/// Opens Files on the picture's folder with the picture selected.
pub fn show_in_files(path: &Path) -> bool {
    let arg = path.to_string_lossy();
    shellman_core::sibling::start_with("files", &["--select", &arg])
}

/// Makes the picture the desktop wallpaper (every monitor). The desktop follows the change.
pub fn set_wallpaper(path: PathBuf, tx: Sender<Done>, wake: impl Fn() + Send + 'static) {
    use windows::Win32::UI::WindowsAndMessaging::{
        SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER,
    };
    std::thread::spawn(move || {
        let mut wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let r = unsafe {
            SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(wide.as_mut_ptr().cast()), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE)
        };
        let _ = tx.send(Done::Wallpaper(r.map_err(|e| e.message())));
        wake();
    });
}

/// Asks for a folder with Windows' folder dialog (which is shellman Files when its picker is
/// installed).
pub fn pick_folder(hwnd: isize, tx: Sender<Done>, wake: impl Fn() + Send + 'static) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    std::thread::spawn(move || {
        let picked = unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            (|| -> Option<PathBuf> {
                let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
                let options = dialog.GetOptions().ok()?;
                dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
                let _ = dialog.SetTitle(windows::core::w!("Add a folder to Photos"));
                dialog.Show(Some(HWND(hwnd as *mut _))).ok()?;
                let item = dialog.GetResult().ok()?;
                let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
                let path = raw.to_string().ok().map(PathBuf::from);
                CoTaskMemFree(Some(raw.0.cast()));
                path
            })()
        };
        let _ = tx.send(Done::FolderPicked(picked));
        wake();
    });
}
