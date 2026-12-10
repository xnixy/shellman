//! The network, for Files: mapped drives (connected, or only remembered from an earlier sign-in),
//! the computers on the network and their shared folders, and the network locations made with
//! "Add a network location".
//!
//! Explorer restores remembered drive mappings when it starts; with shellman as the shell nothing
//! does, so a remembered drive is listed as disconnected and connected when it is opened.
//!
//! Everything here that may touch the network (`computers`, `shares`, `reconnect`) is called on a
//! worker thread. `mapped` and `locations` only read what Windows keeps on this PC.

use shellman_core::fsops::Entry;
use std::path::{Path, PathBuf};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_CONNECTION_UNAVAIL, HWND, NO_ERROR};
use windows::Win32::NetworkManagement::NetManagement::{NetApiBufferFree, MAX_PREFERRED_LENGTH};
use windows::Win32::NetworkManagement::WNet::{
    WNetAddConnection3W, WNetGetConnectionW, CONNECT_INTERACTIVE, NETRESOURCEW, RESOURCETYPE_DISK,
};
use windows::Win32::Storage::FileSystem::{
    GetDriveTypeW, GetLogicalDrives, NetShareEnum, SHARE_INFO_1, STYPE_DISKTREE, STYPE_MASK,
};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};

/// A drive letter mapped to a shared folder.
#[derive(Clone, Debug, PartialEq)]
pub struct Mapped {
    /// `Z:\`.
    pub root: PathBuf,
    /// `\\server\share`, or empty when Windows does not say.
    pub remote: String,
    /// False for a mapping remembered from an earlier sign-in that is not connected now.
    pub connected: bool,
}

impl Mapped {
    /// How Explorer names the drive: the shared folder, then where it is, as `share (\\server)`.
    pub fn label(&self) -> String {
        label_of(&self.remote)
    }
}

/// `share (\\server)` for `\\server\share`, and `docs (\\server\share)` for one mapped deeper.
pub fn label_of(remote: &str) -> String {
    let trimmed = remote.trim_end_matches('\\');
    match trimmed.rsplit_once('\\') {
        Some((rest, last)) if !last.is_empty() && rest.len() > 1 => format!("{last} ({rest})"),
        _ => "Network drive".into(),
    }
}

/// Which drive letters exist now, one bit each from A. Cheap enough to ask every frame.
pub fn drive_mask() -> u32 {
    unsafe { GetLogicalDrives() }
}

/// The mapped drives: connected ones, and remembered ones that are not connected now.
pub fn mapped() -> Vec<Mapped> {
    const DRIVE_REMOTE: u32 = 4;
    let mask = drive_mask();
    let mut out = Vec::new();
    for i in 0..26u8 {
        let letter = (b'A' + i) as char;
        let device = format!("{letter}:");
        let root = PathBuf::from(format!("{letter}:\\"));
        if mask & (1 << i) != 0 {
            if unsafe { GetDriveTypeW(&HSTRING::from(root.as_os_str())) } != DRIVE_REMOTE {
                continue;
            }
            let remote = connection(&device).map(|(r, _)| r).unwrap_or_default();
            out.push(Mapped { root, remote, connected: true });
        } else if let Some(remote) = connection(&device)
            .filter(|(_, unavailable)| *unavailable)
            .map(|(r, _)| r)
            .filter(|r| !r.is_empty())
            .or_else(|| remembered(letter))
        {
            out.push(Mapped { root, remote, connected: false });
        }
    }
    out
}

/// What `device` (`Z:`) is mapped to, and whether the mapping is only remembered (not connected).
/// Windows answers from what it keeps on this PC, without asking the server.
fn connection(device: &str) -> Option<(String, bool)> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let err = unsafe { WNetGetConnectionW(&HSTRING::from(device), Some(PWSTR(buf.as_mut_ptr())), &mut len) };
    if err != NO_ERROR && err != ERROR_CONNECTION_UNAVAIL {
        return None;
    }
    Some((from_wide(&buf), err == ERROR_CONNECTION_UNAVAIL))
}

