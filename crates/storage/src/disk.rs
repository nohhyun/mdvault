use crate::icloud::{NoDownloads, is_placeholder};
use crate::{
    ChangeHandler, ContentHash, Error, FileContent, FileEntry, FileKind, ReadMode, RelPath, Result,
    SaveOutcome, Storage, WatchGuard, sys, watch,
};
use std::fs::{self, File, FileTimes, Metadata, OpenOptions};
use std::io::{self, Write};
use std::os::darwin::fs::FileTimesExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

/// Old temporary files are kept this long, in case they are needed for recovery.
const KEEP_TEMP: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// A vault folder on disk.
pub struct DiskStorage {
    /// Canonical, so containment checks can compare prefixes.
    root: PathBuf,
    /// Where new versions are written before being swapped in. Outside the vault, so
    /// iCloud never sees them.
    temp: PathBuf,
    /// Held for the whole of every write, so writes never interleave.
    writing: Mutex<()>,
}

impl DiskStorage {
    fn write_lock(&self) -> MutexGuard<'_, ()> {
        // The lock guards no data, so a panic elsewhere can't have left it inconsistent.
        self.writing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn open(root: &Path, data_dir: &Path) -> io::Result<Self> {
        let root = root.canonicalize()?;
        if !root.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        let temp = data_dir.join("tmp");
        fs::create_dir_all(&temp)?;
        remove_old_files(&temp);
        Ok(Self {
            root,
            temp,
            writing: Mutex::new(()),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The real location of something that exists, checked to be inside the vault.
    pub fn locate(&self, path: &RelPath) -> Result<PathBuf> {
        let real = self
            .root
            .join(path.as_str())
            .canonicalize()
            .map_err(|e| Error::io(path, e))?;
        self.check_inside(path, real)
    }

    fn check_inside(&self, path: &RelPath, real: PathBuf) -> Result<PathBuf> {
        if real.starts_with(&self.root) {
            Ok(real)
        } else {
            Err(Error::OutsideVault(path.clone()))
        }
    }

    /// The location of the entry itself: a link is not followed, but its folder is checked.
    fn locate_entry(&self, path: &RelPath) -> Result<PathBuf> {
        let parent = match path.parent() {
            Some(parent) => self.locate(&parent).map_err(|e| match e {
                Error::NotFound(_) => Error::NotFound(path.clone()),
                e => e,
            })?,
            None => self.root.clone(),
        };
        Ok(parent.join(path.name()))
    }

    /// The location for something new. Creates missing parent folders.
    fn locate_new(&self, path: &RelPath) -> Result<PathBuf> {
        if let Some(parent) = path.parent() {
            // Check the part that exists before creating anything below it.
            let mut existing = Some(parent.clone());
            while let Some(folder) = existing {
                match self.locate(&folder) {
                    Ok(_) => break,
                    Err(Error::NotFound(_)) => existing = folder.parent(),
                    Err(e) => return Err(e),
                }
            }
            fs::create_dir_all(self.root.join(parent.as_str())).map_err(|e| Error::io(path, e))?;
        }
        self.locate_entry(path)
    }

    /// `path` as spelled on disk, for volumes that ignore case.
    fn stored_path(&self, path: &RelPath) -> Result<RelPath> {
        let mut names = Vec::new();
        let mut current = Some(path.clone());
        while let Some(path) = current {
            let location = self.root.join(path.as_str());
            names.push(sys::stored_name(&location).map_err(|e| Error::io(&path, e))?);
            current = path.parent();
        }
        names.reverse();
        RelPath::new(names.join("/"))
    }

    fn entry(&self, path: RelPath, meta: &Metadata) -> FileEntry {
        FileEntry {
            kind: if meta.is_dir() {
                FileKind::Folder
            } else {
                FileKind::of(&path)
            },
            path,
            size: if meta.is_dir() { 0 } else { meta.len() },
            modified: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            downloaded: !is_placeholder(meta),
        }
    }

    /// Metadata of a visible entry. Links count only if they lead to a file in the vault;
    /// links to folders are skipped because they could form loops.
    fn visible_meta(&self, path: &RelPath, location: &Path) -> io::Result<Option<Metadata>> {
        let meta = fs::symlink_metadata(location)?;
        if !meta.is_symlink() {
            return Ok((meta.is_dir() || meta.is_file()).then_some(meta));
        }
        let Ok(real) = self.locate(path) else {
            return Ok(None);
        };
        let meta = fs::metadata(real)?;
        Ok(meta.is_file().then_some(meta))
    }

    fn scan_folder(&self, folder: Option<&RelPath>, out: &mut Vec<FileEntry>) -> Result<()> {
        let location = folder.map_or(self.root.clone(), |f| self.root.join(f.as_str()));
        let children = match fs::read_dir(&location) {
            Ok(children) => children,
            Err(e) => match folder {
                // One unreadable folder shouldn't hide the rest of the vault.
                Some(_) => return Ok(()),
                None => {
                    return Err(Error::Io {
                        path: RelPath::new("vault")?,
                        source: e,
                    });
                }
            },
        };
        for child in children.flatten() {
            let Ok(name) = child.file_name().into_string() else {
                continue;
            };
            let path = match folder {
                Some(folder) => format!("{folder}/{name}"),
                None => name,
            };
            // Hidden names are not valid paths, which skips them here.
            let Ok(path) = RelPath::new(path) else {
                continue;
            };
            let Ok(Some(meta)) = self.visible_meta(&path, &child.path()) else {
                continue;
            };
            let entry = self.entry(path, &meta);
            let descend = entry.kind == FileKind::Folder && entry.downloaded;
            let path = descend.then(|| entry.path.clone());
            out.push(entry);
            if let Some(path) = path {
                self.scan_folder(Some(&path), out)?;
            }
        }
        Ok(())
    }

    /// A new name for a temporary file on the same volume as `target`.
    fn temp_path(&self, target: &Path) -> io::Result<PathBuf> {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!(".mdvault-{}-{n}.tmp", std::process::id());
        let folder = target.parent().ok_or(io::ErrorKind::NotFound)?;
        let same_volume = fs::metadata(&self.temp)?.dev() == fs::metadata(folder)?.dev();
        Ok(if same_volume {
            self.temp.join(name)
        } else {
            folder.join(name)
        })
    }

    /// Writes the new version next to the old one, carrying over its metadata.
    fn write_temp(&self, target: &Path, temp: &Path, bytes: &[u8]) -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(temp)?;
        sys::copy_metadata(target, temp)?;
        file.write_all(bytes)?;
        let mut times = FileTimes::new().set_modified(SystemTime::now());
        if let Ok(created) = fs::metadata(target)?.created() {
            times = times.set_created(created);
        }
        file.set_times(times)?;
        file.sync_all()
    }

    /// Puts `temp` in place of `target`, making sure no other version is lost.
    fn swap_in(
        &self,
        target: &Path,
        temp: &Path,
        base: ContentHash,
        new: ContentHash,
    ) -> io::Result<SaveOutcome> {
        match sys::swap(temp, target) {
            Ok(()) => {}
            // This volume can't swap. A plain rename leaves a tiny gap since the check.
            Err(e) if sys::unsupported(&e) => {
                fs::rename(temp, target)?;
                return Ok(SaveOutcome::Saved(new));
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                fs::remove_file(temp)?;
                return Ok(SaveOutcome::Missing);
            }
            Err(e) => {
                let _ = fs::remove_file(temp);
                return Err(e);
            }
        }
        // `temp` now holds what we displaced. It must be the version we checked.
        if ContentHash::of(&fs::read(temp)?) == base {
            fs::remove_file(temp)?;
            return Ok(SaveOutcome::Saved(new));
        }
        // Another program wrote in between: give its version back.
        sys::swap(temp, target)?;
        if ContentHash::of(&fs::read(temp)?) == new {
            fs::remove_file(temp)?;
        }
        // Otherwise yet another version was displaced. It stays in the temp folder.
        Ok(SaveOutcome::Conflict)
    }
}

impl Storage for DiskStorage {
    fn scan(&self) -> Result<Vec<FileEntry>> {
        let _guard = NoDownloads::on_this_thread();
        let mut out = Vec::new();
        self.scan_folder(None, &mut out)?;
        Ok(out)
    }

    fn stat(&self, path: &RelPath) -> Result<Option<FileEntry>> {
        let _guard = NoDownloads::on_this_thread();
        let location = match self.locate_entry(path) {
            Ok(location) => location,
            Err(Error::NotFound(_)) => return Ok(None),
            Err(e) => return Err(e),
        };
        match self.visible_meta(path, &location) {
            Ok(Some(meta)) => {
                let path = self.stored_path(path)?;
                Ok(Some(self.entry(path, &meta)))
            }
            Ok(None) => Ok(None),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
                ) =>
            {
                Ok(None)
            }
            Err(e) => Err(Error::io(path, e)),
        }
    }

    fn read(&self, path: &RelPath, mode: ReadMode) -> Result<FileContent> {
        let _guard = (mode == ReadMode::LocalOnly).then(NoDownloads::on_this_thread);
        let real = self.locate(path)?;
        fs::read(real)
            .map(FileContent::new)
            .map_err(|e| Error::io(path, e))
    }

    fn save(&self, path: &RelPath, bytes: &[u8], base: ContentHash) -> Result<SaveOutcome> {
        let _writing = self.write_lock();
        let target = match self.locate(path) {
            Ok(target) => target,
            Err(Error::NotFound(_)) => return Ok(SaveOutcome::Missing),
            Err(e) => return Err(e),
        };
        let fail = |e| Error::io(path, e);
        // Replacing a file only needs access to its folder, so a locked file must be
        // checked for explicitly.
        OpenOptions::new()
            .append(true)
            .open(&target)
            .map_err(fail)?;
        let current = ContentHash::of(&fs::read(&target).map_err(fail)?);
        let new = ContentHash::of(bytes);
        // Already there, perhaps because an earlier attempt got further than it reported.
        if current == new {
            return Ok(SaveOutcome::Saved(new));
        }
        if current != base {
            return Ok(SaveOutcome::Conflict);
        }
        let temp = self.temp_path(&target).map_err(fail)?;
        if let Err(e) = self.write_temp(&target, &temp, bytes) {
            let _ = fs::remove_file(&temp);
            return Err(fail(e));
        }
        before_swap(&target);
        self.swap_in(&target, &temp, base, new).map_err(fail)
    }

    fn create_file(&self, path: &RelPath, bytes: &[u8]) -> Result<()> {
        let _writing = self.write_lock();
        let target = self.locate_new(path)?;
        let fail = |e| Error::io(path, e);
        let mut file = File::create_new(&target).map_err(fail)?;
        file.write_all(bytes)
            .and_then(|()| file.sync_all())
            .map_err(|e| {
                let _ = fs::remove_file(&target);
                fail(e)
            })
    }

    fn create_folder(&self, path: &RelPath) -> Result<()> {
        let _writing = self.write_lock();
        fs::create_dir(self.locate_new(path)?).map_err(|e| Error::io(path, e))
    }

    fn rename(&self, from: &RelPath, to: &RelPath) -> Result<()> {
        if from == to {
            return Ok(());
        }
        let _writing = self.write_lock();
        let source = self.locate_entry(from)?;
        let source_meta = fs::symlink_metadata(&source).map_err(|e| Error::io(from, e))?;
        if from.contains(to) {
            return Err(Error::InvalidPath(to.to_string()));
        }
        let target = self.locate_new(to)?;
        let fail = |e| Error::io(to, e);
        if let Ok(existing) = fs::symlink_metadata(&target) {
            let same = (existing.dev(), existing.ino()) == (source_meta.dev(), source_meta.ino());
            let same_folder = source.parent() == target.parent();
            if !(same && same_folder && names_match(from.name(), to.name())) {
                return Err(Error::AlreadyExists(to.clone()));
            }
            // Only the spelling changes, which needs a stop at another name.
            let step = source.with_file_name(format!(".mdvault-rename-{}", std::process::id()));
            sys::rename_new(&source, &step).map_err(fail)?;
            return sys::rename_new(&step, &target).map_err(|e| {
                let _ = sys::rename_new(&step, &source);
                fail(e)
            });
        }
        match sys::rename_new(&source, &target) {
            Err(e) if sys::unsupported(&e) => fs::rename(&source, &target).map_err(fail),
            result => result.map_err(fail),
        }
    }

    fn trash(&self, path: &RelPath) -> Result<()> {
        let _writing = self.write_lock();
        let location = self.locate_entry(path)?;
        fs::symlink_metadata(&location).map_err(|e| Error::io(path, e))?;
        move_to_trash(&location)
            .map(drop)
            .map_err(|e| Error::io(path, e))
    }

    fn watch(&self, on_change: ChangeHandler) -> Result<WatchGuard> {
        watch::watch(&self.root, on_change)
    }
}

/// Whether two names can mean the same file on a case-insensitive volume.
fn names_match(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase() || !a.is_ascii() || !b.is_ascii()
}

/// Returns where the item ended up.
fn move_to_trash(location: &Path) -> io::Result<Option<PathBuf>> {
    use objc2_foundation::{NSFileManager, NSString, NSURL};
    let text = location.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let url = NSURL::fileURLWithPath(&NSString::from_str(text));
    let mut result = None;
    NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut result))
        .map_err(|e| io::Error::other(e.localizedDescription().to_string()))?;
    Ok(result
        .and_then(|url| url.path())
        .map(|p| PathBuf::from(p.to_string())))
}

