//! Save as: asking shellman's own picker (`shellman-files --pick`) where to save, on a thread of
//! its own, so the editor keeps drawing while the picker is open.

use shellman_core::settings::snip::Format;
use shellman_pick::{exit, FileType, Mode, Request};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The types offered, PNG first or JPEG first as `format` says.
pub fn types(format: Format) -> (Vec<FileType>, usize) {
    let types = vec![FileType::parse("PNG image", "*.png"), FileType::parse("JPEG image", "*.jpg;*.jpeg")];
    (types, if format == Format::Jpeg { 1 } else { 0 })
}

/// A chosen name with the extension of the type chosen, when it has none of its own.
pub fn with_extension(path: PathBuf, type_index: usize) -> PathBuf {
    let known = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| ["png", "jpg", "jpeg"].contains(&e.to_ascii_lowercase().as_str()));
    if known {
        path
    } else {
        let ext = if type_index == 1 { "jpg" } else { "png" };
        let mut s = path.into_os_string();
        s.push(".");
        s.push(ext);
        PathBuf::from(s)
    }
}

/// Asks where to save, waiting for the answer (so: never on the UI thread). `Ok(None)` when the
/// user cancelled.
pub fn ask(folder: Option<&Path>, name: &str, format: Format, owner: isize) -> Result<Option<PathBuf>, String> {
    let exe = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|d| d.join("shellman-files.exe")))
        .filter(|p| p.exists())
        .ok_or("shellman-files.exe was not found next to the snipping tool.")?;
    let request = shellman_pick::new_request_path(&std::env::temp_dir(), std::process::id(), nonce());
    let response = shellman_pick::response_path(&request);
    let _ = std::fs::remove_file(&response);
    let (types, type_index) = types(format);
    let req = Request {
        mode: Mode::Save,
        title: "Save the snip".into(),
        folder: folder.map(Path::to_path_buf),
        file_name: name.into(),
        types,
        type_index,
        default_ext: if type_index == 1 { "jpg".into() } else { "png".into() },
        overwrite_prompt: true,
        owner: owner as i64,
        client: "shellman-snip.exe".into(),
        host_pid: std::process::id(),
        ..Default::default()
    };
    shellman_pick::write_json(&request, &req).map_err(|e| format!("Could not ask where to save: {e}"))?;
    let status = Command::new(exe)
        .arg("--pick")
        .arg(&request)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("Could not start the file picker: {e}"));
    let chosen = match status {
        Ok(s) if s.code() == Some(exit::OK) => shellman_pick::read_response(&response)
            .filter(|r| r.ok)
            .and_then(|r| r.paths.into_iter().next().map(|p| with_extension(p, r.type_index))),
        Ok(_) => None,
        Err(e) => {
            let _ = std::fs::remove_file(&request);
            return Err(e);
        }
    };
    let _ = std::fs::remove_file(&request);
    let _ = std::fs::remove_file(&response);
    Ok(chosen)
}

fn nonce() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(1);
    N.fetch_add(1, Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_without_an_extension_takes_the_chosen_types() {
        assert_eq!(with_extension(PathBuf::from(r"C:\s\a"), 0), PathBuf::from(r"C:\s\a.png"));
        assert_eq!(with_extension(PathBuf::from(r"C:\s\a"), 1), PathBuf::from(r"C:\s\a.jpg"));
        assert_eq!(with_extension(PathBuf::from(r"C:\s\a.JPEG"), 0), PathBuf::from(r"C:\s\a.JPEG"));
        // A dot in the name is not an extension of ours.
        assert_eq!(with_extension(PathBuf::from(r"C:\s\v1.2"), 0), PathBuf::from(r"C:\s\v1.2.png"));
        assert_eq!(types(Format::Jpeg).1, 1);
        assert_eq!(types(Format::Png).1, 0);
    }
}
