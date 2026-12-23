//! Everything that touches the disk. This crate knows nothing about Markdown or the index.

mod disk;
mod icloud;
mod memory;
mod path;
mod read_only;
mod record;
mod sys;
mod watch;

pub use disk::DiskStorage;
pub use memory::MemoryStorage;
pub use path::RelPath;
pub use read_only::ReadOnlyStorage;
pub use record::{DiskRecord, MemoryRecord, RecordStore};

use std::any::Any;
use std::io;
use std::time::SystemTime;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a valid vault path: {0:?}")]
    InvalidPath(String),
    #[error("{0} is outside the vault")]
    OutsideVault(RelPath),
    #[error("{0} does not exist")]
    NotFound(RelPath),
    #[error("{0} already exists")]
    AlreadyExists(RelPath),
    #[error("{0} is in iCloud and not downloaded")]
    NotDownloaded(RelPath),
    #[error("the vault is open read-only")]
    ReadOnly,
    #[error("{path}: {source}")]
    Io { path: RelPath, source: io::Error },
    #[error("could not watch the vault: {0}")]
    Watch(String),
}

impl Error {
    /// Names the file in an I/O error, giving the common cases their own variants.
    pub(crate) fn io(path: &RelPath, source: io::Error) -> Self {
        match source.kind() {
            io::ErrorKind::NotFound => Self::NotFound(path.clone()),
            io::ErrorKind::AlreadyExists => Self::AlreadyExists(path.clone()),
            _ if source.raw_os_error() == Some(libc::EDEADLK) => Self::NotDownloaded(path.clone()),
            _ => Self::Io {
                path: path.clone(),
                source,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileKind {
    Folder,
    Markdown,
    Image,
    Pdf,
    Html,
    Other,
}

impl FileKind {
    pub fn of(path: &RelPath) -> Self {
        match path.extension().map(|e| e.to_ascii_lowercase()).as_deref() {
            Some("md" | "markdown") => Self::Markdown,
            Some(
                "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "heic" | "heif" | "avif" | "bmp",
            ) => Self::Image,
            Some("pdf") => Self::Pdf,
            Some("html" | "htm") => Self::Html,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileEntry {
    pub path: RelPath,
    pub kind: FileKind,
    pub size: u64,
    pub modified: SystemTime,
    /// False for iCloud files whose content isn't on this Mac.
    pub downloaded: bool,
}

/// What a folder holds directly.
#[derive(Debug, Default)]
pub struct Listing {
    /// Folders, and files of the kinds mdvault can show.
    pub entries: Vec<FileEntry>,
    /// Names of all other files. Asking for more than their names is what makes listing a
    /// large folder slow. `stat` tells which of them count as files of the vault.
    pub others: Vec<String>,
    /// Names of hidden folders. They are no valid paths, so nothing can be done with them.
    pub hidden: Vec<String>,
}

/// Identifies the exact bytes of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ContentHash([u8; 32]);

impl ContentHash {
    pub fn of(bytes: &[u8]) -> Self {
        Self(*blake3::hash(bytes).as_bytes())
    }

    pub fn to_hex(self) -> String {
        self.0.iter().map(|b| format!("{b:02x}")).collect()
    }

    pub fn from_hex(s: &str) -> Option<Self> {
        if s.len() != 64 || !s.is_ascii() {
            return None;
        }
        let mut out = [0; 32];
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self(out))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileContent {
    pub bytes: Vec<u8>,
    pub hash: ContentHash,
}

impl FileContent {
    pub(crate) fn new(bytes: Vec<u8>) -> Self {
        Self {
            hash: ContentHash::of(&bytes),
            bytes,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReadMode {
    /// The user asked for this file: download it from iCloud if needed.
    Download,
    /// Background work: fail with `NotDownloaded` instead of downloading.
    LocalOnly,
}

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveOutcome {
    Saved(ContentHash),
    /// The file on disk isn't the version the caller started from. Nothing was overwritten.
    Conflict,
    /// The file no longer exists. Nothing was written.
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Something happened at these paths. Look again to find out what.
    Paths(Vec<RelPath>),
    /// Changes were missed. Scan the whole vault again.
    Rescan,
}

pub type ChangeHandler = Box<dyn Fn(Change) + Send + Sync>;

/// Watching stops when this is dropped.
pub struct WatchGuard(#[allow(dead_code)] Box<dyn Any + Send + Sync>);

pub trait Storage: Send + Sync {
    /// The content of one folder, or of the vault's top level. Never downloads anything.
    fn list(&self, folder: Option<&RelPath>) -> Result<Listing>;
    /// One entry, or `None` if it doesn't exist. Never downloads anything.
    /// The entry's path has the spelling used on disk, which can differ in case from `path`.
    fn stat(&self, path: &RelPath) -> Result<Option<FileEntry>>;
    fn read(&self, path: &RelPath, mode: ReadMode) -> Result<FileContent>;
    /// Replaces a file, only if it still holds the version identified by `base`.
    fn save(&self, path: &RelPath, bytes: &[u8], base: ContentHash) -> Result<SaveOutcome>;
    /// Creates a file and any missing parent folders. Never overwrites.
    fn create_file(&self, path: &RelPath, bytes: &[u8]) -> Result<()>;
    fn create_folder(&self, path: &RelPath) -> Result<()>;
    /// Renames or moves a file or folder. Never overwrites.
    fn rename(&self, from: &RelPath, to: &RelPath) -> Result<()>;
    fn trash(&self, path: &RelPath) -> Result<()>;
    fn watch(&self, on_change: ChangeHandler) -> Result<WatchGuard>;
}
