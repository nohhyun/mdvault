use crate::index::{Index, Note, link_key};
use crate::refactor::{self, JOURNAL_FORMAT, Journal, JournalNote, Plan, moved};
use crate::resolve::{WrittenAs, exact_paths, join, with_note};
use crate::scope::Scope;
use crate::walk::Walk;
use crate::{
    Error, Interrupted, Kind, LinkKind, LinkSuggestion, NoteMatches, NoteText, Out, RenamePreview,
    RenameResult, Result, SaveResult, SearchResult, TextFormat, TreeEntry, VaultEvent, search,
    text,
};
use mdvault_markdown::{LinkResolver, LinkStyle, RenderOptions, Target, render};
use mdvault_storage::{
    Change, ContentHash, Error as StorageError, FileEntry, FileKind, Listing, ReadMode,
    RecordStore, RelPath, SaveOutcome, Storage, WatchGuard,
};
use rayon::prelude::*;
use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

pub type EventHandler = Box<dyn Fn(VaultEvent) + Send + Sync>;

const RECENT: usize = 30;

/// Beyond this many changed paths, looking at everything is cheaper.
const MANY: usize = 2000;

/// One open vault. Owns all state that belongs to it.
pub struct Vault {
    storage: Arc<dyn Storage>,
    journal: Box<dyn RecordStore>,
    /// Where `scope` is kept.
    choices: Box<dyn RecordStore>,
    on_event: EventHandler,
    /// What belongs to the vault. Changes only while `writing` is held.
    scope: Mutex<Arc<Scope>>,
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

fn is_folder(file: &FileEntry) -> bool {
    file.kind == FileKind::Folder
}

fn tree_entry(file: &FileEntry, out: Option<Out>) -> TreeEntry {
    TreeEntry {
        path: file.path.to_string(),
        kind: match file.kind {
            FileKind::Folder => Kind::Folder,
            FileKind::Markdown => Kind::Markdown,
            FileKind::Image => Kind::Image,
            FileKind::Pdf => Kind::Pdf,
            FileKind::Html => Kind::Html,
            FileKind::Other => Kind::Other,
        },
        downloaded: file.downloaded,
        out,
    }
}

/// Files of kinds that mdvault can't show, named directly by links that `old` didn't have.
/// The index may not know them yet, and they may not exist.
fn newly_linked(source: &RelPath, note: &Note, old: Option<&Note>) -> Vec<RelPath> {
    let old: HashSet<&str> = old
        .iter()
        .flat_map(|n| &n.links)
        .map(|l| &*l.path)
        .collect();
    let new = note.links.iter().filter(|l| !old.contains(&*l.path));
    new.flat_map(|l| exact_paths(source, &l.path, l.style))
        .filter_map(|p| RelPath::new(p).ok())
        .filter(|p| FileKind::of(p) == FileKind::Other)
        .collect()
}

impl Vault {
    /// Usable for reading and saving right away. Call `load` to build the index.
    /// `library` is where the user's `Library` folder is, if it's in the vault.
    pub fn new(
        storage: Arc<dyn Storage>,
        journal: Box<dyn RecordStore>,
        choices: Box<dyn RecordStore>,
        library: Option<RelPath>,
        on_event: EventHandler,
    ) -> Arc<Self> {
        Arc::new(Self {
            storage,
            journal,
            choices,
            on_event,
            scope: Mutex::new(Arc::new(Scope::new(library))),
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

    fn scope(&self) -> Arc<Scope> {
        lock(&self.scope).clone()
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

    /// Reads what was removed from the vault. Call it before `load`. If the record can't be
    /// used it's kept elsewhere, and everything is part of the vault again.
    pub fn read_choices(&self) -> std::result::Result<(), String> {
        let mut scope = Scope::clone(&self.scope());
        let record = self.choices.load().map_err(|e| e.to_string());
        let read = record.and_then(|r| r.map_or(Ok(()), |r| scope.read(&r)));
        match read {
            Ok(()) => *lock(&self.scope) = Arc::new(scope),
            Err(_) => drop(self.choices.set_aside()),
        }
        read
    }

    /// Needs `writing`.
    fn change_scope(&self, change: impl FnOnce(&mut Scope)) -> Result<()> {
        let old = self.scope();
        let mut new = Scope::clone(&old);
        change(&mut new);
        if new != *old {
            self.choices.store(&new.record()).map_err(Error::Choices)?;
            *lock(&self.scope) = Arc::new(new);
        }
        Ok(())
    }

    /// Adds something to the vault or removes it. Nothing on disk changes.
    pub fn set_in_vault(&self, path: &RelPath, included: bool) -> Result<()> {
        // Also waits until everything has been loaded.
        let _refreshing = lock(&self.refreshing);
        let _writing = lock(&self.writing);
        let found = self.storage.stat(path)?;
        let found = found.ok_or_else(|| StorageError::NotFound(path.clone()))?;
        self.change_scope(|scope| scope.set(&found.path, is_folder(&found), included))?;
        self.refresh_paths(&[found.path], true);
        Ok(())
    }

    /// What someone removed from the vault and still exists.
    pub fn removed(&self) -> Vec<String> {
        let removed = self.scope().removed().into_iter();
        let existing = removed.filter(|p| matches!(self.storage.stat(p), Ok(Some(_))));
        existing.map(|p| p.to_string()).collect()
    }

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

        let walk = Walk::below(&*self.storage, &self.scope(), None)?;
        // The tree can be shown before any note has been read.
        {
            let mut index = self.index_mut();
            for entry in &walk.files {
                index.insert(entry.clone(), None);
            }
        }
        (self.on_event)(VaultEvent::TreeChanged);

        let notes: Vec<_> = walk
            .files
            .par_iter()
            .filter_map(|entry| Some((entry, self.read_for_index(entry)?)))
            .collect();

        let _writing = lock(&self.writing);
        {
            let mut index = self.index_mut();
            for (entry, note) in notes {
                if index.files.contains_key(&entry.path) {
                    index.insert(entry.clone(), Some(note));
                }
            }
        }
        self.track_others(&walk, vec![]);
        self.ready.store(true, Ordering::Release);
        let early = std::mem::take(&mut *lock(&self.early_writes));
        self.refresh_paths(&early, false);
        drop(refreshing);
        let (notes, skipped) = {
            let index = self.index();
            (index.notes.len() as u32, index.unindexed().count() as u32)
        };
        (self.on_event)(VaultEvent::Ready {
            notes,
            skipped,
            unreadable: walk.unreadable.len() as u32,
        });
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
        if let Change::Paths(mut paths) = change {
            // Programs can be very busy in folders that are left out.
            let scope = self.scope();
            paths.retain(|p| scope.concerns(p));
            if paths.len() <= MANY {
                return self.refresh_paths(&paths, true);
            }
        }
        // If the vault can't be read right now, keep what we know.
        let _ = self.rescan(None);
    }

    /// Looks again at a few paths, and at everything in the folders among them.
    /// Needs `writing`.
    fn refresh_paths(&self, paths: &[RelPath], announce: bool) {
        let scope = self.scope();
        let mut walk = Walk::default();
        let mut gone = BTreeSet::new();
        let mut folders: Vec<RelPath> = Vec::new();
        // Files that the index doesn't know. The tree may be showing them.
        let mut others = Vec::new();
        // In order, so that a folder comes before what's in it.
        for path in paths.iter().collect::<BTreeSet<_>>() {
            if folders.iter().any(|f| f.contains(path)) {
                continue;
            }
            let Ok(found) = self.storage.stat(path) else {
                continue;
            };
            let index = self.index();
            gone.extend(index.below(path).map(|f| f.path.clone()));
            let tracked = match &found {
                Some(f) => f.kind != FileKind::Other && scope.includes(path, is_folder(f)),
                None => index
                    .files
                    .get(path)
                    .is_some_and(|f| f.kind != FileKind::Other),
            };
            if !tracked {
                others.push(path);
            }
            let Some(mut entry) = found else {
                continue;
            };
            // The folders above it may be new too.
            let mut top = entry.path.clone();
            while let Some(parent) = top.parent()
                && scope.includes(&parent, true)
                && !index.files.get(&parent).is_some_and(is_folder)
            {
                top = parent;
            }
            if top != entry.path {
                match self.storage.stat(&top) {
                    Ok(Some(folder)) => entry = folder,
                    _ => continue,
                }
            }
            if is_folder(&entry) {
                // Its content can have been exchanged without being named.
                gone.extend(index.below(&entry.path).map(|f| f.path.clone()));
                drop(index);
                if entry.downloaded {
                    walk.add_below(&*self.storage, &scope, &entry.path);
                }
                folders.push(entry.path.clone());
            }
            if scope.includes(&entry.path, is_folder(&entry)) {
                walk.add(entry);
            }
        }
        self.update(gone, walk, !folders.is_empty(), announce);
        if announce {
            for path in others {
                (self.on_event)(VaultEvent::FileChanged {
                    path: path.to_string(),
                });
            }
        }
    }

    /// Compares the whole vault with the index. Files called `name` are added even if nothing
    /// links to them. Needs `writing`.
    fn rescan(&self, name: Option<&str>) -> Result<()> {
        let walk = Walk::below(&*self.storage, &self.scope(), None)?;
        let wanted = name.map(link_key);
        let named = wanted.map(|key| walk.others(|n| link_key(n) == key));
        self.index_mut().forget_left_out();
        let known = self.index().files.keys().cloned().collect();
        self.update(known, walk, true, true);
        self.track_others(&Walk::default(), named.unwrap_or_default());
        Ok(())
    }

    /// Brings the index up to date and reports what changed. `gone` is what the index knows
    /// of the places in `walk`: whatever isn't found there again is forgotten.
    /// Set `tree` if files that the index leaves out may have changed too.
    fn update(&self, mut gone: BTreeSet<RelPath>, walk: Walk, mut tree: bool, announce: bool) {
        let changed: Vec<&FileEntry> = {
            let index = self.index();
            for file in &walk.files {
                gone.remove(&file.path);
            }
            if !gone.is_empty() {
                for path in walk.others(|name| index.is_linked(name)) {
                    gone.remove(&path);
                }
                gone.retain(|path| !walk.unreadable.iter().any(|f| f.contains(path)));
            }
            walk.files
                .iter()
                .filter(|e| index.files.get(&e.path) != Some(e))
                .collect()
        };
        let read: Vec<_> = changed
            .into_par_iter()
            .map(|entry| (entry, self.read_for_index(entry)))
            .collect();

        let mut files = Vec::new();
        let mut linked = Vec::new();
        {
            let mut index = self.index_mut();
            for path in gone {
                if let Some(file) = index.files.get(&path) {
                    tree = true;
                    if file.kind != FileKind::Other {
                        files.push(path.clone());
                    }
                }
                index.remove(&path);
            }
            for (entry, note) in read {
                let old = index.files.get(&entry.path);
                tree |=
                    old.is_none_or(|o| (o.kind, o.downloaded) != (entry.kind, entry.downloaded));
                let old_note = index.notes.get(&entry.path);
                let same_content = match (&note, old_note) {
                    (Some(new), Some(old)) => new.hash == old.hash,
                    _ => entry.kind == FileKind::Folder,
                };
                if !same_content {
                    files.push(entry.path.clone());
                }
                if let Some(note) = &note {
                    linked.extend(newly_linked(&entry.path, note, old_note.map(|n| &**n)));
                }
                index.insert(entry.clone(), note);
            }
        }
        let found = self.track_others(&walk, linked);
        // Even after our own save: a link shown as missing before it now leads somewhere.
        if found || (announce && tree) {
            (self.on_event)(VaultEvent::TreeChanged);
        }
        if announce {
            for path in files {
                (self.on_event)(VaultEvent::FileChanged {
                    path: path.to_string(),
                });
            }
        }
    }

    /// Adds the files that mdvault can't show but notes link to: those in `walk`, and those of
    /// `linked` that exist. Returns whether any of them is new.
    fn track_others(&self, walk: &Walk, mut linked: Vec<RelPath>) -> bool {
        {
            let index = self.index();
            let scope = self.scope();
            linked.retain(|path| scope.includes(path, false));
            linked.extend(walk.others(|name| index.is_linked(name)));
        }
        let found: Vec<_> = linked.par_iter().filter_map(|p| self.other(p)).collect();
        let mut index = self.index_mut();
        index.leave_out(walk.other_names());
        let mut new = false;
        for entry in found {
            new |= !index.files.contains_key(&entry.path);
            index.insert(entry, None);
        }
        new
    }

    fn other(&self, path: &RelPath) -> Option<FileEntry> {
        let entry = self.storage.stat(path).ok()?;
        entry.filter(|e| e.kind == FileKind::Other)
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

    /// Every folder, and every file that mdvault can show. Folders that aren't part of the
    /// vault are there if something in them is.
    pub fn tree(&self) -> Vec<TreeEntry> {
        let scope = self.scope();
        let index = self.index();
        let files = index.files.values().filter(|f| f.kind != FileKind::Other);
        let mut tree: Vec<_> = files.clone().map(|f| tree_entry(f, None)).collect();
        if !scope.islands(None).is_empty() {
            let mut above = BTreeSet::new();
            for file in files {
                let mut folder = file.path.parent();
                while let Some(path) = folder
                    && !index.files.contains_key(&path)
                {
                    folder = path.parent();
                    above.insert(path);
                }
            }
            tree.extend(above.into_iter().map(|path| TreeEntry {
                path: path.to_string(),
                kind: Kind::Folder,
                downloaded: true,
                out: scope.out(&path, true),
            }));
        }
        tree
    }

    /// What is in a folder but not part of the vault, and files that mdvault can't show.
    /// `None` is the top level.
    pub fn other_files(&self, folder: Option<&RelPath>) -> Result<Vec<TreeEntry>> {
        let scope = self.scope();
        let Listing {
            entries,
            others,
            hidden,
        } = self.storage.list(folder)?;
        let path = |name: &String| match folder {
            Some(folder) => format!("{folder}/{name}"),
            None => name.clone(),
        };
        let others = others.par_iter().filter_map(|name| {
            let file = self.other(&RelPath::new(path(name)).ok()?)?;
            Some(tree_entry(&file, scope.out(&file.path, false)))
        });
        let mut files: Vec<_> = others.collect();
        files.extend(entries.iter().filter_map(|f| {
            let out = scope.out(&f.path, is_folder(f))?;
            Some(tree_entry(f, Some(out)))
        }));
        files.extend(hidden.iter().map(|name| TreeEntry {
            path: path(name),
            kind: Kind::Folder,
            downloaded: true,
            out: Some(Out::Hidden),
        }));
        Ok(files)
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
        // Something made here belongs to the vault, wherever it is.
        if let Some(made) = self.storage.stat(path)? {
            self.change_scope(|scope| {
                if !scope.includes(path, is_folder(&made)) {
                    scope.set(path, is_folder(&made), true);
                }
            })?;
        }
        if self.ready.load(Ordering::Acquire) {
            self.refresh_paths(std::slice::from_ref(path), true);
        } else {
            self.wrote(path);
        }
        Ok(())
    }

    // ---- Links

    pub fn render(&self, source: &RelPath, note: &str, image_base: &str) -> String {
        struct Resolver<'a>(&'a Vault, &'a Index, &'a RelPath);
        impl LinkResolver for Resolver<'_> {
            fn resolve(&self, path: &str, style: LinkStyle) -> Option<Target> {
                let Self(vault, index, source) = self;
                let found = index.names.resolve(source, path, style);
                let removed = found.is_none();
                let found = found.or_else(|| vault.removed_target(source, path, style));
                found.map(|path| Target {
                    path: path.to_string(),
                    removed,
                })
            }
        }
        render(
            note,
            &Resolver(self, &self.index(), source),
            &RenderOptions { image_base },
        )
    }

    /// Something that isn't part of the vault, but exists where a link says. Looked up when
    /// needed, as nothing keeps track of it.
    fn removed_target(&self, source: &RelPath, path: &str, style: LinkStyle) -> Option<RelPath> {
        if path.is_empty() {
            return None;
        }
        let scope = self.scope();
        let exact = exact_paths(source, path, style);
        let paths = exact.iter().flat_map(|p| with_note(p));
        let mut out = paths
            .flat_map(RelPath::new)
            .filter(|p| !scope.includes(p, true));
        out.find_map(|p| {
            let found = self.storage.stat(&p).ok()??;
            (!scope.includes(&found.path, is_folder(&found))).then_some(found.path)
        })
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
        // What is really there counts, as the index leaves out files of other kinds.
        let found = self.storage.stat(from)?.filter(|e| e.path == *from);
        let found = found.ok_or_else(|| StorageError::NotFound(from.clone()))?;
        if !self.scope().includes(from, is_folder(&found)) {
            return Err(Error::Removed(from.clone()));
        }
        if from != to && from.contains(to) {
            return Err(StorageError::InvalidPath(to.to_string()).into());
        }
        if let Some(existing) = self.storage.stat(to)?
            && existing.path != *from
        {
            return Err(StorageError::AlreadyExists(to.clone()).into());
        }
        let _refreshing = lock(&self.refreshing);
        let _writing = lock(&self.writing);
        // Links typed since the last full walk can mean files that the index left out.
        if self.index().is_missing_files(to.name()) {
            self.rescan(Some(to.name()))?;
        }
        let index = self.index();
        let mut moving = vec![(found.path, found.kind)];
        moving.extend(index.below(from).map(|f| (f.path.clone(), f.kind)));
        let mut names = index.names.clone();
        for (source, note) in &index.notes {
            for link in &note.links {
                if index.names.resolve_link(source, link).is_none()
                    && let Some(path) = self.removed_target(source, &link.path, link.style)
                {
                    names.insert_removed(path);
                }
            }
        }
        let plan = refactor::plan(&index, &names, &moving, from, to);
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
        if self.storage.stat(&plan.to)?.is_none() {
            // Choices about something that is gone.
            self.change_scope(|scope| drop(scope.take(&plan.to)))?;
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
        let (old, new) = if forward { (from, to) } else { (to, from) };
        self.change_scope(|scope| scope.rename(&old, &new))?;
        if forward {
            journal.done = true;
            self.store(&journal)?;
        } else {
            self.journal
                .clear()
                .map_err(|e| Error::Journal(e.to_string()))?;
        }
        for path in lock(&self.recent).iter_mut() {
            *path = moved(path, &old, &new);
        }
        (self.on_event)(VaultEvent::Renamed {
            from: old.to_string(),
            to: new.to_string(),
        });
        let mut paths = vec![old, new];
        paths.extend(result.updated.iter().flat_map(RelPath::new));
        if self.ready.load(Ordering::Acquire) {
            self.refresh_paths(&paths, true);
        } else {
            lock(&self.early_writes).extend(paths);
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