/// The shared folder a drive letter is remembered as mapped to (`HKCU\Network\Z`).
fn remembered(letter: char) -> Option<String> {
    let key = HSTRING::from(format!("Network\\{letter}"));
    let mut buf = [0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    let err = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            &key,
            &HSTRING::from("RemotePath"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    let remote = from_wide(&buf);
    (err == NO_ERROR && !remote.is_empty()).then_some(remote)
}

/// Connects a remembered drive. Windows asks for a name and password itself when the server wants
/// them, over `owner`.
pub fn reconnect(drive: &Mapped, owner: Option<isize>) -> Result<(), String> {
    let mut local: Vec<u16> = drive.root.to_string_lossy().trim_end_matches('\\').encode_utf16().chain([0]).collect();
    let mut remote: Vec<u16> = drive.remote.encode_utf16().chain([0]).collect();
    let resource = NETRESOURCEW {
        dwType: RESOURCETYPE_DISK,
        lpLocalName: PWSTR(local.as_mut_ptr()),
        lpRemoteName: PWSTR(remote.as_mut_ptr()),
        ..Default::default()
    };
    let owner = owner.map(|h| HWND(h as *mut _));
    let err = unsafe { WNetAddConnection3W(owner, &resource, PCWSTR::null(), PCWSTR::null(), CONNECT_INTERACTIVE) };
    if err == NO_ERROR {
        Ok(())
    } else {
        Err(windows::core::Error::from(err.to_hresult()).message())
    }
}

/// The server of a path on the network, `server` for `\\server\share\…`, leaving out WSL's own
/// (`\\wsl.localhost`, `\\wsl$`), whose shares are Linux distributions.
pub fn server_of(path: &Path) -> Option<(String, String)> {
    let parts = unc_parts(path)?;
    let server = parts[0].clone();
    let wsl = server.eq_ignore_ascii_case("wsl.localhost") || server.eq_ignore_ascii_case("wsl$");
    (!wsl).then(|| (server, parts.get(1).cloned().unwrap_or_default()))
}

/// `server` when `path` is a server itself (`\\server`), whose shares are listed in place of its
/// folders.
pub fn server_root(path: &Path) -> Option<String> {
    let (server, _) = server_of(path)?;
    (unc_parts(path)?.len() == 1).then_some(server)
}

/// `(server, share)` when `path` is a shared folder's top (`\\server\share`).
pub fn share_root(path: &Path) -> Option<(String, String)> {
    let found = server_of(path)?;
    (unc_parts(path)?.len() == 2).then_some(found)
}

/// The names in a network path, server first: `["nas", "media"]` for `\\nas\media\`. Read from
/// the spelling, since Rust takes `\\nas` alone (with no share) for a folder named `nas`. Device
/// paths (`\\?\C:\`, `\\.\pipe`) are not network paths.
fn unc_parts(path: &Path) -> Option<Vec<String>> {
    let s = path.to_str()?;
    let rest = match s.get(..8) {
        Some(head) if head.eq_ignore_ascii_case(r"\\?\UNC\") => &s[8..],
        _ => s.strip_prefix(r"\\").or_else(|| s.strip_prefix("//"))?,
    };
    let device = rest.starts_with('?') || (rest.starts_with('.') && rest[1..].starts_with(['\\', '/']));
    let parts: Vec<String> = rest.split(['\\', '/']).filter(|p| !p.is_empty()).map(String::from).collect();
    (!device && !parts.is_empty()).then_some(parts)
}

/// `\\server`.
pub fn server_path(server: &str) -> PathBuf {
    PathBuf::from(format!(r"\\{server}"))
}

/// The folders `server` shares, as items: its hidden ones (`C$`, `IPC$`) and printers left out.
pub fn shares(server: &str) -> Result<Vec<Entry>, String> {
    let mut buf: *mut u8 = std::ptr::null_mut();
    let (mut read, mut total) = (0u32, 0u32);
    let err = unsafe {
        NetShareEnum(&HSTRING::from(format!(r"\\{server}")), 1, &mut buf, MAX_PREFERRED_LENGTH, &mut read, &mut total, None)
    };
    if err != 0 {
        if !buf.is_null() {
            unsafe { NetApiBufferFree(Some(buf as *const _)) };
        }
        return Err(windows::core::Error::from(windows::Win32::Foundation::WIN32_ERROR(err).to_hresult()).message());
    }
    let mut names = Vec::new();
    if !buf.is_null() {
        let infos = unsafe { std::slice::from_raw_parts(buf as *const SHARE_INFO_1, read as usize) };
        for info in infos {
            if info.shi1_type.0 & STYPE_MASK.0 != STYPE_DISKTREE.0 {
                continue;
            }
            let name = unsafe { info.shi1_netname.to_string() }.unwrap_or_default();
            if !name.is_empty() && !name.ends_with('$') {
                names.push(name);
            }
        }
        unsafe { NetApiBufferFree(Some(buf as *const _)) };
    }
    let base = server_path(server);
    Ok(names.into_iter().map(|n| place(n.clone(), base.join(&n), "Shared folder")).collect())
}

/// The computers on the network, as items, from the shell's Network folder (what network discovery
/// has found), with `also` (servers Files already knows of, from mapped drives and network
/// locations) added so that the page is not empty when discovery is off.
pub fn computers(also: &[String]) -> Vec<Entry> {
    let mut names: Vec<String> = discovered();
    for s in also {
        if !names.iter().any(|n| n.eq_ignore_ascii_case(s)) {
            names.push(s.clone());
        }
    }
    names.into_iter().map(|n| place(n.clone(), server_path(&n), "Computer")).collect()
}

/// The computers the shell's Network folder lists, by name (`NAS` for `\\NAS`). Media players and
/// other devices without shared folders are left out.
fn discovered() -> Vec<String> {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
    use windows::Win32::UI::Shell::{
        IEnumShellItems, IShellItem, SHGetKnownFolderItem, BHID_EnumItems, FOLDERID_NetworkFolder, KF_FLAG_DEFAULT,
        SIGDN_DESKTOPABSOLUTEPARSING,
    };
    let mut out = Vec::new();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Ok(folder) = SHGetKnownFolderItem::<IShellItem>(&FOLDERID_NetworkFolder, KF_FLAG_DEFAULT, None) else {
            return out;
        };
        let Ok(items) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut got = [None];
            let mut n = 0u32;
            if items.Next(&mut got, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            let Some(item) = got[0].take() else { break };
            let Ok(name) = item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING) else { continue };
            let parsed = name.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
            if let Some(server) = server_root(Path::new(&parsed)) {
                out.push(server);
            }
        }
    }
    out
}

/// A network location: a shortcut to a shared folder made with "Add a network location".
#[derive(Clone, Debug, PartialEq)]
pub struct Location {
    pub name: String,
    pub target: PathBuf,
}

/// The network locations with a folder to go to. Those that lead to a web address (FTP, WebDAV)
/// have no path and are left out.
pub fn locations() -> Vec<Location> {
    let Some(dir) = dirs::data_dir().map(|d| d.join(r"Microsoft\Windows\Network Shortcuts")) else { return Vec::new() };
    let Ok(items) = std::fs::read_dir(&dir) else { return Vec::new() };
    let mut out: Vec<Location> = items
        .flatten()
        .filter_map(|item| {
            let path = item.path();
            let (name, link) = if path.is_dir() {
                (item.file_name().to_string_lossy().into_owned(), path.join("target.lnk"))
            } else if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")) {
                (path.file_stem()?.to_string_lossy().into_owned(), path.clone())
            } else {
                return None;
            };
            let target = shellman_core::fsops::link_target(&link)?;
            Some(Location { name, target })
        })
        .collect();
    out.sort_by_key(|l| l.name.to_lowercase());
    out
}

