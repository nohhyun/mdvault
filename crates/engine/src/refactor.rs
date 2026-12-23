//! Working out what a rename changes. Nothing here writes to the vault.

use crate::index::Index;
use crate::resolve::WrittenAs;
use mdvault_storage::{ContentHash, FileEntry, FileKind, RelPath};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::ops::Range;

pub struct Plan {
    pub from: RelPath,
    pub to: RelPath,
    pub notes: Vec<NoteEdit>,
    pub unchecked: Vec<RelPath>,
    pub unfixable: Vec<String>,
}

pub struct NoteEdit {
    /// Before the rename.
    pub path: RelPath,
    pub base: ContentHash,
    /// Replacements in source order.
    pub edits: Vec<(Range<usize>, String)>,
}

impl NoteEdit {
    pub fn apply(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len() + 64);
        let mut at = 0;
        for (range, new) in &self.edits {
            out.push_str(&text[at..range.start]);
            out.push_str(new);
            at = range.end;
        }
        out.push_str(&text[at..]);
        out
    }
}

/// Where `path` is once `from` has become `to`.
pub fn moved(path: &RelPath, from: &RelPath, to: &RelPath) -> RelPath {
    if !from.contains(path) {
        return path.clone();
    }
    let rest = &path.as_str()[from.as_str().len()..];
    RelPath::new(format!("{to}{rest}")).expect("two valid paths joined")
}

/// Finds every link that would lead somewhere else after the rename: links to what moves,
/// relative links inside it, and links the new name would capture.
/// `moving` is what is really on disk at `from`, whether or not the index knows it.
pub fn plan(index: &Index, moving: &[(RelPath, FileKind)], from: &RelPath, to: &RelPath) -> Plan {
    let mut before = Cow::Borrowed(&index.names);
    for (path, kind) in moving {
        if !index.files.contains_key(path) {
            before.to_mut().insert(path, *kind);
        }
    }
    let mut after = before.clone().into_owned();
    for (path, kind) in moving {
        after.remove(path);
        after.insert(&moved(path, from, to), *kind);
    }
    let mut notes = Vec::new();
    let mut unfixable = Vec::new();
    for (source, note) in &index.notes {
        let new_source = moved(source, from, to);
        let mut edits = Vec::new();
        for link in &note.links {
            let Some(old_target) = before.resolve_link(source, link) else {
                continue;
            };
            let target = moved(&old_target, from, to);
            if after.resolve_link(&new_source, link).as_ref() == Some(&target) {
                continue;
            }
            let mut was = WrittenAs::like(link);
            let folder = |f: &FileEntry| f.kind == FileKind::Folder;
            if FileKind::of(&target) == FileKind::Other
                && !index.files.get(&old_target).is_some_and(folder)
            {
                // Files of the same name may exist without being in the index, so only the
                // full path is sure to lead here.
                was.parts = usize::MAX;
            }
            match after.write_link(&new_source, &target, &was) {
                Some(text) => edits.push((link.path_range.clone(), text)),
                None => unfixable.push(format!("{source}: {}", link.path)),
            }
        }
        if !edits.is_empty() {
            notes.push(NoteEdit {
                path: source.clone(),
                base: note.hash,
                edits,
            });
        }
    }
    Plan {
        from: from.clone(),
        to: to.clone(),
        notes,
        unchecked: index.unindexed().cloned().collect(),
        unfixable,
    }
}

/// Raise this when an older mdvault could no longer finish or undo a rename correctly.
pub const JOURNAL_FORMAT: u32 = 1;

/// Version 0.1 didn't write the number.
fn first_format() -> u32 {
    1
}

impl Journal {
    pub fn parse(record: &[u8]) -> Result<Self, String> {
        #[derive(Deserialize)]
        struct Header {
            #[serde(default = "first_format")]
            format: u32,
        }
        // On its own first: the rest may look different in another format.
        let header: Header = serde_json::from_slice(record).map_err(|e| e.to_string())?;
        if header.format > JOURNAL_FORMAT {
            return Err("it was written by a newer version of mdvault".into());
        }
        serde_json::from_slice(record).map_err(|e| e.to_string())
    }
}

/// Everything needed to finish or undo a rename, even after a crash.
#[derive(Serialize, Deserialize)]
pub struct Journal {
    /// See `JOURNAL_FORMAT`.
    #[serde(default = "first_format")]
    pub format: u32,
    pub from: String,
    pub to: String,
    pub done: bool,
    pub notes: Vec<JournalNote>,
}

#[derive(Serialize, Deserialize)]
pub struct JournalNote {
    /// Before the rename.
    pub path: String,
    pub before: String,
    pub after: String,
}
