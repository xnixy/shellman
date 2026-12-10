//! Run mode (Win+R): the launcher as Windows' Run box. A program, a path, a URL, a `shell:` or
//! `ms-settings:` link, or a command with arguments, with environment variables expanded
//! (`parse`, pure); started, or told why not, by `launch` on a worker. While typing, rows under
//! the line suggest commands run before (the history, `launcher-run.json` in the settings folder)
//! and the files and folders a path being typed can go on to (`Completer`, on a worker of its own).

pub mod launch;
pub mod parse;

use shellman_gpui::wake::Waker;
use std::path::Path;
use std::sync::mpsc::{channel, Receiver, Sender};

/// History rows and path rows shown at most.
const HISTORY_ROWS: usize = 6;
const PATH_ROWS: usize = 12;

/// What a run-mode row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The line as typed.
    Typed,
    /// A command run before.
    History,
    Folder,
    File,
}

/// One run-mode row: the command it runs (or the text Tab puts in the line) and what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub text: String,
    pub kind: Kind,
}

/// A path the line can go on to: the line completed with it, and whether it is a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PathHit {
    pub text: String,
    pub folder: bool,
}

/// The rows for `typed`: the line itself first (when there is one), then the history's, then
/// the paths', each command once (case ignored).
pub fn rows(typed: &str, history: &[String], paths: &[PathHit]) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut push = |text: &str, kind: Kind, out: &mut Vec<Row>| {
        let key = text.trim().to_lowercase();
        if key.is_empty() || seen.contains(&key) {
            return;
        }
        seen.push(key);
        out.push(Row { text: text.to_owned(), kind });
    };
    push(typed.trim(), Kind::Typed, &mut out);
    for h in parse::history_matches(history, typed, HISTORY_ROWS) {
        push(h, Kind::History, &mut out);
    }
    for p in paths.iter().filter(|p| starts_with_nocase(&p.text, typed)).take(PATH_ROWS) {
        push(&p.text, if p.folder { Kind::Folder } else { Kind::File }, &mut out);
    }
    out
}

fn starts_with_nocase(text: &str, prefix: &str) -> bool {
    text.to_lowercase().starts_with(&prefix.to_lowercase())
}

/// The files and folders in `dir` whose names start with `partial` (case ignored), names only,
/// in name order, at most `limit`. Hidden ones only when `partial` starts with a dot.
pub fn list(dir: &Path, partial: &str, limit: usize) -> Vec<(String, bool)> {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let want = partial.to_lowercase();
    let show_hidden = partial.starts_with('.');
    let mut out: Vec<(String, bool)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            if !name.to_lowercase().starts_with(&want) {
                return None;
            }
            let meta = e.metadata().ok()?;
            if meta.file_attributes() & HIDDEN != 0 && !show_hidden {
                return None;
            }
            Some((name, meta.is_dir()))
        })
        .collect();
    out.sort_by_key(|(n, _)| n.to_lowercase());
    out.truncate(limit);
    out
}

/// Path completions for a line: where the line can go on to, as whole lines.
pub fn complete(typed: &str) -> Vec<PathHit> {
    let Some(at) = parse::path_split(typed) else { return Vec::new() };
    let (folder, partial) = typed.split_at(at);
    let dir = parse::expand_env(folder.trim_start_matches('"'));
    // A relative path starts in the user's folder, as the run itself does.
    let dir = launch::home().join(dir);
    list(&dir, partial, PATH_ROWS)
        .into_iter()
        .map(|(name, is_dir)| PathHit { text: format!("{folder}{name}{}", if is_dir { "\\" } else { "" }), folder: is_dir })
        .collect()
}

/// Finds path completions on a worker of its own, so a slow drive never holds a keystroke up.
/// Only the newest line asked for is looked at.
pub struct Completer {
    ask: Sender<String>,
    answers: Receiver<(String, Vec<PathHit>)>,
    /// The newest answer: the line it is for, and its paths.
    pub last: (String, Vec<PathHit>),
}

impl Completer {
    pub fn new(wake: Waker) -> Self {
        let (ask, asked) = channel::<String>();
        let (answer, answers) = channel();
        let _ = std::thread::Builder::new().name("run completions".into()).spawn(move || {
            while let Ok(mut typed) = asked.recv() {
                while let Ok(newer) = asked.try_recv() {
                    typed = newer;
                }
                let hits = complete(&typed);
                if answer.send((typed, hits)).is_err() {
                    return;
                }
                wake.wake();
            }
        });
        Self { ask, answers, last: (String::new(), Vec::new()) }
    }

    pub fn ask(&self, typed: &str) {
        let _ = self.ask.send(typed.to_owned());
    }

    /// Take in answers that came; true when one did.
    pub fn poll(&mut self) -> bool {
        let mut any = false;
        while let Ok(a) = self.answers.try_recv() {
            self.last = a;
            any = true;
        }
        any
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(text: &str, folder: bool) -> PathHit {
        PathHit { text: text.into(), folder }
    }

    #[test]
    fn the_line_comes_first_then_history_then_paths_each_once() {
        let history: Vec<String> = [r"C:\Tools\", "cmd /k ver"].map(String::from).into();
        let paths = [hit(r"C:\Tools\", true), hit(r"C:\Temp\", true), hit(r"C:\tmp.txt", false), hit(r"D:\x", false)];
        let r = rows(r"C:\T", &history, &paths);
        let texts: Vec<(&str, Kind)> = r.iter().map(|r| (r.text.as_str(), r.kind)).collect();
        assert_eq!(
            texts,
            [(r"C:\T", Kind::Typed), (r"C:\Tools\", Kind::History), (r"C:\Temp\", Kind::Folder), (r"C:\tmp.txt", Kind::File)]
        );
        // Nothing typed: the newest commands.
        let r = rows("", &history, &[]);
        assert_eq!(r.iter().map(|r| r.kind).collect::<Vec<_>>(), [Kind::History, Kind::History]);
    }

    #[test]
    fn paths_complete_from_the_disk() {
        let dir = std::env::temp_dir().join(format!("shellman-complete-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Alpha")).unwrap();
        std::fs::write(dir.join("alpine.txt"), b"").unwrap();
        std::fs::write(dir.join("beta.txt"), b"").unwrap();
        let line = format!("{}\\al", dir.display());
        let hits = complete(&line);
        assert_eq!(hits, [hit(&format!("{}\\Alpha\\", dir.display()), true), hit(&format!("{}\\alpine.txt", dir.display()), false)]);
        // Quoted, the quote stays in the completed line.
        let quoted = complete(&format!("\"{}\\b", dir.display()));
        assert_eq!(quoted, [hit(&format!("\"{}\\beta.txt", dir.display()), false)]);
        assert!(complete("notepad").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