/// An item for a place on the network that is not a folder on a disk: a computer or a share.
fn place(name: String, path: PathBuf, kind: &str) -> Entry {
    Entry {
        key: name.to_lowercase(),
        name,
        path,
        is_dir: true,
        size: 0,
        modified: None,
        modified_text: String::new(),
        kind: kind.into(),
        hidden: false,
    }
}

fn from_wide(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mapped_drive_is_named_like_explorer_names_it() {
        assert_eq!(label_of(r"\\nas\media"), r"media (\\nas)");
        assert_eq!(label_of(r"\\nas\media\films\"), r"films (\\nas\media)");
        assert_eq!(label_of(""), "Network drive");
    }

    #[test]
    fn servers_and_shares_are_told_apart_from_their_folders() {
        assert_eq!(server_root(Path::new(r"\\nas")), Some("nas".into()));
        assert_eq!(server_root(Path::new(r"\\nas\")), Some("nas".into()));
        assert_eq!(server_root(Path::new(r"\\nas\media")), None);
        assert_eq!(share_root(Path::new(r"\\nas\media")), Some(("nas".into(), "media".into())));
        assert_eq!(share_root(Path::new(r"\\nas\media\")), Some(("nas".into(), "media".into())));
        assert_eq!(share_root(Path::new(r"\\nas\media\films")), None);
        assert_eq!(server_of(Path::new(r"\\nas\media\films")), Some(("nas".into(), "media".into())));
        assert_eq!(server_of(Path::new(r"C:\Users")), None);
        assert_eq!(server_of(Path::new(r"\\?\C:\Users")), None);
        assert_eq!(server_of(Path::new(r"\\.\pipe\x")), None);
        assert_eq!(share_root(Path::new(r"\\?\UNC\nas\media")), Some(("nas".into(), "media".into())));
    }

    #[test]
    fn wsl_is_not_on_the_network() {
        assert_eq!(server_of(Path::new(r"\\wsl.localhost\Debian\home")), None);
        assert_eq!(server_root(Path::new(r"\\wsl$")), None);
    }

    #[test]
    fn known_servers_are_added_once() {
        let found = computers(&["NAS".into(), "nas".into()]);
        let nas: Vec<_> = found.iter().filter(|e| e.name.eq_ignore_ascii_case("nas")).collect();
        assert_eq!(nas.len(), 1);
        assert_eq!(nas[0].path, PathBuf::from(r"\\NAS"));
        assert!(nas[0].is_dir);
    }
}
