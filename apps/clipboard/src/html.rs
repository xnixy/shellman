//! The plain text of a copy that came as HTML alone (`HTML Format` with no `CF_UNICODETEXT`), so
//! it can still be listed, searched and pasted as plain text. Browsers give both; some programs
//! give only the HTML.

/// The text of a `HTML Format` clipboard block: the fragment its header points at (or, without
/// one, everything from the first tag), with the tags taken out, the usual entities decoded and
/// the white space collapsed as a browser would. Line breaks come from `<br>` and block ends.
pub fn text(cf_html: &[u8]) -> String {
    let all = String::from_utf8_lossy(cf_html);
    let fragment = fragment(&all).unwrap_or_else(|| all.find('<').map_or(&all[..], |i| &all[i..]));
    strip(fragment)
}

/// The part between `StartFragment:` and `EndFragment:`, which are byte offsets into the block.
fn fragment(all: &str) -> Option<&str> {
    let offset = |key: &str| -> Option<usize> {
        let at = all.find(key)? + key.len();
        let digits: String = all[at..].chars().take_while(|c| c.is_ascii_digit()).collect();
        digits.parse().ok()
    };
    let (start, end) = (offset("StartFragment:")?, offset("EndFragment:")?);
    (start <= end).then(|| all.get(start..end)).flatten()
}

fn strip(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    let mut skipping: Option<&str> = None;
    while !rest.is_empty() {
        if let Some(lt) = rest.find('<') {
            if skipping.is_none() {
                push_text(&mut out, &rest[..lt]);
            }
            let after = &rest[lt + 1..];
            let Some(gt) = after.find('>') else { break };
            let tag = after[..gt].trim();
            rest = &after[gt + 1..];
            let closing = tag.starts_with('/');
            let name: String = tag
                .trim_start_matches('/')
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
                .to_ascii_lowercase();
            if let Some(skip) = skipping {
                if closing && name == skip {
                    skipping = None;
                }
                continue;
            }
            match name.as_str() {
                "script" | "style" | "head" | "title" if !closing => {
                    skipping = Some(match name.as_str() {
                        "script" => "script",
                        "style" => "style",
                        "head" => "head",
                        _ => "title",
                    })
                }
                "br" => newline(&mut out),
                "p" | "div" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "pre" | "blockquote" | "table"
                | "ul" | "ol"
                    if closing =>
                {
                    newline(&mut out)
                }
                "td" | "th" if closing => out.push('\t'),
                _ => {}
            }
        } else {
            if skipping.is_none() {
                push_text(&mut out, rest);
            }
            break;
        }
    }
    out.lines().map(|l| l.trim_matches(|c| c == ' ' || c == '\t')).collect::<Vec<_>>().join("\n").trim().to_string()
}

/// Text between tags: entities decoded, runs of white space made one space.
fn push_text(out: &mut String, raw: &str) {
    for c in decode(raw).chars() {
        let c = if c.is_whitespace() && c != '\u{a0}' { ' ' } else { c };
        if c == ' ' && (out.is_empty() || out.ends_with([' ', '\n'])) {
            continue;
        }
        out.push(if c == '\u{a0}' { ' ' } else { c });
    }
}

fn newline(out: &mut String) {
    while out.ends_with(' ') {
        out.pop();
    }
    out.push('\n');
}

fn decode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let end = rest.find(';').filter(|&e| e <= 10);
        let decoded = end.and_then(|e| entity(&rest[1..e]));
        match (end, decoded) {
            (Some(e), Some(c)) => {
                out.push(c);
                rest = &rest[e + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

fn entity(name: &str) -> Option<char> {
    if let Some(num) = name.strip_prefix('#') {
        let n = match num.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => num.parse().ok()?,
        };
        return char::from_u32(n);
    }
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block the way Windows' HTML Format lays it out, with real offsets.
    fn block(fragment: &str) -> Vec<u8> {
        let head = "Version:0.9\r\nStartHTML:0000000000\r\nEndHTML:0000000000\r\nStartFragment:0000000000\r\nEndFragment:0000000000\r\n";
        let pre = "<html><body>\r\n<!--StartFragment-->";
        let post = "<!--EndFragment-->\r\n</body></html>";
        let start_html = head.len();
        let start = start_html + pre.len();
        let end = start + fragment.len();
        let end_html = end + post.len();
        let head = head
            .replacen("StartHTML:0000000000", &format!("StartHTML:{start_html:010}"), 1)
            .replacen("EndHTML:0000000000", &format!("EndHTML:{end_html:010}"), 1)
            .replacen("StartFragment:0000000000", &format!("StartFragment:{start:010}"), 1)
            .replacen("EndFragment:0000000000", &format!("EndFragment:{end:010}"), 1);
        format!("{head}{pre}{fragment}{post}").into_bytes()
    }

    #[test]
    fn the_fragment_loses_its_tags() {
        let b = block("<b>Bold words</b> and <i>italic ones</i>, with a <a href=\"https://example.com\">link</a>.");
        assert_eq!(text(&b), "Bold words and italic ones, with a link.");
    }

    #[test]
    fn entities_and_white_space() {
        let b = block("  Fish &amp; chips\n   &lt;3 &#233;t&#xE9;&nbsp;x &bogus; ");
        assert_eq!(text(&b), "Fish & chips <3 été x &bogus;");
    }

    #[test]
    fn blocks_and_breaks_make_lines() {
        let b = block("<p>One</p><p>Two<br>Three</p><ul><li>a</li><li>b</li></ul><style>p{}</style>");
        assert_eq!(text(&b), "One\nTwo\nThree\na\nb");
    }

    #[test]
    fn a_picture_alone_has_no_text() {
        assert_eq!(text(&block("<img src=\"https://example.com/a.png\">")), "");
    }

    #[test]
    fn without_a_header_the_whole_block_is_read() {
        assert_eq!(text(b"<span>plain</span>"), "plain");
    }
}
