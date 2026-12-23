use crate::{
    Change, ChangeHandler, ContentHash, Error, FileContent, FileEntry, FileKind, Listing, ReadMode,
    RelPath, Result, SaveOutcome, Storage, WatchGuard,
};
use std::collections::{BTreeMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

/// A vault in memory, for tests. Can play the part of another program or a failing disk.
#[derive(Clone, Default)]
pub struct MemoryStorage(Arc<Mutex<State>>);

#[derive(Default)]
struct State {
    /// `None` is a folder.
    nodes: BTreeMap<RelPath, Option<Vec<u8>>>,
    placeholders: HashSet<RelPath>,
    failing: HashSet<RelPath>,
    handler: Option<Arc<ChangeHandler>>,
}

impl State {
    fn check(&self, path: &RelPath) -> Result<()> {
        if self.failing.contains(path) {
            return Err(Error::io(path, io::Error::other("simulated failure")));
        }
        Ok(())
    }

    /// Like most Mac volumes: `A.md` and `a.md` can't both exist.
    fn taken(&self, path: &RelPath) -> Option<&RelPath> {
        let key = path.as_str().to_lowercase();
        self.nodes.keys().find(|k| k.as_str().to_lowercase() == key)
    }

    fn add_parents(&mut self, path: &RelPath) {
        let mut parent = path.parent();
        while let Some(folder) = parent {
            parent = folder.parent();
            self.nodes.entry(folder).or_insert(None);
        }
    }

    fn entry(&self, path: &RelPath, node: &Option<Vec<u8>>) -> FileEntry {
        // Not a time, but it differs when the content does.
        let mut version = DefaultHasher::new();
        node.hash(&mut version);
        FileEntry {
            path: path.clone(),
            kind: if node.is_none() {
                FileKind::Folder
            } else {
                FileKind::of(path)
            },
            size: node.as_ref().map_or(0, |b| b.len() as u64),
            modified: SystemTime::UNIX_EPOCH + Duration::from_secs(version.finish() >> 32),
            downloaded: !self.placeholders.contains(path),
        }
    }
}

impl MemoryStorage {
    pub fn new<'a>(files: impl IntoIterator<Item = (&'a str, &'a str)>) -> Self {
        let storage = Self::default();
        for (path, text) in files {
            let path = RelPath::new(path).expect("a valid test path");
            storage
                .create_file(&path, text.as_bytes())
                .expect("a new test file");
        }
        storage
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0
            .lock()
            .expect("no test panicked while holding the lock")
    }

    /// Another vault with the same files and folders.
    pub fn copy(&self) -> Self {
        let nodes = self.state().nodes.clone();
        Self(Arc::new(Mutex::new(State {
            nodes,
            ..State::default()
        })))
    }

    /// Every file and its content.
    pub fn files(&self) -> BTreeMap<String, String> {
        let state = self.state();
        let files = state.nodes.iter().filter_map(|(path, node)| {
            Some((
                path.to_string(),
                String::from_utf8_lossy(node.as_ref()?).into_owned(),
            ))
        });
        files.collect()
    }

    /// Reports changes made through the methods of `Storage`, as if another program made them.
    pub fn report(&self, change: Change) {
        let handler = self.state().handler.clone();
        if let Some(handler) = handler {
            handler(change);
        }
    }

    /// Writes as another program would, then reports the change.
    pub fn write_outside(&self, path: &RelPath, bytes: Option<&[u8]>) {
        {
            let mut state = self.state();
            match bytes {
                Some(bytes) => {
                    state.add_parents(path);
                    state.nodes.insert(path.clone(), Some(bytes.to_vec()));
                }
                None => {
                    state.nodes.remove(path);
                }
            }
        }
        self.report(Change::Paths(vec![path.clone()]));
    }

    /// From now on, saving, renaming or listing this path fails.
    pub fn fail_writes(&self, path: &RelPath) {
        self.state().failing.insert(path.clone());
    }

    /// Makes a file look like it's in iCloud only.
    pub fn evict(&self, path: &RelPath) {
        self.state().placeholders.insert(path.clone());
    }
}

