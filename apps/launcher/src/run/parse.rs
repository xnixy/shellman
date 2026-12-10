//! Reading what was typed in run mode, without touching the disk: environment variables
//! expanded, links told from commands, the ways a command line can split into a program and its
//! arguments, and what to suggest from the history.

/// `%NAME%` replaced by `var(NAME)`. A name `var` does not know, and a lone `%`, stay as typed,
/// as in Windows' Run box ("50% off" is left alone).
pub fn expand(text: &str, var: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%').filter(|&end| end > 0).and_then(|end| var(&after[..end]).map(|v| (end, v))) {
            Some((end, value)) => {
                out.push_str(&value);
                rest = &after[end + 1..];
            }
            None => {
                out.push('%');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// `expand` with this process's environment (names in any case, as Windows has them).
pub fn expand_env(text: &str) -> String {
    expand(text, |name| std::env::var(name).ok())
}

/// What a line typed in run mode is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Typed {
    /// Something with a scheme, handed to the shell as it is: a web address, a `shell:` place,
    /// an `ms-settings:` page, `mailto:`. A bare `www.` address gets `https://`.
    Link(String),
    /// A program, file or folder, perhaps with arguments: the ways to read it, best first.
    Command(Vec<(String, String)>),
}

/// Read an expanded line. None when there is nothing to run.
pub fn read(text: &str) -> Option<Typed> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if scheme(text).is_some() {
        return Some(Typed::Link(text.to_owned()));
    }
    if text.len() > 4 && text[..4].eq_ignore_ascii_case("www.") && !text.contains(char::is_whitespace) {
        return Some(Typed::Link(format!("https://{text}")));
    }
    Some(Typed::Command(candidates(text)))
}

/// The scheme of a link (`https`, `shell`, `ms-settings`): letters, digits, `+`, `.` and `-`
/// before the first colon, at least two of them, so a drive (`C:`) is not one.
pub fn scheme(text: &str) -> Option<&str> {
    let colon = text.find(':')?;
    let s = &text[..colon];
    let ok = s.len() >= 2
        && s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'));
    ok.then_some(s)
}

/// The ways `program arguments` can be read, best first: a quoted program and the rest; else
/// the whole line as one name (a path with spaces), then split at each run of spaces from the
/// left, so `notepad a.txt` is `notepad` with `a.txt`, and an unquoted
/// `C:\Program Files\App\app.exe -x` finds its program once the disk is asked.
pub fn candidates(text: &str) -> Vec<(String, String)> {
    let text = text.trim();
    if let Some(rest) = text.strip_prefix('"') {
        return match rest.find('"') {
            Some(end) => vec![(rest[..end].to_owned(), rest[end + 1..].trim().to_owned())],
            // An unclosed quote: the rest is the name.
            None => vec![(rest.to_owned(), String::new())],
        };
    }
    let mut out = vec![(text.to_owned(), String::new())];
    for (i, c) in text.char_indices() {
        if c.is_whitespace() && !text[..i].ends_with(char::is_whitespace) {
            out.push((text[..i].to_owned(), text[i..].trim().to_owned()));
        }
    }
    out
}

/// The name to name in an error: the program part of the shortest reading.
pub fn program_name(text: &str) -> String {
    let c = candidates(text);
    c.get(1).or(c.first()).map(|(f, _)| f.clone()).unwrap_or_default()
}

/// Where the name being typed starts, when the line is a path being typed: `C:\Users\an` gives
/// the index of `an`, so the folder is everything before it. None for a link, a bare name or a
/// drive with no separator yet.
pub fn path_split(text: &str) -> Option<usize> {
    let body = text.strip_prefix('"').unwrap_or(text);
    if scheme(body).is_some() || body.contains('"') {
        return None;
    }
    let at = body.rfind(['\\', '/'])? + 1;
    Some(at + (text.len() - body.len()))
}

