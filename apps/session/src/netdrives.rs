//! Remembered network drives. Explorer reconnects the drive mappings the user chose to keep
//! (`HKCU\Network\<letter>`) when it starts; with shellman as the shell nothing did, so a drive
//! such as Z: was missing for every program until Files connected it. The session now does the
//! same at sign-in.
//!
//! Each drive is connected on a thread of its own, so a server that is down (which can take half
//! a minute to give up on) holds up neither the session nor the other drives. Nothing asks for a
//! name or password: a server that wants one is left alone, and Files asks when the drive is
//! opened. A drive letter that is already in use is left as it is.
//!
//! Mapped drives belong to the logon session of the token that made them. Winlogon starts the
//! shell with the user's normal (not elevated) token, so the drives made here are the ones other
//! programs see; the session says so in its log when that is not the case.

use crate::log;
use shellman_core::registry::{Hive, Registry, Value};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::NO_ERROR;
use windows::Win32::NetworkManagement::WNet::{WNetAddConnection2W, NET_CONNECT_FLAGS, NETRESOURCEW, RESOURCETYPE_DISK};
use windows::Win32::Storage::FileSystem::GetLogicalDrives;

/// Where Windows keeps the remembered mappings, one subkey per drive letter.
const KEY: &str = "Network";

/// `ConnectionType` of a mapped drive (a printer port is 2).
const DISK: u32 = 1;

/// A drive mapping remembered from an earlier sign-in.
#[derive(Clone, Debug, PartialEq)]
pub struct Remembered {
    /// The drive letter, in capitals.
    pub letter: char,
    /// `\\server\share`.
    pub remote: String,
    /// The name the mapping was made with, when it was not the user's own.
    pub user: Option<String>,
    /// The network provider that made it, such as "Microsoft Windows Network".
    pub provider: Option<String>,
}

/// The remembered drive mappings, in drive-letter order. Subkeys that are not a single letter,
/// mappings of anything but a disk, and entries with no shared folder are left out.
pub fn remembered(reg: &dyn Registry) -> Vec<Remembered> {
    let text = |key: &str, name: &str| {
        reg.get(Hive::Hkcu, key, name).and_then(|v| v.text().map(str::to_string)).filter(|s| !s.is_empty())
    };
    let mut out: Vec<Remembered> = reg
        .subkeys(Hive::Hkcu, KEY)
        .into_iter()
        .filter_map(|sub| {
            let mut chars = sub.chars();
            let letter = chars.next().filter(|c| c.is_ascii_alphabetic() && chars.next().is_none())?.to_ascii_uppercase();
            let key = format!("{KEY}\\{sub}");
            if matches!(reg.get(Hive::Hkcu, &key, "ConnectionType"), Some(Value::Dword(t)) if t != DISK) {
                return None;
            }
            Some(Remembered {
                letter,
                remote: text(&key, "RemotePath")?,
                user: text(&key, "UserName"),
                provider: text(&key, "ProviderName"),
            })
        })
        .collect();
    out.sort_by_key(|r| r.letter);
    out
}

/// Whether a drive letter is in use now, by a mapping or anything else.
fn in_use(letter: char, mask: u32) -> bool {
    mask & (1 << (letter as u32 - 'A' as u32)) != 0
}

/// Reconnects the remembered drives that are not connected, without waiting for them.
pub fn start(elevated: bool) {
    let drives = remembered(&shellman_core::registry::Real);
    if drives.is_empty() {
        return;
    }
    if elevated {
        log::line("network drives: the session is elevated, so the drives it connects are seen only by elevated programs");
    }
    let mask = unsafe { GetLogicalDrives() };
    for drive in drives {
        if in_use(drive.letter, mask) {
            log::line(&format!("network drives: {}: is already in use, left as it is", drive.letter));
            continue;
        }
        let name = format!("network drive {}:", drive.letter);
        let _ = std::thread::Builder::new().name(name).spawn(move || {
            let said = match connect(&drive) {
                Ok(()) => "connected".to_string(),
                Err(e) => format!("not connected ({e})"),
            };
            log::line(&format!("network drives: {}: to {} {said}", drive.letter, drive.remote));
        });
    }
}

/// Connects one drive with the name it was mapped with and the password Windows keeps for it, if
/// any. Never asks the user, and leaves the remembered mapping as it is.
fn connect(drive: &Remembered) -> Result<(), String> {
    let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
    let mut local = wide(&format!("{}:", drive.letter));
    let mut remote = wide(&drive.remote);
    let mut provider = drive.provider.as_deref().map(wide);
    let resource = NETRESOURCEW {
        dwType: RESOURCETYPE_DISK,
        lpLocalName: PWSTR(local.as_mut_ptr()),
        lpRemoteName: PWSTR(remote.as_mut_ptr()),
        lpProvider: provider.as_mut().map_or(PWSTR::null(), |p| PWSTR(p.as_mut_ptr())),
        ..Default::default()
    };
    let user = drive.user.as_deref().map(HSTRING::from);
    let user = user.as_ref().map_or(PCWSTR::null(), |u| PCWSTR(u.as_ptr()));
    let err = unsafe { WNetAddConnection2W(&resource, PCWSTR::null(), user, NET_CONNECT_FLAGS(0)) };
    if err == NO_ERROR {
        Ok(())
    } else {
        Err(windows::core::Error::from(err.to_hresult()).message())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shellman_core::registry::fake::Fake;

    fn put(reg: &Fake, sub: &str, name: &str, v: Value) {
        reg.put(Hive::Hkcu, &format!("Network\\{sub}"), name, v);
    }

    fn text(s: &str) -> Value {
        Value::Text(s.to_string())
    }

    #[test]
    fn reads_the_remembered_drives_in_letter_order() {
        let reg = Fake::default();
        put(&reg, "Z", "RemotePath", text(r"\\nas\media"));
        put(&reg, "Z", "UserName", text(""));
        put(&reg, "Z", "ProviderName", text("Microsoft Windows Network"));
        put(&reg, "Z", "ConnectionType", Value::Dword(1));
        put(&reg, "m", "RemotePath", text(r"\\server\docs\work"));
        put(&reg, "m", "UserName", text(r"SERVER\pat"));
        assert_eq!(
            remembered(&reg),
            vec![
                Remembered { letter: 'M', remote: r"\\server\docs\work".into(), user: Some(r"SERVER\pat".into()), provider: None },
                Remembered {
                    letter: 'Z',
                    remote: r"\\nas\media".into(),
                    user: None,
                    provider: Some("Microsoft Windows Network".into()),
                },
            ]
        );
    }

    #[test]
    fn leaves_out_what_is_not_a_drive() {
        let reg = Fake::default();
        // A printer port, a printer mapped to a letter, and an entry with no shared folder.
        put(&reg, "LPT1", "RemotePath", text(r"\\server\printer"));
        put(&reg, "P", "RemotePath", text(r"\\server\printer"));
        put(&reg, "P", "ConnectionType", Value::Dword(2));
        put(&reg, "Q", "RemotePath", text(""));
        put(&reg, "R", "UserName", text("pat"));
        assert_eq!(remembered(&reg), Vec::new());
    }

    #[test]
    fn nothing_remembered_is_nothing() {
        assert_eq!(remembered(&Fake::default()), Vec::new());
    }

    #[test]
    fn knows_which_letters_are_in_use() {
        // C: and Z:.
        let mask = (1 << 2) | (1 << 25);
        assert!(in_use('C', mask));
        assert!(in_use('Z', mask));
        assert!(!in_use('D', mask));
    }
}
