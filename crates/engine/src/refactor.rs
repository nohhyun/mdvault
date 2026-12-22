//! Working out what a rename changes. Nothing here writes to the vault.

use crate::index::Index;
use crate::resolve::WrittenAs;
use mdvault_storage::{ContentHash, RelPath};
use serde::{Deserialize, Serialize};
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
pub fn plan(index: &Index, from: &RelPath, to: &RelPath) -> Plan {
    let mut after = index.names.clone();
    for (path, entry) in index.files.iter().filter(|(p, _)| from.contains(p)) {
        after.remove(path);
        after.insert(&moved(path, from, to), entry.kind);
    }
    let mut notes = Vec::new();
    let mut unfixable = Vec::new();
    for (source, note) in &index.notes {
        let new_source = moved(source, from, to);
        let mut edits = Vec::new();
        for link in &note.links {
            let Some(target) = index.names.resolve_link(source, link) else {
                continue;
            };
            let target = moved(&target, from, to);
            if after.resolve_link(&new_source, link).as_ref() == Some(&target) {
                continue;
            }
            match after.write_link(&new_source, &target, &WrittenAs::like(link)) {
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

/// Everything needed to finish or undo a rename, even after a crash.
#[derive(Serialize, Deserialize)]
pub struct Journal {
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
