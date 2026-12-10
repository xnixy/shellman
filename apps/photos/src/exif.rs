//! A small EXIF reader for JPEG files: when the photo was taken, the camera, and how it is turned.
//! Reading these from the file's first few kilobytes is much quicker than asking Windows for them,
//! which matters when the library looks at thousands of photos. Other formats go through Windows'
//! property system instead (see `meta`).

use std::io::Read;
use std::path::Path;

/// A date and time as a camera writes it: local time, with no zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Stamp {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

impl Stamp {
    /// Reads EXIF's `YYYY:MM:DD HH:MM:SS` (dashes are taken too, and the time may be missing).
    /// None for the all-zero or blank dates some cameras write when their clock was never set.
    pub fn parse(s: &str) -> Option<Stamp> {
        let s = s.trim_matches(|c: char| c == '\0' || c.is_whitespace());
        let num = |a: usize, b: usize| -> Option<u32> {
            let part = s.get(a..b)?;
            part.bytes().all(|c| c.is_ascii_digit()).then(|| part.parse().ok())?
        };
        let (year, month, day) = (num(0, 4)?, num(5, 7)?, num(8, 10)?);
        if !matches!(s.as_bytes().get(4), Some(b':' | b'-')) {
            return None;
        }
        let (hour, minute, second) = if s.len() >= 19 { (num(11, 13)?, num(14, 16)?, num(17, 19)?) } else { (0, 0, 0) };
        let valid = (1800..=9999).contains(&year)
            && (1..=12).contains(&month)
            && (1..=31).contains(&day)
            && hour < 24
            && minute < 60
            && second < 61;
        valid.then_some(Stamp {
            year: year as u16,
            month: month as u8,
            day: day as u8,
            hour: hour as u8,
            minute: minute as u8,
            second: second as u8,
        })
    }
}

/// What the library and the info panel want from a photo's EXIF.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Exif {
    /// When the photo was taken (`DateTimeOriginal`, else `DateTimeDigitized`, else `DateTime`).
    pub taken: Option<Stamp>,
    pub make: Option<String>,
    pub model: Option<String>,
    /// EXIF orientation, 1 to 8 (1: as stored).
    pub orientation: Option<u16>,
}

impl Exif {
    /// The camera as people say it: "Canon EOS R6", not "Canon Canon EOS R6".
    pub fn camera(&self) -> Option<String> {
        camera_name(self.make.as_deref(), self.model.as_deref())
    }
}

/// "Make Model", without the make twice when the model already starts with it.
pub fn camera_name(make: Option<&str>, model: Option<&str>) -> Option<String> {
    let clean = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned);
    match (clean(make), clean(model)) {
        (Some(make), Some(model)) => {
            let first = make.split_whitespace().next().unwrap_or(&make).to_lowercase();
            if model.to_lowercase().starts_with(&first) {
                Some(model)
            } else {
                Some(format!("{make} {model}"))
            }
        }
        (make, model) => make.or(model),
    }
}

/// How much of a file is read looking for its EXIF block: it comes first in a JPEG, and is at
/// most 64 KB.
const HEAD: u64 = 128 * 1024;

/// Reads the EXIF of the JPEG at `path`; None when it is not a JPEG or has none.
pub fn read_file(path: &Path) -> Option<Exif> {
    let mut head = Vec::with_capacity(HEAD as usize);
    std::fs::File::open(path).ok()?.take(HEAD).read_to_end(&mut head).ok()?;
    from_jpeg(&head)
}

/// The EXIF in the start of a JPEG file.
pub fn from_jpeg(data: &[u8]) -> Option<Exif> {
    if data.get(..2)? != [0xFF, 0xD8] {
        return None;
    }
    let mut at = 2;
    while at + 4 <= data.len() {
        if data[at] != 0xFF {
            return None;
        }
        let marker = data[at + 1];
        if marker == 0xFF {
            at += 1;
            continue;
        }
        // Start of scan, or end of image: no EXIF comes after these.
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        let len = u16::from_be_bytes([data[at + 2], data[at + 3]]) as usize;
        if len < 2 {
            return None;
        }
        let body = data.get(at + 4..(at + 2 + len).min(data.len()))?;
        if marker == 0xE1 && body.starts_with(b"Exif\0\0") {
            return from_tiff(&body[6..]);
        }
        at += 2 + len;
    }
    None
}

