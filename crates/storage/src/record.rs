use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::Mutex;

/// Holds one record that must survive a crash.
pub trait RecordStore: Send + Sync {
    fn load(&self) -> io::Result<Option<Vec<u8>>>;
    /// Replaces the record in one step.
    fn store(&self, record: &[u8]) -> io::Result<()>;
    fn clear(&self) -> io::Result<()>;
    /// Keeps a record that can't be used, but out of the way.
    fn set_aside(&self) -> io::Result<()>;
}

/// A record in a file in the app's data folder.
pub struct DiskRecord(pub PathBuf);

impl RecordStore for DiskRecord {
    fn load(&self) -> io::Result<Option<Vec<u8>>> {
        match fs::read(&self.0) {
            Ok(record) => Ok(Some(record)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn store(&self, record: &[u8]) -> io::Result<()> {
        if let Some(folder) = self.0.parent() {
            fs::create_dir_all(folder)?;
        }
        let temp = self.0.with_extension("tmp");
        // It can hold names and content that others shouldn't see.
        let mut options = OpenOptions::new();
        let options = options.write(true).create(true).truncate(true).mode(0o600);
        let mut file = options.open(&temp)?;
        file.write_all(record)?;
        file.sync_all()?;
        fs::rename(temp, &self.0)
    }

    fn clear(&self) -> io::Result<()> {
        match fs::remove_file(&self.0) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    }

    fn set_aside(&self) -> io::Result<()> {
        fs::rename(&self.0, self.0.with_extension("unreadable"))
    }
}

/// For tests.
#[derive(Default)]
pub struct MemoryRecord(Mutex<Option<Vec<u8>>>);

impl RecordStore for MemoryRecord {
    fn load(&self) -> io::Result<Option<Vec<u8>>> {
        Ok(self.0.lock().expect("not poisoned").clone())
    }

    fn store(&self, record: &[u8]) -> io::Result<()> {
        *self.0.lock().expect("not poisoned") = Some(record.to_vec());
        Ok(())
    }

    fn clear(&self) -> io::Result<()> {
        *self.0.lock().expect("not poisoned") = None;
        Ok(())
    }

    fn set_aside(&self) -> io::Result<()> {
        self.clear()
    }
}
