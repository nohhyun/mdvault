//! Reading and writing link destinations.

use crate::LinkStyle;
use std::ops::Range;

/// True for destinations with a URL scheme (`https:`, `mailto:`) or a leading `//`.
pub fn is_external(dest: &str) -> bool {
    if dest.starts_with("//") {
        return true;
    }
    let Some(colon) = dest.find(':') else {
        return false;
    };
    let scheme = &dest[..colon];
    scheme.len() >= 2
        && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
        && scheme
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}

/// Writes a path the way `style` needs it. `None` if that style can't express the path.
pub fn encode_path(style: LinkStyle, bracketed: bool, path: &str) -> Option<String> {
    if path.contains(['\n', '\r']) {
        return None;
    }
    if style.is_wiki() {
        let bad = path.contains(['|', '#', '[', ']', '\\']);
        return (!bad).then(|| path.to_owned());
    }
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        let escape = match c {
            '%' | '#' | '?' | '&' | '<' | '>' | '\\' | '|' | '`' | '[' | ']' => true,
            ' ' | '(' | ')' => !bracketed,
            c => c.is_ascii_control(),
        };
        if escape {
            out.push_str(&format!("%{:02X}", c as u32));
        } else {
            out.push(c);
        }
    }
    Some(out)
}

/// Decodes `%20`-style escapes. Text that isn't a valid escape is kept as written.
pub(crate) fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push(h << 4 | l);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_owned())
}

/// Finds the destination in source text that starts just after `](` or `]:`.
/// Returns its range and whether it was written in angle brackets.
pub(crate) fn scan_destination(src: &str, from: usize) -> Option<(Range<usize>, bool)> {
    let bytes = src.as_bytes();
    let mut i = from;
    while i < bytes.len() && bytes[i].is_ascii_whitespace() {
        i += 1;
    }
    if bytes.get(i) == Some(&b'<') {
        let start = i + 1;
        i = start;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 1,
                b'>' => return Some((start..i, true)),
                b'\n' => return None,
                _ => {}
            }
            i += 1;
        }
        return None;
    }
    let start = i;
    let mut depth = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' if bytes.get(i + 1).is_some_and(u8::is_ascii_punctuation) => i += 1,
            b'(' => depth += 1,
            b')' if depth == 0 => break,
            b')' => depth -= 1,
            b if b.is_ascii_whitespace() => break,
            _ => {}
        }
        i += 1;
    }
    Some((start..i.min(bytes.len()), false))
}

/// Length of the part before `#`, ignoring the `#` in entities such as `&#39;`.
pub(crate) fn path_len(raw: &str) -> usize {
    let bytes = raw.as_bytes();
    (0..bytes.len())
        .find(|&i| bytes[i] == b'#' && (i == 0 || bytes[i - 1] != b'&'))
        .unwrap_or(bytes.len())
}
