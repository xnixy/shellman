//! Reading a file's bytes as text and writing text back as the same bytes: which encoding a file
//! is in (UTF-8 with or without its byte order mark, UTF-16 little or big endian, or the system's
//! ANSI code page) and which line breaks it uses (CRLF, LF or CR). Both are kept, so a file saved
//! without changes is the file it was.

use windows::Win32::Globalization::{GetACP, MultiByteToWideChar, WideCharToMultiByte, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS, WC_NO_BEST_FIT_CHARS};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    /// The system's ANSI code page (Windows-1252 in Western Europe and the Americas).
    Ansi,
}

impl Encoding {
    pub const ALL: [Encoding; 5] = [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be, Encoding::Ansi];

    pub fn label(self) -> String {
        match self {
            Encoding::Utf8 => "UTF-8".into(),
            Encoding::Utf8Bom => "UTF-8 with BOM".into(),
            Encoding::Utf16Le => "UTF-16 LE".into(),
            Encoding::Utf16Be => "UTF-16 BE".into(),
            Encoding::Ansi => format!("ANSI ({})", unsafe { GetACP() }),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum LineEnding {
    #[default]
    Crlf,
    Lf,
    Cr,
}

impl LineEnding {
    pub const ALL: [LineEnding; 3] = [LineEnding::Crlf, LineEnding::Lf, LineEnding::Cr];

    pub fn as_str(self) -> &'static str {
        match self {
            LineEnding::Crlf => "\r\n",
            LineEnding::Lf => "\n",
            LineEnding::Cr => "\r",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            LineEnding::Crlf => "Windows (CRLF)",
            LineEnding::Lf => "Unix (LF)",
            LineEnding::Cr => "Macintosh (CR)",
        }
    }
}

/// A file's bytes read as text.
#[derive(Debug, PartialEq, Eq)]
pub struct Decoded {
    /// As in the file: its own line breaks, without the byte order mark.
    pub text: String,
    pub encoding: Encoding,
    pub eol: LineEnding,
    /// More than one kind of line break: saving writes them all as `eol`.
    pub mixed: bool,
}

/// Reads `bytes`: a byte order mark decides; then UTF-8 if it is valid; then UTF-16 if its zero
/// bytes say so; then the ANSI code page.
pub fn decode(bytes: &[u8]) -> Decoded {
    let (text, encoding) = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        (String::from_utf8_lossy(rest).into_owned(), Encoding::Utf8Bom)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        (utf16(rest, false), Encoding::Utf16Le)
    } else if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        (utf16(rest, true), Encoding::Utf16Be)
    } else if let Some(big) = looks_utf16(bytes) {
        (utf16(bytes, big), if big { Encoding::Utf16Be } else { Encoding::Utf16Le })
    } else {
        match std::str::from_utf8(bytes) {
            Ok(s) => (s.to_owned(), Encoding::Utf8),
            Err(_) => (ansi_to_string(bytes), Encoding::Ansi),
        }
    };
    let (eol, mixed) = line_ending(&text);
    Decoded { text, encoding, eol, mixed }
}

/// Reads `bytes` as `encoding`, whatever they look like (a byte order mark of that encoding is
/// left out).
pub fn decode_as(bytes: &[u8], encoding: Encoding) -> Decoded {
    let text = match encoding {
        Encoding::Utf8 | Encoding::Utf8Bom => {
            String::from_utf8_lossy(bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes)).into_owned()
        }
        Encoding::Utf16Le => utf16(bytes.strip_prefix(&[0xFF, 0xFE]).unwrap_or(bytes), false),
        Encoding::Utf16Be => utf16(bytes.strip_prefix(&[0xFE, 0xFF]).unwrap_or(bytes), true),
        Encoding::Ansi => ansi_to_string(bytes),
    };
    let (eol, mixed) = line_ending(&text);
    Decoded { text, encoding, eol, mixed }
}

