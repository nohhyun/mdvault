use std::sync::Arc;

use crate::{
    ChangeHandler, ContentHash, Error, FileContent, FileEntry, Listing, ReadMode, RelPath, Result,
    SaveOutcome, Storage, WatchGuard,
};

/// Refuses every write. Used to try the app on a vault without any risk to it.
pub struct ReadOnlyStorage(pub Arc<dyn Storage>);

impl Storage for ReadOnlyStorage {
    fn list(&self, folder: Option<&RelPath>) -> Result<Listing> {
        self.0.list(folder)
    }
    fn stat(&self, path: &RelPath) -> Result<Option<FileEntry>> {
        self.0.stat(path)
    }
    fn read(&self, path: &RelPath, mode: ReadMode) -> Result<FileContent> {
        self.0.read(path, mode)
    }
    fn watch(&self, on_change: ChangeHandler) -> Result<WatchGuard> {
        self.0.watch(on_change)
    }
    fn save(&self, _: &RelPath, _: &[u8], _: ContentHash) -> Result<SaveOutcome> {
        Err(Error::ReadOnly)
    }
    fn create_file(&self, _: &RelPath, _: &[u8]) -> Result<()> {
        Err(Error::ReadOnly)
    }
    fn create_folder(&self, _: &RelPath) -> Result<()> {
        Err(Error::ReadOnly)
    }
    fn rename(&self, _: &RelPath, _: &RelPath) -> Result<()> {
        Err(Error::ReadOnly)
    }
    fn trash(&self, _: &RelPath) -> Result<()> {
        Err(Error::ReadOnly)
    }
}
