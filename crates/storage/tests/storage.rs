use mdvault_storage::*;
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::time::Duration;

fn p(path: &str) -> RelPath {
    RelPath::new(path).unwrap()
}

struct Vault {
    dir: tempfile::TempDir,
    root: PathBuf,
    storage: DiskStorage,
}

fn vault() -> Vault {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    fs::create_dir(&root).unwrap();
    let storage = DiskStorage::open(&root, &dir.path().join("data")).unwrap();
    Vault { dir, root, storage }
}

/// Behaviour every kind of storage must share, so engine tests in memory mean something.
fn contract(s: &dyn Storage) {
    s.create_file(&p("dir/a.md"), b"one").unwrap();
    assert!(matches!(
        s.create_file(&p("dir/a.md"), b"x"),
        Err(Error::AlreadyExists(_))
    ));
    assert!(matches!(
        s.create_folder(&p("dir")),
        Err(Error::AlreadyExists(_))
    ));

    let read = s.read(&p("dir/a.md"), ReadMode::Download).unwrap();
    assert_eq!(
        (read.bytes.as_slice(), read.hash),
        (&b"one"[..], ContentHash::of(b"one"))
    );

    let two = ContentHash::of(b"two");
    assert_eq!(
        s.save(&p("dir/a.md"), b"two", read.hash).unwrap(),
        SaveOutcome::Saved(two)
    );
    // Repeating a save that already happened is fine. Starting from an old version is not.
    assert_eq!(
        s.save(&p("dir/a.md"), b"two", read.hash).unwrap(),
        SaveOutcome::Saved(two)
    );
    assert_eq!(
        s.save(&p("dir/a.md"), b"three", read.hash).unwrap(),
        SaveOutcome::Conflict
    );
    assert_eq!(
        s.save(&p("gone.md"), b"x", two).unwrap(),
        SaveOutcome::Missing
    );
    assert_eq!(s.stat(&p("gone.md")).unwrap(), None);

    s.create_file(&p("b.md"), b"b").unwrap();
    assert!(matches!(
        s.rename(&p("dir/a.md"), &p("b.md")),
        Err(Error::AlreadyExists(_))
    ));
    assert!(matches!(
        s.rename(&p("none.md"), &p("c.md")),
        Err(Error::NotFound(_))
    ));
    assert!(matches!(
        s.rename(&p("dir"), &p("dir/sub")),
        Err(Error::InvalidPath(_))
    ));
    s.rename(&p("b.md"), &p("B.md")).unwrap();
    assert_eq!(s.stat(&p("b.md")).unwrap().unwrap().path, p("B.md"));
    s.rename(&p("dir"), &p("new/place")).unwrap();

    s.create_file(&p("new/c.docx"), b"c").unwrap();
    let list = |folder: Option<&str>| {
        let mut found = s.list(folder.map(p).as_ref()).unwrap();
        found.entries.sort_by(|a, b| a.path.cmp(&b.path));
        let entries = found.entries.into_iter();
        let entries: Vec<_> = entries.map(|e| (e.path.to_string(), e.kind)).collect();
        (entries, found.others)
    };
    let expected = [("B.md", FileKind::Markdown), ("new", FileKind::Folder)];
    let expected = expected.map(|(path, kind)| (path.to_string(), kind));
    assert_eq!(list(None), (expected.to_vec(), vec![]));
    let place = ("new/place".to_string(), FileKind::Folder);
    assert_eq!(list(Some("new")), (vec![place], vec!["c.docx".into()]));
    assert!(matches!(s.list(Some(&p("gone"))), Err(Error::NotFound(_))));
    assert_eq!(
        s.read(&p("new/place/a.md"), ReadMode::LocalOnly)
            .unwrap()
            .bytes,
        b"two"
    );
}

#[test]
fn disk_follows_the_contract() {
    contract(&vault().storage);
}

#[test]
fn memory_follows_the_contract() {
    contract(&MemoryStorage::default());
}

#[test]
fn paths_cannot_leave_the_vault_or_be_hidden() {
    for bad in [
        "",
        "/etc/passwd",
        "../x",
        "a/../../x",
        "a//b",
        "a/",
        ".git/config",
        "a/.obsidian/x",
        ".",
        "a\0b",
    ] {
        assert!(RelPath::new(bad).is_err(), "{bad:?}");
    }
    assert!(p("a").contains(&p("a/b")));
    assert!(!p("a").contains(&p("ab")));
}

