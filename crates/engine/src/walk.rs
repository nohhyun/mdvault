//! Looking through folders on disk, several at a time.

use mdvault_storage::{Error, FileEntry, FileKind, Listing, RelPath, Result, Storage};
use rayon::prelude::*;

/// What is on disk in one or more folders.
#[derive(Default)]
pub struct Walk {
    /// Folders, and files of the kinds mdvault can show.
    pub files: Vec<FileEntry>,
    /// Folders with the names of all other files in them, joined by `/`. There can be hundreds
    /// of thousands, of which only the few that notes link to matter.
    others: Vec<(Option<RelPath>, String)>,
    /// Folders that exist but can't be read.
    pub unreadable: Vec<RelPath>,
}

impl Walk {
    /// Everything below a folder, or in the whole vault. Fails only if the folder itself
    /// can't be read.
    pub fn below(storage: &dyn Storage, folder: Option<&RelPath>) -> Result<Self> {
        let Listing { entries, others } = storage.list(folder)?;
        let mut walk = entries
            .par_iter()
            .filter(|e| e.kind == FileKind::Folder && e.downloaded)
            .map(|e| {
                let mut walk = Self::default();
                walk.add_below(storage, &e.path);
                walk
            })
            .reduce(Self::default, |mut all, one| {
                all.append(one);
                all
            });
        walk.files.extend(entries);
        if !others.is_empty() {
            walk.others.push((folder.cloned(), others.join("/")));
        }
        Ok(walk)
    }

    /// Adds everything below a folder.
    pub fn add_below(&mut self, storage: &dyn Storage, folder: &RelPath) {
        match Self::below(storage, Some(folder)) {
            Ok(walk) => self.append(walk),
            // Deleted in the meantime.
            Err(Error::NotFound(_)) => {}
            Err(_) => self.unreadable.push(folder.clone()),
        }
    }

    /// Adds a single file or folder.
    pub fn add(&mut self, entry: FileEntry) {
        match entry.kind {
            FileKind::Other => self
                .others
                .push((entry.path.parent(), entry.path.name().to_owned())),
            _ => self.files.push(entry),
        }
    }

    fn append(&mut self, mut other: Self) {
        self.files.append(&mut other.files);
        self.others.append(&mut other.others);
        self.unreadable.append(&mut other.unreadable);
    }

    /// The names of all other files.
    pub fn other_names(&self) -> impl Iterator<Item = &str> {
        self.others.iter().flat_map(|(_, names)| names.split('/'))
    }

    /// The other files whose name is `wanted`.
    pub fn others(&self, wanted: impl Fn(&str) -> bool) -> Vec<RelPath> {
        let mut out = Vec::new();
        for (folder, names) in &self.others {
            for name in names.split('/').filter(|name| wanted(name)) {
                let path = match folder {
                    Some(folder) => RelPath::new(format!("{folder}/{name}")),
                    None => RelPath::new(name),
                };
                out.extend(path);
            }
        }
        out
    }
}
