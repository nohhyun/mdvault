use mdvault_engine::Vault;
use mdvault_storage::DiskStorage;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use ts_rs::TS;

/// What the window had open, kept per vault.
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct Session {
    pub tabs: Vec<String>,
    pub active: Option<String>,
    /// The tree leaves out files that aren't notes.
    pub only_notes: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    last_vault: Option<PathBuf>,
    window: Option<(f64, f64)>,
    sessions: HashMap<PathBuf, Session>,
    /// Whether to offer preview versions as updates.
    previews: bool,
}

pub struct OpenVault {
    pub id: u32,
    pub root: PathBuf,
    pub vault: Arc<Vault>,
    pub disk: Arc<DiskStorage>,
}

pub struct AppState {
    /// Holds one vault today. Nothing outside `set_open` relies on that.
    open: Mutex<HashMap<u32, Arc<OpenVault>>>,
    next_id: AtomicU32,
    settings: Mutex<Settings>,
    exported: Mutex<Option<PathBuf>>,
    pub data: PathBuf,
    pub read_only: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl AppState {
    pub fn new(data: PathBuf, read_only: bool) -> Self {
        let settings = fs::read(data.join("settings.json"));
        let settings = settings
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default();
        Self {
            open: Mutex::default(),
            next_id: AtomicU32::new(1),
            settings: Mutex::new(settings),
            exported: Mutex::default(),
            data,
            read_only,
        }
    }

    pub fn get(&self, id: u32) -> Option<Arc<OpenVault>> {
        lock(&self.open).get(&id).cloned()
    }

    pub fn find(&self, root: &Path) -> Option<Arc<OpenVault>> {
        lock(&self.open).values().find(|v| v.root == root).cloned()
    }

    pub fn current(&self) -> Option<PathBuf> {
        lock(&self.open).values().next().map(|v| v.root.clone())
    }

    /// Fails if an open vault has a rename to finish or undo first.
    pub fn check_no_open_rename(&self) -> mdvault_engine::Result<()> {
        let open: Vec<_> = lock(&self.open).values().cloned().collect();
        open.iter()
            .try_for_each(|open| open.vault.check_no_open_rename())
    }

    pub fn new_id(&self) -> u32 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Makes this the open vault, closing any other.
    pub fn set_open(&self, vault: Arc<OpenVault>) -> io::Result<()> {
        lock(&self.settings).last_vault = Some(vault.root.clone());
        let mut open = lock(&self.open);
        open.clear();
        open.insert(vault.id, vault);
        drop(open);
        self.save_settings()
    }

    pub fn last_vault(&self) -> Option<PathBuf> {
        lock(&self.settings).last_vault.clone()
    }

    /// The last file made by an export.
    pub fn exported(&self) -> Option<PathBuf> {
        lock(&self.exported).clone()
    }

    pub fn set_exported(&self, file: PathBuf) {
        *lock(&self.exported) = Some(file);
    }

    pub fn window(&self) -> (f64, f64) {
        lock(&self.settings).window.unwrap_or((1200.0, 800.0))
    }

    pub fn set_window(&self, size: (f64, f64)) -> io::Result<()> {
        lock(&self.settings).window = Some(size);
        self.save_settings()
    }

    pub fn previews(&self) -> bool {
        lock(&self.settings).previews
    }

    pub fn set_previews(&self, include: bool) -> io::Result<()> {
        lock(&self.settings).previews = include;
        self.save_settings()
    }

    pub fn session(&self, root: &Path) -> Session {
        lock(&self.settings)
            .sessions
            .get(root)
            .cloned()
            .unwrap_or_default()
    }

    pub fn set_session(&self, root: &Path, session: Session) -> io::Result<()> {
        lock(&self.settings)
            .sessions
            .insert(root.to_owned(), session);
        self.save_settings()
    }

    fn save_settings(&self) -> io::Result<()> {
        let settings = lock(&self.settings);
        fs::create_dir_all(&self.data)?;
        let temp = self.data.join("settings.tmp");
        fs::write(&temp, serde_json::to_vec_pretty(&*settings)?)?;
        fs::rename(temp, self.data.join("settings.json"))
    }
}
