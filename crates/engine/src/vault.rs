use crate::index::{Index, Note};
use crate::refactor::{self, JOURNAL_FORMAT, Journal, JournalNote, Plan, moved};
use crate::resolve::{WrittenAs, join};
use crate::{
    Error, Interrupted, Kind, LinkKind, LinkSuggestion, NoteMatches, NoteText, RenamePreview,
    RenameResult, Result, SaveResult, SearchResult, TextFormat, TreeEntry, VaultEvent, search,
    text,
};
use mdvault_markdown::{LinkResolver, LinkStyle, RenderOptions, render};
use mdvault_storage::{
    Change, ContentHash, Error as StorageError, FileEntry, FileKind, JournalStore, ReadMode,
    RelPath, SaveOutcome, Storage, WatchGuard,
};
use rayon::prelude::*;
use std::collections::BTreeSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

pub type EventHandler = Box<dyn Fn(VaultEvent) + Send + Sync>;

const RECENT: usize = 30;

/// One open vault. Owns all state that belongs to it.
pub struct Vault {
    storage: Arc<dyn Storage>,
    journal: Box<dyn JournalStore>,
    on_event: EventHandler,
    index: RwLock<Index>,
    ready: AtomicBool,
    /// Held while comparing the index with the disk. Taken before `writing`.
    refreshing: Mutex<()>,
    /// Held during every write to the vault, together with the index update after it.
    writing: Mutex<()>,
    /// Written while the first index was being built, so possibly read too early for it.
    early_writes: Mutex<Vec<RelPath>>,
    recent: Mutex<Vec<RelPath>>,
    plan: Mutex<Option<(u64, Plan)>>,
    next_plan: AtomicU64,
    latest_search: AtomicU64,
    watcher: Mutex<Option<WatchGuard>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Vault {
    /// Usable for reading and saving right away. Call `load` to build the index.
    pub fn new(
        storage: Arc<dyn Storage>,
        journal: Box<dyn JournalStore>,
        on_event: EventHandler,
    ) -> Arc<Self> {
        Arc::new(Self {
            storage,
            journal,
            on_event,
            index: RwLock::default(),
            ready: AtomicBool::new(false),
            refreshing: Mutex::new(()),
            writing: Mutex::new(()),
            early_writes: Mutex::default(),
            recent: Mutex::default(),
            plan: Mutex::default(),
            next_plan: AtomicU64::new(1),
            latest_search: AtomicU64::new(0),
            watcher: Mutex::default(),
        })
    }

    fn index(&self) -> RwLockReadGuard<'_, Index> {
        self.index.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn index_mut(&self) -> RwLockWriteGuard<'_, Index> {
        self.index.write().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire)
    }

    fn check_ready(&self) -> Result<()> {
        if self.ready.load(Ordering::Acquire) {
            Ok(())
        } else {
            Err(Error::NotReady)
        }
    }

    // ---- Keeping up with the disk

    /// Starts watching and builds the index. Slow: call it from a background thread.
    pub fn load(self: &Arc<Self>) -> Result<()> {
        let refreshing = lock(&self.refreshing);
        // Watch first, so nothing that happens during the scan is missed.
        let vault = Arc::downgrade(self);
        let guard = self.storage.watch(Box::new(move |change| {
            if let Some(vault) = vault.upgrade() {
                vault.on_change(change);
            }
        }))?;
        *lock(&self.watcher) = Some(guard);

        let files = self.storage.scan()?;
        // The tree can be shown before any note has been read.
        {
            let mut index = self.index_mut();
            for entry in &files {
                index.insert(entry.clone(), None);
            }
        }
        (self.on_event)(VaultEvent::TreeChanged);

        let notes: Vec<_> = files
            .into_par_iter()
            .filter_map(|entry| {
                let note = self.read_for_index(&entry)?;
                Some((entry, note))
            })
            .collect();

        let _writing = lock(&self.writing);
        {
            let mut index = self.index_mut();
            for (entry, note) in notes {
                if index.files.contains_key(&entry.path) {
                    index.insert(entry, Some(note));
                }
            }
        }
        self.ready.store(true, Ordering::Release);
        let early = std::mem::take(&mut *lock(&self.early_writes));
        self.refresh_paths(&early, false);
        drop(refreshing);
        let (notes, skipped) = {
            let index = self.index();
            (index.notes.len() as u32, index.unindexed().count() as u32)
        };
        (self.on_event)(VaultEvent::Ready { notes, skipped });
        Ok(())
    }

    fn read_for_index(&self, entry: &FileEntry) -> Option<Arc<Note>> {
        if entry.kind != FileKind::Markdown || !entry.downloaded {
            return None;
        }
        let content = self.storage.read(&entry.path, ReadMode::LocalOnly).ok()?;
        Some(Arc::new(Note::new(content)))
    }

    fn on_change(&self, change: Change) {
        let _refreshing = lock(&self.refreshing);
        let _writing = lock(&self.writing);
        match change {
            Change::Paths(paths) => self.refresh_paths(&paths, true),
            Change::Rescan => self.rescan(true),
        }
    }

    /// Looks again at a few paths. Needs `writing`.
    fn refresh_paths(&self, paths: &[RelPath], announce: bool) {
        let mut found = Vec::new();
        for path in paths {
            let Ok(entry) = self.storage.stat(path) else {
                continue;
            };
            let known = self.index().files.get(path).map(|f| f.kind);
            let is_folder = |kind| kind == Some(FileKind::Folder);
            // A folder can bring or take any number of files without naming them.
            if is_folder(known) != is_folder(entry.as_ref().map(|e| e.kind)) {
                return self.rescan(announce);
            }
            found.push((path.clone(), entry));
        }
        let mut gone = Vec::new();
        let mut present = Vec::new();
        for (path, entry) in found {
            match entry {
                Some(entry) => {
                    // Found under another spelling: this one no longer exists.
                    if entry.path != path {
                        gone.push(path);
                    }
                    present.push(entry);
                }
                None => gone.push(path),
            }
        }
        self.update(gone, present, announce);
    }

    /// Compares the whole vault with the index. Needs `writing`.
    fn rescan(&self, announce: bool) {
        // If the vault can't be read right now, keep what we know.
        let Ok(files) = self.storage.scan() else {
            return;
        };
        let gone = {
            let index = self.index();
            let present: BTreeSet<&RelPath> = files.iter().map(|f| &f.path).collect();
            index
                .files
                .keys()
                .filter(|p| !present.contains(p))
                .cloned()
                .collect()
        };
        self.update(gone, files, announce);
    }

    /// Brings the index up to date and reports what changed.
    fn update(&self, gone: Vec<RelPath>, present: Vec<FileEntry>, announce: bool) {
        let changed: Vec<FileEntry> = {
            let index = self.index();
            present
                .into_iter()
                .filter(|e| index.files.get(&e.path) != Some(e))
                .collect()
        };
        let read: Vec<_> = changed
            .into_par_iter()
            .map(|entry| {
                let note = self.read_for_index(&entry);
                (entry, note)
            })
            .collect();

        let mut tree = false;
        let mut files = Vec::new();
        {
            let mut index = self.index_mut();
            for path in gone {
                if index.files.contains_key(&path) {
                    index.remove(&path);
                    tree = true;
                    files.push(path);
                }
            }
            for (entry, note) in read {
                let old = index.files.get(&entry.path);
                tree |=
                    old.is_none_or(|o| (o.kind, o.downloaded) != (entry.kind, entry.downloaded));
                let same_content = match (&note, index.notes.get(&entry.path)) {
                    (Some(new), Some(old)) => new.hash == old.hash,
                    _ => entry.kind == FileKind::Folder,
                };
                if !same_content {
                    files.push(entry.path.clone());
                }
                index.insert(entry, note);
            }
        }
        if announce {
            if tree {
                (self.on_event)(VaultEvent::TreeChanged);
            }
            for path in files {
                (self.on_event)(VaultEvent::FileChanged {
                    path: path.to_string(),
                });
            }
        }
    }

    /// After our own write. Needs `writing`.
    fn wrote(&self, path: &RelPath) {
        if self.ready.load(Ordering::Acquire) {
            self.refresh_paths(std::slice::from_ref(path), false);
        } else {
            lock(&self.early_writes).push(path.clone());
        }
    }

    // ---- Files

    pub fn tree(&self) -> Vec<TreeEntry> {
        let index = self.index();
        let entry = |f: &FileEntry| TreeEntry {
            path: f.path.to_string(),
            kind: match f.kind {
                FileKind::Folder => Kind::Folder,
                FileKind::Markdown => Kind::Markdown,
                FileKind::Image => Kind::Image,
                FileKind::Pdf => Kind::Pdf,
                FileKind::Html => Kind::Html,
                FileKind::Other => Kind::Other,
            },
            downloaded: f.downloaded,
        };
        index.files.values().map(entry).collect()
    }

    /// Reads a note for the editor, downloading it if needed.
    pub fn read_note(&self, path: &RelPath) -> Result<NoteText> {
        let content = self.storage.read(path, ReadMode::Download)?;
        let mut recent = lock(&self.recent);
        recent.retain(|p| p != path);
        recent.insert(0, path.clone());
        recent.truncate(RECENT);
        Ok(text::decode(content))
    }

    /// Reads any file, downloading it if needed.
    pub fn read_file(&self, path: &RelPath) -> Result<Vec<u8>> {
        Ok(self.storage.read(path, ReadMode::Download)?.bytes)
    }

    pub fn save_note(
        &self,
        path: &RelPath,
        new_text: &str,
        format: TextFormat,
        base: ContentHash,
    ) -> Result<SaveResult> {
        let _writing = lock(&self.writing);
        Ok(
            match self
                .storage
                .save(path, &text::encode(new_text, format), base)?
            {
                SaveOutcome::Saved(hash) => {
                    self.wrote(path);
                    SaveResult::Saved {
                        hash: hash.to_hex(),
                    }
                }
                SaveOutcome::Conflict => SaveResult::Conflict,
                SaveOutcome::Missing => SaveResult::Missing,
            },
        )
    }

    pub fn create_note(&self, path: &RelPath, new_text: &str) -> Result<()> {
        self.write_and_announce(path, || self.storage.create_file(path, new_text.as_bytes()))
    }

    pub fn create_folder(&self, path: &RelPath) -> Result<()> {
        self.write_and_announce(path, || self.storage.create_folder(path))
    }

    pub fn trash(&self, path: &RelPath) -> Result<()> {
        self.write_and_announce(path, || self.storage.trash(path))
    }

    fn write_and_announce(
        &self,
        path: &RelPath,
        write: impl FnOnce() -> mdvault_storage::Result<()>,
    ) -> Result<()> {
        let _writing = lock(&self.writing);
        write()?;
        if self.ready.load(Ordering::Acquire) {
            // Missing parent folders may have been created too.
            match path
                .parent()
                .is_some_and(|p| !self.index().files.contains_key(&p))
            {
                true => self.rescan(true),
                false => self.refresh_paths(std::slice::from_ref(path), true),
            }
        } else {
            self.wrote(path);
        }
        Ok(())
    }

    // ---- Links

    pub fn render(&self, source: &RelPath, note: &str, image_base: &str) -> String {
        struct Resolver<'a>(&'a Index, &'a RelPath);
        impl LinkResolver for Resolver<'_> {
            fn resolve(&self, path: &str, style: LinkStyle) -> Option<String> {
                self.0
                    .names
                    .resolve(self.1, path, style)
                    .map(|p| p.to_string())
            }
        }
        render(
            note,
            &Resolver(&self.index(), source),
            &RenderOptions { image_base },
        )
    }

    pub fn backlinks(&self, path: &RelPath) -> Result<Vec<NoteMatches>> {
        self.check_ready()?;
        Ok(self.index().backlinks(path))
    }

    pub fn heading_line(&self, path: &RelPath, fragment: &str) -> Option<u32> {
        self.index().heading_line(path, fragment)
    }

    /// Suggestions while a link in `source` is being typed.
    pub fn complete_link(
        &self,
        source: &RelPath,
        query: &str,
        kind: LinkKind,
    ) -> Vec<LinkSuggestion> {
        let recent = lock(&self.recent).clone();
        let index = self.index();
        let was = WrittenAs {
            style: match kind {
                LinkKind::Wiki => LinkStyle::Wiki,
                LinkKind::Markdown => LinkStyle::Markdown,
            },
            bracketed: false,
            extension: kind == LinkKind::Markdown,
            from_root: false,
            trailing_slash: false,
            parts: 1,
        };
        search::by_path(&index, query, &recent, 20)
            .into_iter()
            .filter(|p| p != source)
            .filter_map(|p| {
                let insert = index.names.write_link(source, &p, &was)?;
                Some(LinkSuggestion {
                    path: p.to_string(),
                    insert,
                })
            })
            .collect()
    }

    /// Where to create the note that an unresolved link asks for.
    pub fn path_for_link(&self, source: &RelPath, path: &str, kind: LinkKind) -> Result<RelPath> {
        let folder = source.parent();
        let folder = folder.as_ref().map_or("", RelPath::as_str);
        // `[[name]]` goes beside the note. `[[folder/name]]` starts at the vault root.
        let folder = if kind == LinkKind::Wiki && path.contains('/') {
            ""
        } else {
            folder
        };
        let mut path = join(folder, path).ok_or_else(|| StorageError::InvalidPath(path.into()))?;
        if !path.to_lowercase().ends_with(".md") {
            path.push_str(".md");
        }
        Ok(RelPath::new(path)?)
    }

    // ---- Search

    /// `None` if a newer search started in the meantime.
    pub fn search(&self, query: &str) -> Result<Option<SearchResult>> {
        self.check_ready()?;
        let id = self.latest_search.fetch_add(1, Ordering::SeqCst) + 1;
        let (notes, skipped) = {
            let index = self.index();
            let notes: Vec<_> = index
                .notes
                .iter()
                .map(|(p, n)| (p.clone(), n.clone()))
                .collect();
            (notes, index.unindexed().count() as u32)
        };
        // The index isn't locked during the search itself.
        let cancelled = || self.latest_search.load(Ordering::Relaxed) != id;
        let load = |path: &RelPath| {
            let content = self.storage.read(path, ReadMode::LocalOnly).ok()?;
            String::from_utf8(content.bytes).ok()
        };
        let result = search::full_text(&notes, query, &cancelled, &load);
        Ok(result.map(|r| SearchResult { skipped, ..r }))
    }

    pub fn quick_open(&self, query: &str) -> Vec<String> {
        let recent = lock(&self.recent).clone();
        let found = search::by_path(&self.index(), query, &recent, 50);
        found.into_iter().map(|p| p.to_string()).collect()
    }

    // ---- Rename

    /// Works out what a rename would change. Nothing is written yet.
    /// Save open notes first, or their unsaved links won't be seen.
    pub fn plan_rename(&self, from: &RelPath, to: &RelPath) -> Result<RenamePreview> {
        self.check_ready()?;
        self.check_no_open_rename()?;
        let index = self.index();
        if !index.files.contains_key(from) {
            return Err(StorageError::NotFound(from.clone()).into());
        }
        if from != to && from.contains(to) {
            return Err(StorageError::InvalidPath(to.to_string()).into());
        }
        if let Some(existing) = self.storage.stat(to)?
            && existing.path != *from
        {
            return Err(StorageError::AlreadyExists(to.clone()).into());
        }
        let plan = refactor::plan(&index, from, to);
        let id = self.next_plan.fetch_add(1, Ordering::Relaxed);
        let preview = RenamePreview {
            id,
            from: from.to_string(),
            to: to.to_string(),
            links: plan.notes.iter().map(|n| n.edits.len() as u32).sum(),
            notes: plan.notes.iter().map(|n| n.path.to_string()).collect(),
            unchecked: plan.unchecked.iter().map(RelPath::to_string).collect(),
            unfixable: plan.unfixable.clone(),
        };
        *lock(&self.plan) = Some((id, plan));
        Ok(preview)
    }

    pub fn apply_rename(&self, id: u64) -> Result<RenameResult> {
        let plan = match lock(&self.plan).take() {
            Some((planned, plan)) if planned == id => plan,
            _ => return Err(Error::StalePlan),
        };
        let _writing = lock(&self.writing);
        self.check_no_open_rename()?;
        let mut skipped = Vec::new();
        let mut notes = Vec::new();
        for edit in &plan.notes {
            let before = self.storage.read(&edit.path, ReadMode::LocalOnly).ok();
            let before = before.filter(|c| c.hash == edit.base);
            match before.and_then(|c| String::from_utf8(c.bytes).ok()) {
                Some(before) => notes.push(JournalNote {
                    path: edit.path.to_string(),
                    after: edit.apply(&before),
                    before,
                }),
                // Changed since the plan was made.
                None => skipped.push(moved(&edit.path, &plan.from, &plan.to).to_string()),
            }
        }
        let journal = Journal {
            format: JOURNAL_FORMAT,
            from: plan.from.to_string(),
            to: plan.to.to_string(),
            done: false,
            notes,
        };
        self.store(&journal)?;
        if let Err(e) = self.storage.rename(&plan.from, &plan.to) {
            // Nothing has changed, so there is nothing to finish or undo.
            let _ = self.journal.clear();
            return Err(e.into());
        }
        let mut result = self.write_notes(journal, true)?;
        result.skipped.extend(skipped);
        Ok(result)
    }

    /// Reverses the last rename, or an interrupted one.
    pub fn undo_rename(&self) -> Result<RenameResult> {
        let _writing = lock(&self.writing);
        let journal = self.stored()?.ok_or(Error::NothingToUndo)?;
        let (from, to) = (RelPath::new(&*journal.from)?, RelPath::new(&*journal.to)?);
        if self.exists(&to)? {
            // Until this succeeds nothing has changed, and undo can be tried again.
            self.storage.rename(&to, &from)?;
        } else if !self.exists(&from)? {
            return Err(StorageError::NotFound(to).into());
        }
        self.write_notes(journal, false)
    }

    /// A rename that didn't get to finish, if there is one.
    /// Fails if the record can't be read, in which case there may have been one.
    pub fn interrupted_rename(&self) -> Result<Option<Interrupted>> {
        let journal = self.stored()?.filter(|j| !j.done);
        Ok(journal.map(|j| Interrupted {
            from: j.from,
            to: j.to,
        }))
    }

    /// The record is needed until the rename is finished or undone, so nothing may replace it.
    pub fn check_no_open_rename(&self) -> Result<()> {
        match self.interrupted_rename()? {
            Some(_) => Err(Error::UnfinishedRename),
            None => Ok(()),
        }
    }

    /// Gives up a record that can't be read. One that can is kept.
    pub fn forget_rename(&self) -> Result<()> {
        let _writing = lock(&self.writing);
        if self.stored().is_ok() {
            return Ok(());
        }
        self.journal
            .clear()
            .map_err(|e| Error::Journal(e.to_string()))
    }

    pub fn finish_rename(&self) -> Result<RenameResult> {
        let _writing = lock(&self.writing);
        let journal = self
            .stored()?
            .filter(|j| !j.done)
            .ok_or(Error::NothingToUndo)?;
        let (from, to) = (RelPath::new(&*journal.from)?, RelPath::new(&*journal.to)?);
        if self.exists(&from)? {
            self.storage.rename(&from, &to)?;
        } else if !self.exists(&to)? {
            return Err(StorageError::NotFound(from).into());
        }
        self.write_notes(journal, true)
    }

    /// With exactly this spelling, so that renames of case alone are told apart.
    fn exists(&self, path: &RelPath) -> Result<bool> {
        Ok(self.storage.stat(path)?.is_some_and(|e| e.path == *path))
    }

    /// Second half of a rename or its undo: rewrites the notes, skipping any that hold
    /// neither version, and reports the changes.
    fn write_notes(&self, mut journal: Journal, forward: bool) -> Result<RenameResult> {
        let (from, to) = (RelPath::new(&*journal.from)?, RelPath::new(&*journal.to)?);
        let mut result = RenameResult::default();
        journal.notes.retain(|note| {
            let Ok(path) = RelPath::new(&*note.path) else {
                return false;
            };
            let path = if forward {
                moved(&path, &from, &to)
            } else {
                path
            };
            let (old, new) = match forward {
                true => (&note.before, &note.after),
                false => (&note.after, &note.before),
            };
            let saved = self
                .storage
                .save(&path, new.as_bytes(), ContentHash::of(old.as_bytes()));
            let ok = matches!(saved, Ok(SaveOutcome::Saved(_)));
            let list = if ok {
                &mut result.updated
            } else {
                &mut result.skipped
            };
            list.push(path.to_string());
            ok
        });
        if forward {
            journal.done = true;
            self.store(&journal)?;
        } else {
            self.journal
                .clear()
                .map_err(|e| Error::Journal(e.to_string()))?;
        }
        let (old, new) = if forward { (from, to) } else { (to, from) };
        for path in lock(&self.recent).iter_mut() {
            *path = moved(path, &old, &new);
        }
        (self.on_event)(VaultEvent::Renamed {
            from: old.to_string(),
            to: new.to_string(),
        });
        if self.ready.load(Ordering::Acquire) {
            self.rescan(true);
        } else {
            lock(&self.early_writes).extend([old, new]);
        }
        Ok(result)
    }

    fn store(&self, journal: &Journal) -> Result<()> {
        let record = serde_json::to_vec(journal).map_err(|e| Error::Journal(e.to_string()))?;
        self.journal
            .store(&record)
            .map_err(|e| Error::Journal(e.to_string()))
    }

    fn stored(&self) -> Result<Option<Journal>> {
        let record = self
            .journal
            .load()
            .map_err(|e| Error::Journal(e.to_string()))?;
        record
            .map(|r| Journal::parse(&r).map_err(Error::Journal))
            .transpose()
    }
}