/// Text with BOM-less UTF-16 has a zero in nearly every other byte (for Latin text); `Some(true)`
/// for big endian. Only a clear pattern counts: one zero byte in a UTF-8 file does not.
fn looks_utf16(bytes: &[u8]) -> Option<bool> {
    let sample = &bytes[..bytes.len().min(4096) & !1];
    if sample.len() < 4 {
        return None;
    }
    let pairs = sample.len() / 2;
    let even = sample.iter().step_by(2).filter(|&&b| b == 0).count();
    let odd = sample.iter().skip(1).step_by(2).filter(|&&b| b == 0).count();
    if odd * 10 >= pairs * 4 && even * 20 <= pairs {
        Some(false)
    } else if even * 10 >= pairs * 4 && odd * 20 <= pairs {
        Some(true)
    } else {
        None
    }
}

fn utf16(bytes: &[u8], big: bool) -> String {
    let units = bytes.chunks_exact(2).map(|c| if big { u16::from_be_bytes([c[0], c[1]]) } else { u16::from_le_bytes([c[0], c[1]]) });
    let mut s: String = char::decode_utf16(units).map(|r| r.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
    if bytes.len() % 2 == 1 {
        s.push(char::REPLACEMENT_CHARACTER);
    }
    s
}

/// The most common line break in `text` (CRLF for a text with none), and whether there are others.
pub fn line_ending(text: &str) -> (LineEnding, bool) {
    let (mut crlf, mut lf, mut cr) = (0usize, 0usize, 0usize);
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\r' if b.get(i + 1) == Some(&b'\n') => {
                crlf += 1;
                i += 1;
            }
            b'\r' => cr += 1,
            b'\n' => lf += 1,
            _ => {}
        }
        i += 1;
    }
    let kinds = [crlf, lf, cr].iter().filter(|&&n| n > 0).count();
    let eol = if lf > crlf && lf >= cr {
        LineEnding::Lf
    } else if cr > crlf && cr > lf {
        LineEnding::Cr
    } else {
        LineEnding::Crlf
    };
    (eol, kinds > 1)
}

/// Characters that could not be written in the encoding asked for; the bytes written with `?` in
/// their place are kept, for "Save anyway".
#[derive(Debug, PartialEq, Eq)]
pub struct Lossy {
    pub bytes: Vec<u8>,
}

/// `text` (with the line breaks it is to have) as bytes in `encoding`, with its byte order mark.
pub fn encode(text: &str, encoding: Encoding) -> Result<Vec<u8>, Lossy> {
    match encoding {
        Encoding::Utf8 => Ok(text.as_bytes().to_vec()),
        Encoding::Utf8Bom => {
            let mut out = Vec::with_capacity(text.len() + 3);
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            out.extend_from_slice(text.as_bytes());
            Ok(out)
        }
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let big = encoding == Encoding::Utf16Be;
            let mut out = Vec::with_capacity(text.len() * 2 + 2);
            out.extend_from_slice(if big { &[0xFE, 0xFF] } else { &[0xFF, 0xFE] });
            for u in text.encode_utf16() {
                out.extend_from_slice(&if big { u.to_be_bytes() } else { u.to_le_bytes() });
            }
            Ok(out)
        }
        Encoding::Ansi => string_to_ansi(text),
    }
}

/// The largest piece converted in one call (the Win32 calls take an `i32` length).
const CHUNK: usize = 1 << 24;

fn ansi_to_string(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len());
    for chunk in bytes.chunks(CHUNK) {
        unsafe {
            let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), chunk, None);
            if n <= 0 {
                out.push_str(&String::from_utf8_lossy(chunk));
                continue;
            }
            let mut wide = vec![0u16; n as usize];
            let n = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), chunk, Some(&mut wide));
            out.push_str(&String::from_utf16_lossy(&wide[..n.max(0) as usize]));
        }
    }
    out
}

