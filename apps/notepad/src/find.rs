//! Find and replace: plain text or a regular expression, with or without matching case and whole
//! words. A match never spans a line break (the text is searched a line at a time, which keeps a
//! search through tens of megabytes quick and its memory flat).

use crate::history::Edit;
use crate::text::{Buffer, Pos};
use regex::{Regex, RegexBuilder};
use std::ops::Range;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    pub text: String,
    pub match_case: bool,
    pub whole_word: bool,
    pub regex: bool,
}

/// A query ready to search with.
#[derive(Clone, Debug)]
pub struct Matcher {
    re: Regex,
    whole_word: bool,
    regex: bool,
}

impl Matcher {
    /// None for an empty query; the regular expression's error for a bad one.
    pub fn new(q: &Query) -> Result<Option<Self>, String> {
        if q.text.is_empty() {
            return Ok(None);
        }
        let pattern = if q.regex { q.text.clone() } else { regex::escape(&q.text) };
        let re = RegexBuilder::new(&pattern)
            .case_insensitive(!q.match_case)
            .multi_line(true)
            .size_limit(1 << 24)
            .build()
            .map_err(|e| match e {
                regex::Error::Syntax(s) => s.lines().last().unwrap_or("Not a valid regular expression").trim().to_owned(),
                other => other.to_string(),
            })?;
        Ok(Some(Self { re, whole_word: q.whole_word, regex: q.regex }))
    }

    /// The matches in one line, in order, never empty ones.
    fn in_line<'a>(&'a self, line: &'a str) -> impl Iterator<Item = Range<usize>> + 'a {
        self.re
            .find_iter(line)
            .map(|m| m.range())
            .filter(move |r| !r.is_empty() && (!self.whole_word || is_whole_word(line, r)))
    }

    /// The matches in `line`, to mark on screen.
    pub fn matches_in(&self, line: &str) -> Vec<Range<usize>> {
        self.in_line(line).collect()
    }

    /// The first match at or after `from`, wrapping round to the top; with `back`, the last one
    /// that ends at or before `from`, wrapping round to the bottom.
    pub fn find(&self, buf: &Buffer, from: Pos, back: bool) -> Option<Range<Pos>> {
        let n = buf.line_count();
        let from = buf.clamp(from);
        if !back {
            for k in 0..=n {
                let line_no = (from.line + k) % n;
                let line = buf.line(line_no);
                let found = self.in_line(line).find(|r| k > 0 || r.start >= from.col);
                if let Some(r) = found {
                    return Some(Pos::new(line_no, r.start)..Pos::new(line_no, r.end));
                }
            }
        } else {
            for k in 0..=n {
                let line_no = (from.line + n - k % n) % n;
                let line = buf.line(line_no);
                let found = self.in_line(line).filter(|r| k > 0 || r.end <= from.col).last();
                if let Some(r) = found {
                    return Some(Pos::new(line_no, r.start)..Pos::new(line_no, r.end));
                }
            }
        }
        None
    }

    /// How many matches there are, up to `cap`, and which of them `current` is (1-based).
    pub fn count(&self, buf: &Buffer, current: Option<&Range<Pos>>, cap: usize) -> (usize, Option<usize>) {
        let mut n = 0;
        let mut index = None;
        for (line_no, line) in buf.lines().enumerate() {
            for r in self.in_line(line) {
                n += 1;
                if current.is_some_and(|c| c.start == Pos::new(line_no, r.start) && c.end == Pos::new(line_no, r.end)) {
                    index = Some(n);
                }
                if n >= cap {
                    return (n, index);
                }
            }
        }
        (n, index)
    }

    /// Whether `r` is exactly a match (Replace replaces the selection only when it is one).
    pub fn is_match(&self, buf: &Buffer, r: &Range<Pos>) -> bool {
        r.start.line == r.end.line
            && self.in_line(buf.line(r.start.line)).any(|m| m.start == r.start.col && m.end == r.end.col)
    }

    /// What the match `r` is replaced with: `with` as it is for plain text, with `$1` and `${name}`
    /// filled in for a regular expression.
    pub fn replacement(&self, buf: &Buffer, r: &Range<Pos>, with: &str) -> String {
        let with = unescape(with, self.regex);
        if !self.regex {
            return with;
        }
        let line = buf.line(r.start.line);
        match self.re.captures_at(line, r.start.col) {
            Some(caps) if caps.get(0).is_some_and(|m| m.start() == r.start.col) => {
                let mut out = String::new();
                caps.expand(&with, &mut out);
                out
            }
            _ => with,
        }
    }

    /// Every match replaced with `with`, as edits made to `buf` from the last match back (so each
    /// is at the place it was found), ready to record as one undo step. Returns the edits.
    pub fn replace_all(&self, buf: &mut Buffer, with: &str) -> Vec<Edit> {
        // Every replacement is worked out on the text as it was, before any is made.
        let mut found: Vec<(Range<Pos>, String)> = Vec::new();
        for (line_no, line) in buf.lines().enumerate() {
            for r in self.in_line(line) {
                let r = Pos::new(line_no, r.start)..Pos::new(line_no, r.end);
                let inserted = self.replacement(buf, &r, with);
                found.push((r, inserted));
            }
        }
        let mut edits = Vec::with_capacity(found.len());
        for (r, inserted) in found.into_iter().rev() {
            let e = Edit { at: r.start, removed: buf.slice(r.clone()), inserted };
            e.apply(buf);
            edits.push(e);
        }
        edits
    }
}

