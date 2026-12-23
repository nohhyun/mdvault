//! Generates a vault and times the engine on it.
//!
//! cargo run --release -p mdvault-bench -- <folder> [notes] [other files]
//! The folder is created if missing and reused if it was generated before.

use mdvault_engine::{LinkKind, Vault, VaultEvent};
use mdvault_storage::{ContentHash, DiskStorage, MemoryRecord, RelPath};
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A small repeatable random generator, so every run measures the same vault.
struct Random(u64);

impl Random {
    fn next(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below as u64) as usize
    }
}

const WORDS: &[&str] = &[
    "plan",
    "the",
    "hotel",
    "a",
    "budget",
    "to",
    "drive",
    "and",
    "ticket",
    "of",
    "morning",
    "in",
    "school",
    "is",
    "note",
    "for",
    "review",
    "with",
    "travel",
    "on",
    "reservation",
    "at",
    "math",
    "여행",
    "일정",
    "photo",
    "list",
    "deadline",
    "compare",
    "price",
    "family",
    "weather",
    "ski",
    "lunch",
    "project",
    "option",
    "schedule",
    "check",
];

fn note_path(i: usize) -> String {
    format!("area{}/topic{}/note{i}.md", i % 20, i % 400)
}

fn generate(root: &Path, notes: usize) {
    let mut random = Random(42);
    for i in 0..notes {
        let mut text = format!("# Note {i}\n\n");
        // About 11 KB each, like the real vault.
        while text.len() < 11_000 {
            match random.next(12) {
                0 => text.push_str(&format!("\n## Section {}\n\n", random.next(1000))),
                1 => text.push_str(&format!("- [ ] see [[note{}]]\n", random.next(notes))),
                2 => {
                    let to = note_path(random.next(notes));
                    text.push_str(&format!("[link](../../{to}) "));
                }
                3 => text.push_str("\n| a | b |\n|---|--:|\n| one | 2 |\n\n"),
                _ => {
                    for _ in 0..20 {
                        text.push_str(WORDS[random.next(WORDS.len())]);
                        text.push(' ');
                    }
                    text.push('\n');
                }
            }
        }
        if i == notes / 2 {
            text.push_str("\nxylophone appears once\n");
        }
        let path = root.join(note_path(i));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// Files that mdvault can't show, ten to a folder, as in a home folder with source code.
fn generate_others(root: &Path, files: usize) {
    for i in 0..files {
        let folder = root.join(format!("code/project{}/part{}", i / 5000, i / 10));
        if i % 10 == 0 {
            fs::create_dir_all(&folder).unwrap();
        }
        fs::write(folder.join(format!("file{i}.js")), "").unwrap();
    }
}

fn usage() -> libc::rusage_info_v4 {
    // SAFETY: the struct is plain data, filled in by the call.
    let mut info: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    unsafe {
        libc::proc_pid_rusage(
            std::process::id() as i32,
            libc::RUSAGE_INFO_V4,
            (&raw mut info).cast(),
        )
    };
    info
}

fn memory_mb() -> f64 {
    usage().ri_phys_footprint as f64 / 1e6
}

/// Prints the median and the worst of several runs.
fn time<T>(name: &str, runs: usize, mut f: impl FnMut(usize) -> T) {
    let mut times: Vec<Duration> = (0..runs)
        .map(|i| {
            let start = Instant::now();
            std::hint::black_box(f(i));
            start.elapsed()
        })
        .collect();
    times.sort();
    println!(
        "{name:<34} {:>9.2?} median {:>9.2?} worst",
        times[runs / 2],
        times[runs - 1]
    );
}

fn main() {
    let mut args = std::env::args().skip(1);
    let folder = args
        .next()
        .expect("usage: mdvault-bench <folder> [notes] [other files]");
    let notes: usize = args.next().map_or(10_000, |n| n.parse().expect("a number"));
    let others: usize = args.next().map_or(0, |n| n.parse().expect("a number"));
    let name = match others {
        0 => format!("vault-{notes}"),
        others => format!("vault-{notes}-{others}"),
    };
    let root = Path::new(&folder).join(&name);
    let marker = Path::new(&folder).join(format!("{name}.done"));
    if !marker.exists() {
        assert!(
            !root.exists(),
            "{} exists but wasn't completed",
            root.display()
        );
        generate(&root, notes);
        generate_others(&root, others);
        fs::write(&marker, "").unwrap();
    }
    let p = |path: &str| RelPath::new(path).unwrap();
    let storage = Arc::new(DiskStorage::open(&root, &Path::new(&folder).join("data")).unwrap());

    println!(
        "{notes} notes, {others} other files, memory before: {:.0} MB",
        memory_mb()
    );
    let vault = Vault::new(
        storage.clone(),
        Box::new(MemoryRecord::default()),
        Box::new(MemoryRecord::default()),
        None,
        Box::new(|_: VaultEvent| {}),
    );
    vault.load().unwrap();
    println!(
        "memory with index: {:.0} MB, {:.0} MB at most while loading",
        memory_mb(),
        usage().ri_lifetime_max_phys_footprint as f64 / 1e6
    );
    let hits = |q: &str| {
        vault
            .search(q)
            .unwrap()
            .map(|r| r.notes.iter().map(|n| n.lines.len()).sum::<usize>())
    };
    println!(
        "hits: xylophone {:?}, hotel budget {:?}",
        hits("xylophone"),
        hits("hotel budget")
    );
    if std::env::var_os("MDVAULT_BENCH_PAUSE").is_some() {
        println!("pid {}", std::process::id());
        std::thread::sleep(Duration::from_secs(4));
    }

    for query in [
        "xylophone",
        "XYLO",
        "no such text",
        "여행 일정",
        "hotel budget",
        "e",
        "th",
    ] {
        time(&format!("search {query:?}"), 21, |_| {
            vault.search(query).unwrap()
        });
    }
    for query in ["n", "note99", "area3 topic", "zzzz"] {
        time(&format!("quick open {query:?}"), 21, |_| {
            vault.quick_open(query)
        });
    }
    let note = p(&note_path(77));
    let read = vault.read_note(&note).unwrap();
    time("complete [[note1", 21, |_| {
        vault.complete_link(&note, "note1", LinkKind::Wiki)
    });
    time("read note", 21, |_| vault.read_note(&note).unwrap());
    time("render 11 KB note", 21, |_| {
        vault.render(&note, &read.text, "vault://")
    });
    let long = read.text.repeat(90);
    time("render 1 MB note", 5, |_| {
        vault.render(&note, &long, "vault://")
    });
    time("backlinks", 21, |i| {
        vault.backlinks(&p(&note_path(i))).unwrap()
    });
    let mut hash = ContentHash::from_hex(&read.hash).unwrap();
    time("save note", 21, |i| {
        let text = format!("{}\nedit {i}\n", read.text);
        vault.save_note(&note, &text, read.format, hash).unwrap();
        hash = ContentHash::of(text.as_bytes());
    });
    vault
        .save_note(&note, &read.text, read.format, hash)
        .unwrap();
    time("plan rename", 5, |_| {
        vault.plan_rename(&note, &p("moved.md")).unwrap()
    });
    time("tree", 5, |_| vault.tree());
    println!("memory at the end: {:.0} MB", memory_mb());
    // Last, because the memory these leave behind would confuse the figures above.
    time("open and index", 3, |_| {
        let vault = Vault::new(
            storage.clone(),
            Box::new(MemoryRecord::default()),
            Box::new(MemoryRecord::default()),
            None,
            Box::new(|_: VaultEvent| {}),
        );
        vault.load().unwrap();
    });
}