/// Commands from the history for what is typed, newest first: those it starts with, then those
/// containing it; the line itself is left out (it is the first row anyway). With nothing typed,
/// the newest commands.
pub fn history_matches<'a>(history: &'a [String], typed: &str, limit: usize) -> Vec<&'a str> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return history.iter().take(limit).map(String::as_str).collect();
    }
    let (mut starts, mut inside) = (Vec::new(), Vec::new());
    for h in history {
        let lower = h.to_lowercase();
        if lower == typed {
            continue;
        }
        if lower.starts_with(&typed) {
            starts.push(h.as_str());
        } else if lower.contains(&typed) {
            inside.push(h.as_str());
        }
    }
    starts.extend(inside);
    starts.truncate(limit);
    starts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(name: &str) -> Option<String> {
        match name.to_ascii_uppercase().as_str() {
            "USERPROFILE" => Some(r"C:\Users\x".into()),
            "PROGRAMFILES(X86)" => Some(r"C:\Program Files (x86)".into()),
            "EMPTY" => Some(String::new()),
            _ => None,
        }
    }

    #[test]
    fn expands_known_variables_in_any_case() {
        assert_eq!(expand(r"%USERPROFILE%\Documents", vars), r"C:\Users\x\Documents");
        assert_eq!(expand(r"%userprofile%\a %ProgramFiles(x86)%", vars), r"C:\Users\x\a C:\Program Files (x86)");
        assert_eq!(expand("a%EMPTY%b", vars), "ab");
    }

    #[test]
    fn leaves_unknown_names_and_lone_percents_alone() {
        assert_eq!(expand("%NOPE%", vars), "%NOPE%");
        assert_eq!(expand("50% off", vars), "50% off");
        assert_eq!(expand("%%", vars), "%%");
        // An unknown name does not swallow the start of a known one after it.
        assert_eq!(expand(r"%a %USERPROFILE%", vars), r"%a C:\Users\x");
        assert_eq!(expand("trailing %", vars), "trailing %");
        assert_eq!(expand("", vars), "");
    }

    #[test]
    fn links_go_to_the_shell_as_typed() {
        assert_eq!(read("https://example.org/a b"), Some(Typed::Link("https://example.org/a b".into())));
        assert_eq!(read("shell:startup"), Some(Typed::Link("shell:startup".into())));
        assert_eq!(read("ms-settings:display"), Some(Typed::Link("ms-settings:display".into())));
        assert_eq!(read("mailto:a@b.c"), Some(Typed::Link("mailto:a@b.c".into())));
        assert_eq!(read("www.example.org"), Some(Typed::Link("https://www.example.org".into())));
        assert_eq!(read("   "), None);
    }

    #[test]
    fn a_drive_is_not_a_scheme() {
        assert_eq!(scheme(r"C:\Windows"), None);
        assert_eq!(scheme("notepad c:x"), None, "a space before the colon");
        assert_eq!(scheme("ms-settings:"), Some("ms-settings"));
        assert!(matches!(read(r"C:\Windows"), Some(Typed::Command(_))));
    }

    #[test]
    fn commands_split_every_way_best_first() {
        assert_eq!(candidates("notepad"), [("notepad".into(), String::new())]);
        assert_eq!(
            candidates("notepad  a b.txt"),
            [
                ("notepad  a b.txt".to_owned(), String::new()),
                ("notepad".into(), "a b.txt".into()),
                ("notepad  a".into(), "b.txt".into()),
            ]
        );
        assert_eq!(candidates(r#""C:\Program Files\x.exe" -a b"#), [(r"C:\Program Files\x.exe".to_owned(), "-a b".to_owned())]);
        assert_eq!(candidates(r#""C:\Pro"#), [(r"C:\Pro".to_owned(), String::new())], "an unclosed quote");
    }

    #[test]
    fn errors_name_the_program() {
        assert_eq!(program_name("frobnicate --all now"), "frobnicate");
        assert_eq!(program_name(r"C:\nope\x.exe"), r"C:\nope\x.exe");
        assert_eq!(program_name(r#""C:\a b\x.exe" -q"#), r"C:\a b\x.exe");
    }

    #[test]
    fn paths_split_at_their_last_separator() {
        assert_eq!(path_split(r"C:\Users\an"), Some(9));
        assert_eq!(path_split(r"C:\"), Some(3));
        assert_eq!(path_split(r#""C:\Program Files\Mi"#), Some(18));
        assert_eq!(path_split(r"%USERPROFILE%\Doc"), Some(14));
        assert_eq!(path_split(r"\\server\share\x"), Some(15));
        assert_eq!(path_split("./src/ma"), Some(6));
        assert_eq!(path_split("notepad"), None);
        assert_eq!(path_split("C:"), None);
        assert_eq!(path_split("https://example.org/a"), None);
    }

    #[test]
    fn history_suggests_starts_then_insides() {
        let h: Vec<String> = ["cmd /k ver", "notepad", "regedit", "C:\\tools\\edit.exe", "Notepad++"].map(String::from).into();
        assert_eq!(history_matches(&h, "", 3), ["cmd /k ver", "notepad", "regedit"]);
        assert_eq!(history_matches(&h, "NOTE", 9), ["notepad", "Notepad++"]);
        assert_eq!(history_matches(&h, "edit", 9), ["regedit", "C:\\tools\\edit.exe"]);
        assert_eq!(history_matches(&h, "notepad", 9), ["Notepad++"], "the line itself is left out");
        assert!(history_matches(&h, "zzz", 9).is_empty());
    }
}
