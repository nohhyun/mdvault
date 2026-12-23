use crate::index::{Index, Note};
use crate::resolve::key;
use crate::{NoteMatches, SearchResult, Snippet};
use mdvault_storage::{FileKind, RelPath};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use rayon::prelude::*;
use regex::RegexBuilder;
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use unicode_normalization::UnicodeNormalization;

const MOST_LINES: usize = 500;
const MOST_LINES_PER_NOTE: usize = 50;
/// Characters shown around a match in a long line.
const CONTEXT: usize = 80;

/// Line starts, for turning byte positions into lines.
pub struct Lines(Vec<usize>);

impl Lines {
    pub fn new(text: &str) -> Self {
        let breaks = text
            .bytes()
            .enumerate()
            .filter(|(_, b)| *b == b'\n')
            .map(|(i, _)| i + 1);
        Self(std::iter::once(0).chain(breaks).collect())
    }

    /// 1-based.
    pub fn number(&self, at: usize) -> usize {
        self.0.partition_point(|&start| start <= at)
    }
}

pub fn snippet(text: &str, lines: &Lines, found: Range<usize>) -> Snippet {
    let line = lines.number(found.start);
    line_snippet(text, line, lines.0[line - 1], found)
}

fn line_snippet(text: &str, line: usize, start: usize, found: Range<usize>) -> Snippet {
    let end = text[start..].find('\n').map_or(text.len(), |i| start + i);
    let found = found.start..found.end.min(end).max(found.start);
    let back = |s: &str| {
        s.char_indices()
            .rev()
            .nth(CONTEXT - 1)
            .map_or(0, |(i, _)| i)
    };
    let ahead = |s: &str| {
        s.char_indices()
            .nth(CONTEXT * 2)
            .map_or(s.len(), |(i, _)| i)
    };
    let from = start + back(&text[start..found.start]);
    let to = found.end + ahead(&text[found.end..end]);
    let before = text[from..found.start].trim_start();
    let after = text[found.end..to].trim_end();
    let cut = if from > start { "…" } else { "" };
    let units = |s: &str| s.encode_utf16().count() as u32;
    let first = units(cut) + units(before);
    Snippet {
        line: line as u32,
        text: format!("{cut}{before}{}{after}", &text[found.clone()]),
        start: first,
        end: first + units(&text[found]),
    }
}

/// Finds `query` as written, ignoring case. `None` if `cancelled` before finishing.
/// `load` reads the text of notes too long to keep in memory.
pub fn full_text(
    notes: &[(RelPath, Arc<Note>)],
    query: &str,
    cancelled: &(dyn Fn() -> bool + Sync),
    load: &(dyn Fn(&RelPath) -> Option<String> + Sync),
) -> Option<SearchResult> {
    let query: String = query.trim().nfc().collect();
    if query.is_empty() {
        return Some(SearchResult::default());
    }
    let pattern = RegexBuilder::new(&regex::escape(&query))
        .case_insensitive(true)
        .build();
    let Ok(pattern) = pattern else {
        return Some(SearchResult::default());
    };
    let total = AtomicUsize::new(0);
    let more = AtomicUsize::new(0);
    let mut found: Vec<NoteMatches> = notes
        .par_iter()
        .filter_map(|(path, note)| {
            if cancelled() {
                return None;
            }
            if total.load(Ordering::Relaxed) >= MOST_LINES {
                more.store(1, Ordering::Relaxed);
                return None;
            }
            let loaded;
            let text = match &note.text {
                Some(text) => &**text,
                None if note.is_text => {
                    loaded = load(path)?;
                    &loaded
                }
                None => return None,
            };
            let lines = matching_lines(text, &pattern);
            if lines.is_empty() {
                return None;
            }
            if lines.len() == MOST_LINES_PER_NOTE {
                more.store(1, Ordering::Relaxed);
            }
            total.fetch_add(lines.len(), Ordering::Relaxed);
            Some(NoteMatches {
                path: path.to_string(),
                lines,
            })
        })
        .collect();
    if cancelled() {
        return None;
    }
    let mut left = MOST_LINES;
    found.retain_mut(|note| {
        if note.lines.len() > left {
            note.lines.truncate(left);
            more.store(1, Ordering::Relaxed);
        }
        left -= note.lines.len();
        !note.lines.is_empty()
    });
    Some(SearchResult {
        notes: found,
        more: more.into_inner() > 0,
        skipped: 0,
    })
}

