use crate::resolve::{Names, key};
use crate::search::{Lines, snippet};
use crate::{NoteMatches, Snippet};
use mdvault_markdown::{Heading, Link, parse};
use mdvault_storage::{ContentHash, FileContent, FileEntry, FileKind, RelPath};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
use std::ops::Bound;
use std::sync::Arc;

/// Longer notes are read from disk when searched.
const KEEP_TEXT: usize = 2 * 1024 * 1024;

pub struct Note {
    pub hash: ContentHash,
    /// Exactly as on disk. `None` for very long notes. This is the buffer the file was
    /// read into: a copy would double the memory used while loading.
    pub text: Option<Box<str>>,
    /// False if the file isn't UTF-8. Such a note has no links and is never rewritten.
    pub is_text: bool,
    pub links: Vec<Link>,
    pub headings: Vec<Heading>,
}

impl Note {
    pub fn new(content: FileContent) -> Self {
        let hash = content.hash;
        let Ok(text) = String::from_utf8(content.bytes) else {
            return Self {
                hash,
                text: None,
                is_text: false,
                links: vec![],
                headings: vec![],
            };
        };
        // Positions stay relative to the file, but the mark would hide a first heading.
        let skip = if text.starts_with('\u{feff}') { 3 } else { 0 };
        let mut parsed = parse(&text[skip..]);
        for link in &mut parsed.links {
            link.path_range.start += skip;
            link.path_range.end += skip;
        }
        for heading in &mut parsed.headings {
            heading.offset += skip;
        }
        parsed.links.shrink_to_fit();
        parsed.headings.shrink_to_fit();
        let text = (text.len() <= KEEP_TEXT).then(|| text.into_boxed_str());
        Self {
            hash,
            text,
            is_text: true,
            links: parsed.links,
            headings: parsed.headings,
        }
    }
}

/// A copy of what's on disk. Can always be rebuilt.
///
/// Files that mdvault can't show are left out unless a note has a link ending in their name,
/// as only files with that name decide where a link leads. Their names are remembered: a link
/// typed later can mean them, and a rename has to know.
#[derive(Default)]
pub struct Index {
    pub files: BTreeMap<RelPath, FileEntry>,
    pub notes: BTreeMap<RelPath, Arc<Note>>,
    pub names: Names,
    /// Notes with a link whose last path part has this key.
    linking: HashMap<String, BTreeSet<RelPath>>,
    /// Hashes of the names of files left out. Some may be gone by now.
    left_out: HashSet<u64>,
}

fn hash(link_key: &str) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(link_key)
}

/// The key under which a link to `path` is filed. Same with and without `.md`.
pub fn link_key(path: &str) -> String {
    let name = key(path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(path));
    match name.strip_suffix(".md") {
        Some(short) => short.to_owned(),
        None => name,
    }
}

impl Index {
    /// Adds or replaces a file. `note` is its content, if it's a readable note.
    pub fn insert(&mut self, entry: FileEntry, note: Option<Arc<Note>>) {
        self.remove_note(&entry.path);
        if let Some(note) = note {
            for link in &note.links {
                self.linking
                    .entry(link_key(&link.path))
                    .or_default()
                    .insert(entry.path.clone());
            }
            self.notes.insert(entry.path.clone(), note);
        }
        self.names.insert(&entry.path, entry.kind);
        self.files.insert(entry.path.clone(), entry);
    }

    pub fn remove(&mut self, path: &RelPath) {
        self.remove_note(path);
        self.files.remove(path);
        self.names.remove(path);
    }

    fn remove_note(&mut self, path: &RelPath) {
        let Some(note) = self.notes.remove(path) else {
            return;
        };
        for link in &note.links {
            let key = link_key(&link.path);
            if let Some(sources) = self.linking.get_mut(&key) {
                sources.remove(path);
                if sources.is_empty() {
                    self.linking.remove(&key);
                }
            }
        }
    }

    /// `path` and everything in it, as far as it's known.
    pub fn below(&self, path: &RelPath) -> impl Iterator<Item = &FileEntry> {
        let inside = format!("{path}/");
        let from = (Bound::Included(inside.as_str()), Bound::Unbounded);
        let files = self.files.range::<str, _>(from);
        let files = files.take_while(move |(p, _)| p.as_str().starts_with(&inside));
        self.files
            .get(path)
            .into_iter()
            .chain(files.map(|(_, f)| f))
    }

    /// Whether some note has a link that could mean a file of this name.
    pub fn is_linked(&self, name: &str) -> bool {
        self.linking.contains_key(&link_key(name))
    }

    /// Remembers those of `names` that aren't linked.
    pub fn leave_out<'a>(&mut self, names: impl IntoIterator<Item = &'a str>) {
        let keys = names.into_iter().map(link_key);
        let unlinked = keys.filter(|key| !self.linking.contains_key(key));
        self.left_out.extend(unlinked.map(|key| hash(&key)));
    }

    /// Before looking at all files again.
    pub fn forget_left_out(&mut self) {
        self.left_out.clear();
    }

    /// Whether files were left out that a link in some note could mean, or a link to `name`.
    pub fn is_missing_files(&self, name: &str) -> bool {
        let left_out = |key: &str| self.left_out.contains(&hash(key));
        left_out(&link_key(name)) || self.linking.keys().any(|key| left_out(key))
    }

    /// Notes that exist but aren't indexed, because they aren't downloaded or not readable.
    pub fn unindexed(&self) -> impl Iterator<Item = &RelPath> {
        let notes = self.files.values().filter(|f| f.kind == FileKind::Markdown);
        notes
            .map(|f| &f.path)
            .filter(|p| self.notes.get(*p).is_none_or(|n| !n.is_text))
    }

    pub fn backlinks(&self, target: &RelPath) -> Vec<NoteMatches> {
        let sources = self.linking.get(&link_key(target.as_str()));
        let mut out = Vec::new();
        for source in sources.into_iter().flatten() {
            let Some(note) = self.notes.get(source) else {
                continue;
            };
            let mut lines: Vec<Snippet> = Vec::new();
            let index = note.text.as_deref().map(|text| (text, Lines::new(text)));
            for link in &note.links {
                if self.names.resolve_link(source, link).as_ref() != Some(target) {
                    continue;
                }
                let found = match &index {
                    Some((text, index)) => snippet(text, index, link.path_range.clone()),
                    None => Snippet {
                        line: 1,
                        text: link.path.clone(),
                        start: 0,
                        end: 0,
                    },
                };
                // Once per line is enough.
                if lines
                    .last()
                    .is_none_or(|l| l.line != found.line || note.text.is_none())
                {
                    lines.push(found);
                }
            }
            if !lines.is_empty() {
                out.push(NoteMatches {
                    path: source.to_string(),
                    lines,
                });
            }
        }
        out
    }

    /// The 1-based line of the heading a link's `#fragment` means.
    pub fn heading_line(&self, path: &RelPath, fragment: &str) -> Option<u32> {
        let note = self.notes.get(path)?;
        // `#Outer#Inner` means the inner heading.
        let wanted = key(fragment.rsplit('#').next().unwrap_or(fragment).trim());
        let heading = note
            .headings
            .iter()
            .find(|h| key(&h.text) == wanted)
            .or_else(|| note.headings.iter().find(|h| key(&h.slug) == wanted))?;
        let text = note.text.as_deref()?;
        Some(Lines::new(text).number(heading.offset) as u32)
    }
}
