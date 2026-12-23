//! Needs a real iCloud folder, so it runs only on request:
//! MDVAULT_ICLOUD_TEST_DIR=<new, empty iCloud folder> cargo test --test icloud -- --ignored --nocapture

use mdvault_storage::*;
use std::fs;
use std::os::darwin::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

fn is_placeholder(path: &Path) -> bool {
    fs::metadata(path).unwrap().st_flags() & 0x4000_0000 != 0
}

/// Works only once iCloud has finished uploading, so it also proves the upload happened.
fn evict(path: &Path) {
    let started = Instant::now();
    while started.elapsed() < Duration::from_secs(120) {
        let _ = Command::new("brctl")
            .arg("evict")
            .arg(path)
            .output()
            .unwrap();
        if is_placeholder(path) {
            println!("uploaded and evicted after {:?}", started.elapsed());
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    panic!("iCloud did not upload {path:?} in time");
}

#[test]
#[ignore = "needs a real iCloud folder"]
fn icloud() {
    let root = PathBuf::from(std::env::var("MDVAULT_ICLOUD_TEST_DIR").unwrap());
    assert_eq!(
        fs::read_dir(&root).unwrap().count(),
        0,
        "use an empty folder"
    );
    let data = tempfile::tempdir_in(std::env::var("HOME").unwrap()).unwrap();
    let s = DiskStorage::open(&root, data.path()).unwrap();
    let a = RelPath::new("a.md").unwrap();
    let file = root.join("a.md");

    let one = "one\n".repeat(5000);
    s.create_file(&a, one.as_bytes()).unwrap();
    evict(&file);

    // Background work sees the placeholder and leaves it alone.
    let entry = s.stat(&a).unwrap().unwrap();
    assert!(!entry.downloaded);
    assert_eq!(entry.size, one.len() as u64);
    assert!(
        s.list(None)
            .unwrap()
            .entries
            .iter()
            .any(|e| e.path == a && !e.downloaded)
    );
    let refused = s.read(&a, ReadMode::LocalOnly);
    println!("background read: {refused:?}");
    assert!(matches!(refused, Err(Error::NotDownloaded(_))));
    std::thread::sleep(Duration::from_secs(2));
    assert!(is_placeholder(&file), "background work downloaded the file");

    // Opening it downloads it.
    let read = s.read(&a, ReadMode::Download).unwrap();
    assert_eq!(read.bytes, one.as_bytes());

    // Save repeatedly by swapping, then check that iCloud took the final version.
    let mut hash = read.hash;
    let mut text = one;
    for i in 0..5 {
        text.push_str(&format!("edit {i}\n"));
        match s.save(&a, text.as_bytes(), hash).unwrap() {
            SaveOutcome::Saved(new) => hash = new,
            other => panic!("{other:?}"),
        }
        std::thread::sleep(Duration::from_millis(300));
    }
    evict(&file);
    assert_eq!(s.read(&a, ReadMode::Download).unwrap().hash, hash);
    let names: Vec<_> = fs::read_dir(&root)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["a.md"], "no conflict copies");
}