/// Reads EXIF from a TIFF-structured block (what follows `Exif\0\0`).
pub fn from_tiff(t: &[u8]) -> Option<Exif> {
    let little = match t.get(..4)? {
        [b'I', b'I', 42, 0] => true,
        [b'M', b'M', 0, 42] => false,
        _ => return None,
    };
    let r = Reader { t, little };
    let mut out = Exif::default();
    let ifd0 = r.u32(4)? as usize;
    let mut exif_ifd = None;
    let mut date_time = None;
    r.each(ifd0, |tag, typ, count, value_at| match tag {
        0x010F => out.make = r.ascii(typ, count, value_at),
        0x0110 => out.model = r.ascii(typ, count, value_at),
        0x0112 if typ == 3 => out.orientation = r.u16(value_at).filter(|o| (1..=8).contains(o)),
        0x0132 => date_time = r.ascii(typ, count, value_at).and_then(|s| Stamp::parse(&s)),
        0x8769 => exif_ifd = r.u32(value_at),
        _ => {}
    });
    let (mut original, mut digitized) = (None, None);
    if let Some(sub) = exif_ifd {
        r.each(sub as usize, |tag, typ, count, value_at| match tag {
            0x9003 => original = r.ascii(typ, count, value_at).and_then(|s| Stamp::parse(&s)),
            0x9004 => digitized = r.ascii(typ, count, value_at).and_then(|s| Stamp::parse(&s)),
            _ => {}
        });
    }
    out.taken = original.or(digitized).or(date_time);
    Some(out)
}

struct Reader<'a> {
    t: &'a [u8],
    little: bool,
}