fn remove_old_files(folder: &Path) {
    for file in fs::read_dir(folder).into_iter().flatten().flatten() {
        // Status-change time: unlike the modified time, it isn't copied from the note.
        let changed = file
            .metadata()
            .map(|m| SystemTime::UNIX_EPOCH + Duration::from_secs(m.ctime().max(0) as u64));
        if changed.is_ok_and(|t| t.elapsed().is_ok_and(|age| age > KEEP_TEMP)) {
            let _ = fs::remove_file(file.path());
        }
    }
}

#[cfg(not(test))]
fn before_swap(_: &Path) {}

#[cfg(test)]
use tests::before_swap;

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    type Hook = Box<dyn FnOnce(&Path)>;
    thread_local!(static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) });

    /// Lets a test act as another program at the worst possible moment.
    pub fn before_swap(target: &Path) {
        if let Some(hook) = HOOK.take() {
            hook(target);
        }
    }

    fn vault() -> (tempfile::TempDir, DiskStorage, RelPath) {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir(dir.path().join("v")).unwrap();
        let s = DiskStorage::open(&dir.path().join("v"), &dir.path().join("data")).unwrap();
        (dir, s, RelPath::new("a.md").unwrap())
    }

    fn temp_count(s: &DiskStorage) -> usize {
        fs::read_dir(&s.temp).unwrap().count()
    }

    #[test]
    fn a_write_just_before_the_swap_survives() {
        let (_dir, s, a) = vault();
        s.create_file(&a, b"one").unwrap();
        HOOK.set(Some(Box::new(|t| fs::write(t, "theirs").unwrap())));
        assert_eq!(
            s.save(&a, b"mine", ContentHash::of(b"one")).unwrap(),
            SaveOutcome::Conflict
        );
        assert_eq!(fs::read(s.root.join("a.md")).unwrap(), b"theirs");
        assert_eq!(temp_count(&s), 0);
    }

    #[test]
    fn a_replacement_just_before_the_swap_survives() {
        let (dir, s, a) = vault();
        s.create_file(&a, b"one").unwrap();
        let other = dir.path().join("other");
        HOOK.set(Some(Box::new(move |t| {
            fs::write(&other, "theirs").unwrap();
            fs::rename(&other, t).unwrap();
        })));
        assert_eq!(
            s.save(&a, b"mine", ContentHash::of(b"one")).unwrap(),
            SaveOutcome::Conflict
        );
        assert_eq!(fs::read(s.root.join("a.md")).unwrap(), b"theirs");
    }

    #[test]
    fn a_delete_just_before_the_swap_is_respected() {
        let (_dir, s, a) = vault();
        s.create_file(&a, b"one").unwrap();
        HOOK.set(Some(Box::new(|t| fs::remove_file(t).unwrap())));
        assert_eq!(
            s.save(&a, b"mine", ContentHash::of(b"one")).unwrap(),
            SaveOutcome::Missing
        );
        assert!(!s.root.join("a.md").exists());
        assert_eq!(temp_count(&s), 0);
    }

    #[test]
    fn trash_keeps_the_content() {
        let (_dir, s, _) = vault();
        let name = format!("mdvault-test-{}.md", std::process::id());
        s.create_file(&RelPath::new(name.as_str()).unwrap(), b"x")
            .unwrap();
        let landed = move_to_trash(&s.root.join(&name))
            .unwrap()
            .expect("a location");
        assert!(!s.root.join(&name).exists());
        // Remove only the file this test put there.
        assert!(landed.to_string_lossy().contains("mdvault-test-"));
        assert_eq!(fs::read(&landed).unwrap(), b"x");
        fs::remove_file(landed).unwrap();
    }
}