#[test]
fn links_leading_outside_are_refused() {
    let v = vault();
    let outside = v.dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("secret.md"), "secret").unwrap();
    symlink(&outside, v.root.join("folder")).unwrap();
    symlink(outside.join("secret.md"), v.root.join("file.md")).unwrap();
    fs::write(v.root.join("real.md"), "real").unwrap();
    symlink(v.root.join("real.md"), v.root.join("inside.md")).unwrap();
    symlink(outside.join("secret.md"), v.root.join("file.docx")).unwrap();

    let s = &v.storage;
    let hash = ContentHash::of(b"secret");
    assert!(matches!(
        s.read(&p("file.md"), ReadMode::Download),
        Err(Error::OutsideVault(_))
    ));
    assert!(matches!(
        s.read(&p("folder/secret.md"), ReadMode::Download),
        Err(Error::OutsideVault(_))
    ));
    assert!(matches!(
        s.save(&p("file.md"), b"x", hash),
        Err(Error::OutsideVault(_))
    ));
    assert!(matches!(
        s.create_file(&p("folder/new.md"), b"x"),
        Err(Error::OutsideVault(_))
    ));
    assert!(matches!(
        s.create_file(&p("folder/deep/new.md"), b"x"),
        Err(Error::OutsideVault(_))
    ));
    assert!(matches!(
        s.rename(&p("real.md"), &p("folder/r.md")),
        Err(Error::OutsideVault(_))
    ));
    assert!(matches!(
        s.trash(&p("folder/secret.md")),
        Err(Error::OutsideVault(_))
    ));
    assert_eq!(fs::read_dir(&outside).unwrap().count(), 1);

    let mut names: Vec<_> = s
        .list(None)
        .unwrap()
        .entries
        .into_iter()
        .map(|e| e.path.to_string())
        .collect();
    names.sort();
    assert_eq!(names, ["inside.md", "real.md"]);
    // Of other files only the name is looked at. `stat` leaves out those that lead outside.
    assert_eq!(s.stat(&p("file.docx")).unwrap(), None);
    assert!(s.list(Some(&p("folder"))).is_err());

    // Saving through a link inside the vault updates the real file and keeps the link.
    let saved = s
        .save(&p("inside.md"), b"new", ContentHash::of(b"real"))
        .unwrap();
    assert!(matches!(saved, SaveOutcome::Saved(_)));
    assert!(v.root.join("inside.md").is_symlink());
    assert_eq!(fs::read(v.root.join("real.md")).unwrap(), b"new");
}

#[test]
fn saving_keeps_metadata_and_exact_bytes() {
    let v = vault();
    let file = v.root.join("a.md");
    let bytes = b"\xEF\xBB\xBFone\r\ntwo\nthree\r";
    fs::write(&file, bytes).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).unwrap();
    let tag = std::process::Command::new("xattr")
        .args(["-w", "com.example.tag", "red"])
        .arg(&file)
        .status();
    assert!(tag.unwrap().success());
    let created = fs::metadata(&file).unwrap().created().unwrap();

    let read = v.storage.read(&p("a.md"), ReadMode::Download).unwrap();
    assert_eq!(read.bytes, bytes);
    std::thread::sleep(Duration::from_millis(20));
    let mut new = read.bytes.clone();
    new.extend(b"four");
    assert!(matches!(
        v.storage.save(&p("a.md"), &new, read.hash).unwrap(),
        SaveOutcome::Saved(_)
    ));

    let meta = fs::metadata(&file).unwrap();
    assert_eq!(fs::read(&file).unwrap(), new);
    assert_eq!(meta.permissions().mode() & 0o777, 0o640);
    assert_eq!(meta.created().unwrap(), created);
    assert!(meta.modified().unwrap() > created);
    let tag = std::process::Command::new("xattr")
        .args(["-p", "com.example.tag"])
        .arg(&file)
        .output()
        .unwrap();
    assert_eq!(tag.stdout, b"red\n");
    // Nothing left behind, in the vault or in the temp folder.
    assert_eq!(fs::read_dir(&v.root).unwrap().count(), 1);
    assert_eq!(
        fs::read_dir(v.dir.path().join("data/tmp")).unwrap().count(),
        0
    );
}

