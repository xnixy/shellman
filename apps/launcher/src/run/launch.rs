//! Starting what was typed in run mode, as Windows' Run box does, and saying why not when it
//! cannot be: the answer is shown in the panel, never in a dialog. Asks the disk, the registry
//! and the shell, and waits for them (and for the UAC prompt, as administrator): workers only.
//!
//! A line is read (`parse::read`) after its environment variables are expanded. A link goes to
//! the shell as it is, except a `shell:` place that is a folder on disk, which opens in Files. A
//! command is tried each way it can be read, best first, and the first reading whose program is
//! found is started: a path (relative ones from the user's folder, the Run box's working
//! folder), else a name looked up in App Paths, the user's folder, System32, Windows and `PATH`,
//! with `PATHEXT` when it has no extension. A folder opens in Files. When nothing is found the
//! shell is asked anyway, for whatever it knows that this does not.

use super::parse::{self, Typed};
use shellman_core::apps_index::admin;
use std::path::{Path, PathBuf};
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::GetLastError;
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const ERROR_FILE_NOT_FOUND: u32 = 2;
const ERROR_PATH_NOT_FOUND: u32 = 3;
const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_BAD_EXE_FORMAT: u32 = 193;

/// What a reading of the line was found to be.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Found {
    Folder(PathBuf),
    Program(PathBuf, String),
}

/// Run `text` (as typed, before expansion). Ok once something started, or the UAC prompt was
/// declined; Err with what to show in the panel. Blocks: a worker's job.
pub fn run(text: &str, as_admin: bool) -> Result<(), String> {
    let expanded = parse::expand_env(text);
    let Some(typed) = parse::read(&expanded) else { return Ok(()) };
    match typed {
        Typed::Link(link) => open_link(&link, as_admin),
        Typed::Command(readings) => {
            let home = home();
            for (file, args) in &readings {
                if let Some(found) = find(file, args, &home) {
                    return start(found, &home, as_admin).map_err(|code| message(code, file));
                }
            }
            // Not found here: the shell may know it (an App Paths entry of another view, say).
            let mut first = None;
            for (file, args) in readings.iter().rev() {
                match execute(file, args, Some(&home), as_admin) {
                    Ok(()) => return Ok(()),
                    Err(code) => first = Some(code),
                }
            }
            let name = parse::program_name(&expanded);
            Err(message(first.unwrap_or(ERROR_FILE_NOT_FOUND), &name))
        }
    }
}

/// A link: a `shell:` place on disk opens in Files; anything else is the shell's.
fn open_link(link: &str, as_admin: bool) -> Result<(), String> {
    if parse::scheme(link).is_some_and(|s| s.eq_ignore_ascii_case("shell")) {
        if let Some(dir) = shell_folder(link).filter(|d| d.is_dir()) {
            return start(Found::Folder(dir), &home(), as_admin).map_err(|code| message(code, link));
        }
    }
    execute(link, "", None, false).map_err(|code| match code {
        shellman_core::apps_index::admin::ERROR_NO_ASSOCIATION => {
            let scheme = parse::scheme(link).unwrap_or(link);
            format!("No app is set to open \u{201C}{scheme}:\u{201D} links.")
        }
        _ => message(code, link),
    })
}

/// Start what was found. A folder opens in Files (the shell would hand it to Explorer).
fn start(found: Found, home: &Path, as_admin: bool) -> Result<(), u32> {
    match found {
        Found::Folder(dir) => {
            if shellman_core::sibling::start_with("files", &[&dir.to_string_lossy()]) {
                Ok(())
            } else {
                execute(&dir.to_string_lossy(), "", None, false)
            }
        }
        Found::Program(file, args) => execute(&file.to_string_lossy(), &args, Some(home), as_admin),
    }
}

/// The shell's `open` (or, as administrator, `runas` through the launcher's elevated path) with
/// no error box. Saying no at the UAC prompt is not an error.
fn execute(file: &str, args: &str, dir: Option<&Path>, as_admin: bool) -> Result<(), u32> {
    let args = (!args.is_empty()).then_some(args);
    if as_admin {
        return match admin::runas(file, args) {
            Err(admin::ERROR_NO_ASSOCIATION) => execute(file, args.unwrap_or_default(), dir, false),
            Err(admin::ERROR_CANCELLED) => Ok(()),
            other => other,
        };
    }
    let verb = HSTRING::from("open");
    let file = HSTRING::from(file);
    let args = args.map(HSTRING::from);
    let dir = dir.map(|d| HSTRING::from(d.as_os_str()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        // The worker ends right after: the start must be done when this returns.
        fMask: SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: args.as_ref().map_or(PCWSTR::null(), |a| PCWSTR(a.as_ptr())),
        lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: `info` and the strings it points to outlive the call.
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) => Ok(()),
        Err(_) => match unsafe { GetLastError() }.0 {
            admin::ERROR_CANCELLED => Ok(()),
            code => Err(code),
        },
    }
}

/// What to show for a Win32 error from starting `name`.
pub fn message(code: u32, name: &str) -> String {
    let name = name.trim();
    match code {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => {
            format!("Nothing called \u{201C}{name}\u{201D} was found. Check the spelling and try again.")
        }
        ERROR_ACCESS_DENIED => format!("\u{201C}{name}\u{201D} could not be opened: access is denied."),
        admin::ERROR_NO_ASSOCIATION => format!("No app is set to open \u{201C}{name}\u{201D}."),
        ERROR_BAD_EXE_FORMAT => format!("\u{201C}{name}\u{201D} is not a program that runs on this PC."),
        _ => {
            let why = std::io::Error::from_raw_os_error(code as i32).to_string();
            let why = why.split(" (os error").next().unwrap_or_default().trim().trim_end_matches('.');
            format!("\u{201C}{name}\u{201D} could not be started: {why}.")
        }
    }
}