impl Reader<'_> {
    fn u16(&self, at: usize) -> Option<u16> {
        let b: [u8; 2] = self.t.get(at..at + 2)?.try_into().ok()?;
        Some(if self.little { u16::from_le_bytes(b) } else { u16::from_be_bytes(b) })
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let b: [u8; 4] = self.t.get(at..at + 4)?.try_into().ok()?;
        Some(if self.little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) })
    }

    /// Calls `f(tag, type, count, where the value is)` for each entry of the IFD at `ifd`. A value
    /// of four bytes or fewer sits in the entry itself; a longer one where the entry points.
    fn each(&self, ifd: usize, mut f: impl FnMut(u16, u16, u32, usize)) {
        let Some(n) = self.u16(ifd) else {
            return;
        };
        for i in 0..n.min(512) as usize {
            let e = ifd + 2 + i * 12;
            let (Some(tag), Some(typ), Some(count)) = (self.u16(e), self.u16(e + 2), self.u32(e + 4)) else {
                return;
            };
            let unit = match typ {
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                4 | 9 | 11 => 4,
                5 | 10 | 12 => 8,
                _ => continue,
            };
            let size = unit * count as usize;
            let value_at = if size <= 4 {
                e + 8
            } else {
                match self.u32(e + 8) {
                    Some(off) => off as usize,
                    None => continue,
                }
            };
            f(tag, typ, count, value_at);
        }
    }

    fn ascii(&self, typ: u16, count: u32, at: usize) -> Option<String> {
        if typ != 2 {
            return None;
        }
        let bytes = self.t.get(at..at.checked_add(count as usize)?)?;
        let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
        let s = String::from_utf8_lossy(&bytes[..end]).trim().to_owned();
        (!s.is_empty()).then_some(s)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A TIFF block with IFD0 (make, model, orientation, a pointer to the EXIF IFD) and an EXIF
    /// IFD holding `DateTimeOriginal`, in either byte order.
    pub(crate) fn tiff(little: bool, original: &str, orientation: u16) -> Vec<u8> {
        let w16 = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let w32 = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let make = b"Canon\0";
        let model = b"Canon EOS R6\0";
        let date = format!("{original}\0").into_bytes();
        // Layout: header 8, IFD0 at 8 with 4 entries (2 + 48 + 4 = 54), EXIF IFD at 62 with one
        // entry (2 + 12 + 4 = 18), then the strings from 80.
        let (ifd0, exif, strings) = (8u32, 62u32, 80u32);
        let mut t = Vec::new();
        t.extend_from_slice(if little { b"II" } else { b"MM" });
        t.extend_from_slice(&w16(42));
        t.extend_from_slice(&w32(ifd0));
        t.extend_from_slice(&w16(4));
        let entry = |t: &mut Vec<u8>, tag: u16, typ: u16, count: u32, value: [u8; 4]| {
            t.extend_from_slice(&w16(tag));
            t.extend_from_slice(&w16(typ));
            t.extend_from_slice(&w32(count));
            t.extend_from_slice(&value);
        };
        let make_at = strings;
        let model_at = make_at + make.len() as u32;
        let date_at = model_at + model.len() as u32;
        entry(&mut t, 0x010F, 2, make.len() as u32, w32(make_at));
        entry(&mut t, 0x0110, 2, model.len() as u32, w32(model_at));
        let mut o = [0u8; 4];
        o[..2].copy_from_slice(&w16(orientation));
        entry(&mut t, 0x0112, 3, 1, o);
        entry(&mut t, 0x8769, 4, 1, w32(exif));
        t.extend_from_slice(&w32(0));
        assert_eq!(t.len(), exif as usize);
        t.extend_from_slice(&w16(1));
        entry(&mut t, 0x9003, 2, date.len() as u32, w32(date_at));
        t.extend_from_slice(&w32(0));
        assert_eq!(t.len(), strings as usize);
        t.extend_from_slice(make);
        t.extend_from_slice(model);
        t.extend_from_slice(&date);
        t
    }

    /// A JPEG's start: SOI, an APP0 to skip, then APP1 with `tiff`.
    pub(crate) fn jpeg(tiff: &[u8]) -> Vec<u8> {
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xE0, 0, 16];
        j.extend_from_slice(b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0");
        let len = (2 + 6 + tiff.len()) as u16;
        j.extend_from_slice(&[0xFF, 0xE1]);
        j.extend_from_slice(&len.to_be_bytes());
        j.extend_from_slice(b"Exif\0\0");
        j.extend_from_slice(tiff);
        j.extend_from_slice(&[0xFF, 0xDA, 0, 2]);
        j
    }

    #[test]
    fn dates_are_read_in_both_byte_orders() {
        for little in [true, false] {
            let e = from_jpeg(&jpeg(&tiff(little, "2023:07:14 18:05:09", 6))).expect("exif");
            assert_eq!(e.taken, Some(Stamp { year: 2023, month: 7, day: 14, hour: 18, minute: 5, second: 9 }));
            assert_eq!(e.make.as_deref(), Some("Canon"));
            assert_eq!(e.model.as_deref(), Some("Canon EOS R6"));
            assert_eq!(e.orientation, Some(6));
            assert_eq!(e.camera().as_deref(), Some("Canon EOS R6"));
        }
    }

    #[test]
    fn unset_clocks_and_junk_give_no_date() {
        assert_eq!(Stamp::parse("0000:00:00 00:00:00"), None);
        assert_eq!(Stamp::parse("    :  :     :  :  "), None);
        assert_eq!(Stamp::parse("2023:13:01 00:00:00"), None);
        assert_eq!(Stamp::parse("2023-02-03"), Some(Stamp { year: 2023, month: 2, day: 3, ..Default::default() }));
        let e = from_jpeg(&jpeg(&tiff(true, "0000:00:00 00:00:00", 1))).unwrap();
        assert_eq!(e.taken, None);
    }

    #[test]
    fn files_without_exif_are_refused_quietly() {
        assert_eq!(from_jpeg(b"\x89PNG\r\n"), None);
        assert_eq!(from_jpeg(&[0xFF, 0xD8, 0xFF, 0xDA, 0, 2]), None);
        assert_eq!(from_jpeg(&[0xFF, 0xD8, 0xFF, 0xE1, 0xFF, 0xFF, b'E']), None);
        let mut cut = jpeg(&tiff(false, "2020:01:01 00:00:00", 1));
        cut.truncate(40);
        assert!(from_jpeg(&cut).is_none_or(|e| e.taken.is_none()));
    }

    #[test]
    fn camera_names_drop_the_repeated_make() {
        assert_eq!(camera_name(Some("NIKON CORPORATION"), Some("NIKON Z 6")).as_deref(), Some("NIKON Z 6"));
        assert_eq!(camera_name(Some("Apple"), Some("iPhone 15 Pro")).as_deref(), Some("Apple iPhone 15 Pro"));
        assert_eq!(camera_name(None, Some("X100V")).as_deref(), Some("X100V"));
        assert_eq!(camera_name(Some(" "), None), None);
    }
}