#[test]
fn locked_files_are_not_replaced() {
    let v = vault();
    let file = v.root.join("a.md");
    fs::write(&file, "one").unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o444)).unwrap();
    assert!(
        v.storage
            .save(&p("a.md"), b"two", ContentHash::of(b"one"))
            .is_err()
    );
    assert_eq!(fs::read(&file).unwrap(), b"one");
}

#[test]
fn read_only_refuses_every_write() {
    let v = vault();
    fs::write(v.root.join("a.md"), "one").unwrap();
    let s = ReadOnlyStorage(std::sync::Arc::new(v.storage));
    let hash = s.read(&p("a.md"), ReadMode::Download).unwrap().hash;
    assert!(matches!(
        s.save(&p("a.md"), b"two", hash),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(
        s.create_file(&p("b.md"), b""),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(s.create_folder(&p("b")), Err(Error::ReadOnly)));
    assert!(matches!(
        s.rename(&p("a.md"), &p("b.md")),
        Err(Error::ReadOnly)
    ));
    assert!(matches!(s.trash(&p("a.md")), Err(Error::ReadOnly)));
    assert_eq!(fs::read(v.root.join("a.md")).unwrap(), b"one");
}

#[test]
fn concurrent_saves_never_mix_or_lose_a_winner() {
    let v = vault();
    fs::write(v.root.join("a.md"), "0").unwrap();
    let wins = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for t in 0..4 {
            let (s, wins) = (&v.storage, &wins);
            scope.spawn(move || {
                for i in 0..25 {
                    let read = s.read(&p("a.md"), ReadMode::Download).unwrap();
                    let mut next = read.bytes;
                    next.extend(format!("\n{t}-{i}").bytes());
                    if let SaveOutcome::Saved(_) = s.save(&p("a.md"), &next, read.hash).unwrap() {
                        wins.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }
                }
            });
        }
    });
    let lines = fs::read_to_string(v.root.join("a.md"))
        .unwrap()
        .lines()
        .count();
    assert_eq!(lines - 1, wins.load(std::sync::atomic::Ordering::SeqCst));
    assert!(lines > 25);
}

#[test]
fn watching_reports_outside_changes() {
    let v = vault();
    let (send, receive) = channel();
    let guard = v
        .storage
        .watch(Box::new(move |change| drop(send.send(change))))
        .unwrap();
    std::thread::sleep(Duration::from_millis(300));

    let wait_for = |wanted: &str| {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while std::time::Instant::now() < deadline {
            match receive.recv_timeout(Duration::from_secs(1)) {
                Ok(Change::Rescan) => return,
                Ok(Change::Paths(paths)) => {
                    assert!(!paths.iter().any(|p| p.as_str().contains(".hidden")));
                    if paths.contains(&p(wanted)) {
                        return;
                    }
                }
                Err(_) => {}
            }
        }
        panic!("no change reported for {wanted}");
    };
    fs::write(v.root.join(".hidden"), "x").unwrap();
    fs::write(v.root.join("여행.md"), "x").unwrap();
    wait_for("여행.md");
    fs::create_dir(v.root.join("d")).unwrap();
    fs::rename(v.root.join("여행.md"), v.root.join("d/b.md")).unwrap();
    wait_for("d/b.md");
    fs::remove_file(v.root.join("d/b.md")).unwrap();
    wait_for("d/b.md");
    drop(guard);
}

#[test]
fn hidden_folders_are_only_named() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("v");
    fs::create_dir_all(root.join(".git/deep")).unwrap();
    fs::write(root.join(".hidden.md"), "").unwrap();
    let s = DiskStorage::open(&root, &dir.path().join("data")).unwrap();
    let found = s.list(None).unwrap();
    assert_eq!(found.hidden, [".git"]);
    assert!(found.entries.is_empty() && found.others.is_empty());
}

#[test]
fn records_are_private_and_can_be_set_aside() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("choices/a.json");
    let record = DiskRecord(file.clone());
    record.store(b"one").unwrap();
    assert_eq!(
        fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    record.set_aside().unwrap();
    assert_eq!(record.load().unwrap(), None);
    assert_eq!(fs::read(file.with_extension("unreadable")).unwrap(), b"one");
}