/// `\n` and `\t` in a replacement are a line break and a tab (with regular expressions, as most
/// editors read them).
fn unescape(with: &str, regex: bool) -> String {
    if !regex || !with.contains('\\') {
        return with.to_owned();
    }
    let mut out = String::with_capacity(with.len());
    let mut chars = with.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Whether `r` in `line` is not part of a longer word on either side.
fn is_whole_word(line: &str, r: &Range<usize>) -> bool {
    let before = line[..r.start].chars().next_back();
    let after = line[r.end..].chars().next();
    let first = line[r.start..r.end].chars().next();
    let last = line[r.start..r.end].chars().next_back();
    let edge_ok = |inside: Option<char>, outside: Option<char>| match (inside, outside) {
        (Some(i), Some(o)) => !(is_word_char(i) && is_word_char(o)),
        _ => true,
    };
    edge_ok(first, before) && edge_ok(last, after)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(text: &str) -> Query {
        Query { text: text.into(), ..Default::default() }
    }

    fn m(query: Query) -> Matcher {
        Matcher::new(&query).unwrap().unwrap()
    }

    fn p(line: usize, col: usize) -> Pos {
        Pos::new(line, col)
    }

    #[test]
    fn finds_forward_and_back_and_wraps() {
        let buf = Buffer::from_text("Cat cat\ncatalogue\nno");
        let any = m(q("cat"));
        assert_eq!(any.find(&buf, p(0, 0), false), Some(p(0, 0)..p(0, 3)));
        assert_eq!(any.find(&buf, p(0, 1), false), Some(p(0, 4)..p(0, 7)));
        assert_eq!(any.find(&buf, p(1, 1), false), Some(p(0, 0)..p(0, 3)), "wraps to the top");
        assert_eq!(any.find(&buf, p(1, 0), true), Some(p(0, 4)..p(0, 7)));
        assert_eq!(any.find(&buf, p(0, 0), true), Some(p(1, 0)..p(1, 3)), "wraps to the bottom");
        assert_eq!(any.count(&buf, Some(&(p(0, 4)..p(0, 7))), 100), (3, Some(2)));
        assert!(Matcher::new(&q("")).unwrap().is_none());
        assert_eq!(m(q("zzz")).find(&buf, p(0, 0), false), None);
    }

    #[test]
    fn case_and_whole_words() {
        let buf = Buffer::from_text("Cat cat\ncatalogue");
        let cased = m(Query { match_case: true, ..q("cat") });
        assert_eq!(cased.count(&buf, None, 100).0, 2);
        let word = m(Query { whole_word: true, ..q("cat") });
        assert_eq!(word.count(&buf, None, 100).0, 2);
        assert_eq!(word.find(&buf, p(0, 5), false), Some(p(0, 0)..p(0, 3)), "catalogue is skipped");
        // A query that starts or ends in a symbol is a whole word next to anything there.
        assert!(is_whole_word("a.b", &(1..2)));
        assert!(!is_whole_word("abc", &(1..2)));
    }

    #[test]
    fn regular_expressions_and_their_errors() {
        let mut buf = Buffer::from_text("width=10\nheight=200");
        let re = m(Query { regex: true, ..q(r"(\w+)=(\d+)") });
        let first = re.find(&buf, p(0, 0), false).unwrap();
        assert!(re.is_match(&buf, &first));
        assert_eq!(re.replacement(&buf, &first, "$2 ${1}"), "10 width");
        let edits = re.replace_all(&mut buf, r"$1:\t$2");
        assert_eq!(edits.len(), 2);
        assert_eq!(buf.joined("\n"), "width:\t10\nheight:\t200");
        assert!(Matcher::new(&Query { regex: true, ..q("(") }).is_err());
        // Anchors work per line.
        let start = m(Query { regex: true, ..q("^h") });
        assert_eq!(start.count(&buf, None, 100).0, 1);
        // An empty match is never one.
        assert_eq!(m(Query { regex: true, ..q("x*") }).count(&buf, None, 100).0, 0);
    }

    #[test]
    fn replace_all_is_undone_in_one_go() {
        let mut buf = Buffer::from_text("a.b.c\n.");
        let dot = m(q("."));
        assert!(!dot.is_match(&buf, &(p(0, 0)..p(0, 1))), "plain text: a dot is a dot");
        let edits = dot.replace_all(&mut buf, "\\n");
        assert_eq!(buf.joined("\n"), "a\\nb\\nc\n\\n");
        for e in edits.iter().rev() {
            e.revert(&mut buf);
        }
        assert_eq!(buf.joined("\n"), "a.b.c\n.");
        let line_breaks = m(Query { regex: true, ..q(r"\.") });
        line_breaks.replace_all(&mut buf, "\\n");
        assert_eq!(buf.joined("\n"), "a\nb\nc\n\n");
    }
}