fn matching_lines(text: &str, pattern: &regex::Regex) -> Vec<Snippet> {
    let mut out = Vec::new();
    let (mut at, mut line, mut counted) = (0, 1, 0);
    while let Some(found) = pattern.find_at(text, at) {
        let start = text[..found.start()].rfind('\n').map_or(0, |i| i + 1);
        line += text.as_bytes()[counted..start]
            .iter()
            .filter(|b| **b == b'\n')
            .count();
        counted = start;
        out.push(line_snippet(text, line, start, found.range()));
        if out.len() == MOST_LINES_PER_NOTE {
            break;
        }
        // One match per line.
        match text[found.end()..].find('\n') {
            Some(i) => at = found.end() + i + 1,
            None => break,
        }
    }
    out
}

/// Fuzzy search in file paths, best first. `recent` holds the last opened files, newest first.
pub fn by_path(index: &Index, query: &str, recent: &[RelPath], limit: usize) -> Vec<RelPath> {
    let files: Vec<&RelPath> = index
        .files
        .values()
        .filter(|f| f.kind != FileKind::Folder)
        .map(|f| &f.path)
        .collect();
    if query.trim().is_empty() {
        let known = recent.iter().filter(|p| index.files.contains_key(*p));
        let rest = index.notes.keys().filter(|p| !recent.contains(p));
        return known.chain(rest).take(limit).cloned().collect();
    }
    let query: String = query.nfc().collect();
    let pattern = Pattern::parse(&query, CaseMatching::Ignore, Normalization::Smart);
    let mut scored: Vec<(u32, &RelPath)> = files
        .par_chunks(1024)
        .flat_map_iter(|chunk| {
            let mut matcher = Matcher::new(Config::DEFAULT.match_paths());
            let mut buffer = Vec::new();
            let mut out = Vec::new();
            for path in chunk {
                let composed;
                let text = if unicode_normalization::is_nfc(path.as_str()) {
                    path.as_str()
                } else {
                    composed = path.as_str().nfc().collect::<String>();
                    &composed
                };
                let Some(score) = pattern.score(Utf32Str::new(text, &mut buffer), &mut matcher)
                else {
                    continue;
                };
                out.push((score + bonus(index, path, &query, recent), *path));
            }
            out
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(a.1.as_str().len().cmp(&b.1.as_str().len()))
            .then(a.1.cmp(b.1))
    });
    scored
        .into_iter()
        .take(limit)
        .map(|(_, path)| path.clone())
        .collect()
}

fn bonus(index: &Index, path: &RelPath, query: &str, recent: &[RelPath]) -> u32 {
    let mut bonus = 0;
    // Vaults can hold far more photos than notes.
    if index.notes.contains_key(path) {
        bonus += 20;
    }
    if let Some(at) = recent.iter().position(|p| p == path) {
        bonus += 30u32.saturating_sub(at as u32);
    }
    if key(path.name()).starts_with(&key(query)) {
        bonus += 40;
    }
    bonus
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_mark_the_match_in_utf16() {
        let text = "one\n  😀 여행 Plan here  \r\nthree";
        let at = text.find("Plan").unwrap();
        let s = snippet(text, &Lines::new(text), at..at + 4);
        assert_eq!((s.line, s.text.as_str()), (2, "😀 여행 Plan here"));
        let units: Vec<u16> = s.text.encode_utf16().collect();
        assert_eq!(
            String::from_utf16_lossy(&units[s.start as usize..s.end as usize]),
            "Plan"
        );
    }

    #[test]
    fn long_lines_are_cut() {
        let text = format!("{}needle{}", "가".repeat(500), "나".repeat(500));
        let at = text.find("needle").unwrap();
        let s = snippet(&text, &Lines::new(&text), at..at + 6);
        assert_eq!(s.text.chars().count(), 1 + CONTEXT + 6 + CONTEXT * 2);
        assert!(s.text.starts_with('…'));
    }
}