fn string_to_ansi(text: &str) -> Result<Vec<u8>, Lossy> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut out = Vec::with_capacity(text.len());
    let mut lost = false;
    let mut start = 0;
    while start < wide.len() {
        let mut end = (start + CHUNK).min(wide.len());
        // Never split a surrogate pair between two calls.
        if end < wide.len() && (0xD800..0xDC00).contains(&wide[end - 1]) {
            end -= 1;
        }
        let chunk = &wide[start..end];
        unsafe {
            let mut used = windows::core::BOOL(0);
            let n = WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, chunk, None, None, None);
            let mut buf = vec![0u8; n.max(0) as usize];
            let n = WideCharToMultiByte(CP_ACP, WC_NO_BEST_FIT_CHARS, chunk, Some(&mut buf), None, Some(&mut used));
            buf.truncate(n.max(0) as usize);
            lost |= used.as_bool();
            out.extend_from_slice(&buf);
        }
        start = end;
    }
    if lost {
        Err(Lossy { bytes: out })
    } else {
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip(text: &str, encoding: Encoding) {
        let bytes = encode(text, encoding).expect("encodes");
        let back = decode(&bytes);
        assert_eq!(back.encoding, encoding, "{text:?}");
        assert_eq!(back.text, text, "{encoding:?}");
    }

    #[test]
    fn every_unicode_encoding_comes_back_as_it_was() {
        for enc in [Encoding::Utf8, Encoding::Utf8Bom, Encoding::Utf16Le, Encoding::Utf16Be] {
            round_trip("Grüße, 世界 🙂\r\nline two\r\n", enc);
        }
        // Plain ASCII without a BOM reads as UTF-8.
        round_trip("just ascii\n", Encoding::Utf8);
    }

    #[test]
    fn utf16_without_a_bom_is_recognised() {
        let le: Vec<u8> = "hello world, this is UTF-16".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let be: Vec<u8> = "hello world, this is UTF-16".encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert_eq!(decode(&le).encoding, Encoding::Utf16Le);
        assert_eq!(decode(&be).encoding, Encoding::Utf16Be);
        assert_eq!(decode(&be).text, "hello world, this is UTF-16");
        // One zero byte in an otherwise ASCII file is not UTF-16.
        assert_eq!(decode(b"abc\0defghij").encoding, Encoding::Utf8);
    }

    #[test]
    fn invalid_utf8_is_the_ansi_code_page() {
        // "café" in Windows-1252 (and most ANSI code pages): 0xE9 alone is not UTF-8.
        let d = decode(b"caf\xE9\r\n");
        assert_eq!(d.encoding, Encoding::Ansi);
        if unsafe { GetACP() } == 1252 {
            assert_eq!(d.text, "café\r\n");
            assert_eq!(encode(&d.text, Encoding::Ansi).unwrap(), b"caf\xE9\r\n");
        }
        // A character the code page has no byte for is reported, with the rest still written.
        let lossy = encode("a🙂b", Encoding::Ansi).unwrap_err();
        assert_eq!(lossy.bytes.first(), Some(&b'a'));
        assert_eq!(lossy.bytes.last(), Some(&b'b'));
    }

    #[test]
    fn line_endings_are_found_and_mixtures_noticed() {
        assert_eq!(line_ending("a\r\nb\r\n"), (LineEnding::Crlf, false));
        assert_eq!(line_ending("a\nb\n"), (LineEnding::Lf, false));
        assert_eq!(line_ending("a\rb\r"), (LineEnding::Cr, false));
        assert_eq!(line_ending("no breaks"), (LineEnding::Crlf, false));
        assert_eq!(line_ending("a\nb\nc\r\n"), (LineEnding::Lf, true));
        let d = decode(b"one\ntwo\n");
        assert_eq!((d.eol, d.mixed), (LineEnding::Lf, false));
    }

    #[test]
    fn a_file_can_be_read_as_another_encoding() {
        // UTF-8 bytes read as ANSI and back: what "Reopen with" does for a guess gone wrong.
        let d = decode_as("é".as_bytes(), Encoding::Utf8);
        assert_eq!(d.text, "é");
        let le = decode_as(&[0xFF, 0xFE, b'h', 0, b'i', 0], Encoding::Utf16Le);
        assert_eq!((le.text.as_str(), le.encoding), ("hi", Encoding::Utf16Le));
        assert_eq!(decode_as(b"ab", Encoding::Ansi).text, "ab");
    }

    #[test]
    fn odd_utf16_is_read_with_a_replacement() {
        assert_eq!(decode(&[0xFF, 0xFE, b'a', 0, b'b']).text, "a\u{FFFD}");
    }
}