/// Where one reading of the line leads, if anywhere.
fn find(file: &str, args: &str, home: &Path) -> Option<Found> {
    let file = file.trim();
    if file.is_empty() {
        return None;
    }
    let path_like = file.contains(['\\', '/', ':']) || file.starts_with('.');
    if path_like {
        let path = home.join(file);
        if path.is_dir() {
            return args.is_empty().then_some(Found::Folder(path));
        }
        return with_extension(&path).map(|p| Found::Program(p, args.to_owned()));
    }
    if let Some(p) = app_path(file) {
        return Some(Found::Program(p, args.to_owned()));
    }
    // A folder of the user's, by name ("Downloads").
    let own = home.join(file);
    if args.is_empty() && own.is_dir() {
        return Some(Found::Folder(own));
    }
    search_dirs(home).iter().find_map(|d| with_extension(&d.join(file))).map(|p| Found::Program(p, args.to_owned()))
}

/// `path` when it is a file, else with the first `PATHEXT` extension that makes one (only when
/// it has no extension of its own). An app execution alias (a link Windows cannot follow) counts.
fn with_extension(path: &Path) -> Option<PathBuf> {
    let is_file = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| !m.is_dir());
    if is_file(path) {
        return Some(path.to_path_buf());
    }
    if path.extension().is_some() {
        return None;
    }
    let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    exts.split(';').filter(|e| !e.is_empty()).find_map(|e| {
        let mut p = path.as_os_str().to_owned();
        p.push(e.to_ascii_lowercase());
        let p = PathBuf::from(p);
        is_file(&p).then_some(p)
    })
}

/// The folders a bare name is looked for in, in Windows' order: the working folder (the user's),
/// System32, Windows, then `PATH`.
fn search_dirs(home: &Path) -> Vec<PathBuf> {
    let mut dirs = vec![home.to_path_buf()];
    if let Some(windir) = std::env::var_os("SystemRoot").map(PathBuf::from) {
        dirs.push(windir.join("System32"));
        dirs.push(windir);
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path).filter(|p| !p.as_os_str().is_empty()));
    }
    dirs
}

/// A program registered under App Paths (`chrome`, `excel`, `wordpad`), the user's then the
/// machine's.
fn app_path(name: &str) -> Option<PathBuf> {
    use shellman_core::registry::{Hive, Real, Registry};
    let key = if Path::new(name).extension().is_some() { name.to_owned() } else { format!("{name}.exe") };
    let sub = format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{key}");
    let value = [Hive::Hkcu, Hive::Hklm].into_iter().find_map(|h| Real.get(h, &sub, "").and_then(|v| v.text().map(str::to_owned)))?;
    let path = PathBuf::from(parse::expand_env(value.trim().trim_matches('"')));
    path.is_file().then_some(path)
}

/// The folder on disk a `shell:` place names (`shell:startup`, `shell:downloads`), if it is one.
fn shell_folder(link: &str) -> Option<PathBuf> {
    use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH};
    unsafe {
        // The shell's namespace wants COM on this thread (already there on the run worker).
        let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(link), None).ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
        path.map(PathBuf::from)
    }
}

/// The user's folder: the Run box's working folder, where relative paths start.
pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_name_what_was_typed() {
        assert_eq!(
            message(ERROR_FILE_NOT_FOUND, " frob "),
            "Nothing called \u{201C}frob\u{201D} was found. Check the spelling and try again."
        );
        assert!(message(ERROR_ACCESS_DENIED, "x").contains("access is denied"));
        assert!(message(admin::ERROR_NO_ASSOCIATION, "a.zzz").starts_with("No app is set to open"));
        // Anything else: Windows' own words, without the code.
        let other = message(8, "x");
        assert!(other.starts_with("\u{201C}x\u{201D} could not be started: ") && !other.contains("os error"), "{other}");
    }

    #[test]
    fn programs_are_found_by_name_and_path() {
        let home = home();
        let windir = PathBuf::from(std::env::var_os("SystemRoot").unwrap());
        let notepad = find("notepad", "a.txt", &home);
        assert!(matches!(&notepad, Some(Found::Program(p, a)) if p.file_name().unwrap().eq_ignore_ascii_case("notepad.exe") && a == "a.txt"), "{notepad:?}");
        let cmd = windir.join("System32").join("cmd.exe");
        assert_eq!(find(&cmd.to_string_lossy(), "", &home), Some(Found::Program(cmd.clone(), String::new())));
        // Without its extension, by PATHEXT.
        let bare = windir.join("System32").join("cmd");
        assert!(matches!(find(&bare.to_string_lossy(), "/c", &home), Some(Found::Program(_, a)) if a == "/c"));
        assert_eq!(find(&windir.to_string_lossy(), "", &home), Some(Found::Folder(windir.clone())));
        assert_eq!(find("no-such-program-xyz", "", &home), None);
        assert_eq!(find(r"C:\no\such\thing.exe", "", &home), None);
    }

    #[test]
    fn an_unquoted_path_with_spaces_finds_its_program() {
        let dir = std::env::temp_dir().join(format!("shellman run {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("tool.exe");
        std::fs::write(&exe, b"").unwrap();
        let line = format!("{} -x y", exe.display());
        let found = parse::candidates(&line).iter().find_map(|(f, a)| find(f, a, &home()));
        assert_eq!(found, Some(Found::Program(exe, "-x y".into())));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn shell_places_on_disk_are_folders() {
        let startup = shell_folder("shell:startup").expect("the Startup folder");
        assert!(startup.ends_with("Startup"), "{startup:?}");
        assert_eq!(shell_folder("shell:no-such-place"), None);
    }
}