impl Storage for MemoryStorage {
    fn list(&self, folder: Option<&RelPath>) -> Result<Listing> {
        let state = self.state();
        if let Some(folder) = folder {
            state.check(folder)?;
            if !matches!(state.nodes.get(folder), Some(None)) {
                return Err(Error::NotFound(folder.clone()));
            }
        }
        let mut out = Listing::default();
        for (path, node) in &state.nodes {
            if path.parent().as_ref() != folder {
                continue;
            }
            match state.entry(path, node) {
                entry if entry.kind == FileKind::Other => out.others.push(path.name().into()),
                entry => out.entries.push(entry),
            }
        }
        Ok(out)
    }

    fn stat(&self, path: &RelPath) -> Result<Option<FileEntry>> {
        let state = self.state();
        Ok(state
            .taken(path)
            .map(|path| state.entry(path, &state.nodes[path])))
    }

    fn read(&self, path: &RelPath, mode: ReadMode) -> Result<FileContent> {
        let mut state = self.state();
        if state.placeholders.contains(path) {
            if mode == ReadMode::LocalOnly {
                return Err(Error::NotDownloaded(path.clone()));
            }
            state.placeholders.remove(path);
        }
        match state.nodes.get(path) {
            Some(Some(bytes)) => Ok(FileContent::new(bytes.clone())),
            _ => Err(Error::NotFound(path.clone())),
        }
    }

    fn save(&self, path: &RelPath, bytes: &[u8], base: ContentHash) -> Result<SaveOutcome> {
        let mut state = self.state();
        state.check(path)?;
        let Some(Some(current)) = state.nodes.get_mut(path) else {
            return Ok(SaveOutcome::Missing);
        };
        let (now, new) = (ContentHash::of(current), ContentHash::of(bytes));
        if now != base && now != new {
            return Ok(SaveOutcome::Conflict);
        }
        *current = bytes.to_vec();
        Ok(SaveOutcome::Saved(new))
    }

    fn create_file(&self, path: &RelPath, bytes: &[u8]) -> Result<()> {
        let mut state = self.state();
        if state.taken(path).is_some() {
            return Err(Error::AlreadyExists(path.clone()));
        }
        state.add_parents(path);
        state.nodes.insert(path.clone(), Some(bytes.to_vec()));
        Ok(())
    }

    fn create_folder(&self, path: &RelPath) -> Result<()> {
        let mut state = self.state();
        if state.taken(path).is_some() {
            return Err(Error::AlreadyExists(path.clone()));
        }
        state.add_parents(path);
        state.nodes.insert(path.clone(), None);
        Ok(())
    }

    fn rename(&self, from: &RelPath, to: &RelPath) -> Result<()> {
        let mut state = self.state();
        state.check(from)?;
        if from == to {
            return Ok(());
        }
        if !state.nodes.contains_key(from) {
            return Err(Error::NotFound(from.clone()));
        }
        if from.contains(to) {
            return Err(Error::InvalidPath(to.to_string()));
        }
        if state.taken(to).is_some_and(|taken| taken != from) {
            return Err(Error::AlreadyExists(to.clone()));
        }
        let moving: Vec<_> = state
            .nodes
            .keys()
            .filter(|k| from.contains(k))
            .cloned()
            .collect();
        for old in moving {
            let node = state.nodes.remove(&old).expect("just listed");
            let new = format!("{to}{}", &old.as_str()[from.as_str().len()..]);
            state.nodes.insert(RelPath::new(new)?, node);
        }
        state.add_parents(to);
        Ok(())
    }

    fn trash(&self, path: &RelPath) -> Result<()> {
        let mut state = self.state();
        if !state.nodes.contains_key(path) {
            return Err(Error::NotFound(path.clone()));
        }
        state.nodes.retain(|k, _| !path.contains(k));
        Ok(())
    }

    fn watch(&self, on_change: ChangeHandler) -> Result<WatchGuard> {
        self.state().handler = Some(Arc::new(on_change));
        Ok(WatchGuard(Box::new(())))
    }
}
