use mdvault_engine::*;
use mdvault_markdown::parse;
use mdvault_storage::{
    Change, ContentHash, DiskStorage, MemoryRecord, MemoryStorage, RecordStore, RelPath, Storage,
};
use proptest::prelude::*;
use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn p(path: &str) -> RelPath {
    RelPath::new(path).unwrap()
}

struct Shared(Arc<MemoryRecord>);
impl RecordStore for Shared {
    fn load(&self) -> io::Result<Option<Vec<u8>>> {
        self.0.load()
    }
    fn store(&self, record: &[u8]) -> io::Result<()> {
        self.0.store(record)
    }
    fn clear(&self) -> io::Result<()> {
        self.0.clear()
    }
    fn set_aside(&self) -> io::Result<()> {
        self.0.set_aside()
    }
}

struct Test {
    disk: MemoryStorage,
    vault: Arc<Vault>,
    journal: Arc<MemoryRecord>,
    choices: Arc<MemoryRecord>,
    events: Arc<Mutex<Vec<VaultEvent>>>,
}

fn open(disk: MemoryStorage, journal: Arc<MemoryRecord>) -> Test {
    open_with(disk, journal, Arc::default())
}

fn open_with(disk: MemoryStorage, journal: Arc<MemoryRecord>, choices: Arc<MemoryRecord>) -> Test {
    let events: Arc<Mutex<Vec<VaultEvent>>> = Arc::default();
    let sink = events.clone();
    let vault = Vault::new(
        Arc::new(disk.clone()),
        Box::new(Shared(journal.clone())),
        Box::new(Shared(choices.clone())),
        None,
        Box::new(move |e| sink.lock().unwrap().push(e)),
    );
    vault.read_choices().unwrap();
    vault.load().unwrap();
    events.lock().unwrap().clear();
    Test {
        disk,
        vault,
        journal,
        choices,
        events,
    }
}

fn test(files: &[(&str, &str)]) -> Test {
    open(MemoryStorage::new(files.iter().copied()), Arc::default())
}

impl Test {
    fn rename(&self, from: &str, to: &str) -> RenameResult {
        let plan = self.vault.plan_rename(&p(from), &p(to)).unwrap();
        self.vault.apply_rename(plan.id).unwrap()
    }
    fn text(&self, path: &str) -> String {
        self.disk.files()[path].clone()
    }
    fn events(&self) -> Vec<VaultEvent> {
        std::mem::take(&mut self.events.lock().unwrap())
    }
    fn save(&self, path: &str, text: &str) -> SaveResult {
        let read = self.vault.read_note(&p(path)).unwrap();
        self.vault
            .save_note(
                &p(path),
                text,
                read.format,
                ContentHash::from_hex(&read.hash).unwrap(),
            )
            .unwrap()
    }
    fn backlinks(&self, path: &str) -> Vec<String> {
        self.vault
            .backlinks(&p(path))
            .unwrap()
            .into_iter()
            .map(|n| n.path)
            .collect()
    }
}

#[test]
fn saving_updates_the_index_quietly() {
    let t = test(&[("a.md", "x"), ("b.md", "y")]);
    assert!(matches!(
        t.save("a.md", "see [[b]]"),
        SaveResult::Saved { .. }
    ));
    assert_eq!(t.backlinks("b.md"), ["a.md"]);
    assert_eq!(
        t.vault.search("SEE").unwrap().unwrap().notes[0].path,
        "a.md"
    );
    assert_eq!(t.events(), []);
}

#[test]
fn outside_changes_are_noticed() {
    let t = test(&[("a.md", "x"), ("b.md", "y")]);
    let old = t.vault.read_note(&p("a.md")).unwrap();
    t.disk.write_outside(&p("a.md"), Some(b"[[b]]"));
    assert_eq!(
        t.events(),
        [VaultEvent::FileChanged {
            path: "a.md".into()
        }]
    );
    assert_eq!(t.backlinks("b.md"), ["a.md"]);
    let base = ContentHash::from_hex(&old.hash).unwrap();
    assert_eq!(
        t.vault
            .save_note(&p("a.md"), "mine", old.format, base)
            .unwrap(),
        SaveResult::Conflict
    );
    assert_eq!(t.text("a.md"), "[[b]]");

    t.disk.write_outside(&p("new/c.md"), Some(b"[[b]]"));
    assert!(t.events().contains(&VaultEvent::TreeChanged));
    assert_eq!(t.backlinks("b.md"), ["a.md", "new/c.md"]);
    t.disk.write_outside(&p("a.md"), None);
    assert_eq!(t.backlinks("b.md"), ["new/c.md"]);
}

#[test]
fn undownloaded_notes_are_skipped_and_counted() {
    let disk = MemoryStorage::new([("a.md", "word"), ("b.md", "word [[a]]")]);
    disk.evict(&p("b.md"));
    let t = open(disk, Arc::default());
    let found = t.vault.search("word").unwrap().unwrap();
    assert_eq!((found.notes.len(), found.skipped), (1, 1));
    assert_eq!(
        t.vault
            .plan_rename(&p("a.md"), &p("c.md"))
            .unwrap()
            .unchecked,
        ["b.md"]
    );
    assert!(!t.vault.tree()[1].downloaded);
}

#[test]
fn rename_rewrites_only_what_it_must() {
    let t = test(&[
        ("trips/plan.md", "[up](../index.md) [[index]] ![[pic.png]]"),
        ("trips/pic.png", ""),
        (
            "index.md",
            "[[plan]] [[trips/plan#Day 1|x]] [t](trips/plan.md#day-1) [u](<trips/plan.md> 'T')\n`[[plan]]` [w](https://x.y/plan.md)",
        ),
        ("other.md", "nothing here"),
    ]);
    let r = t.rename("trips/plan.md", "past/old plan.md");
    assert_eq!((r.updated.len(), r.skipped.len()), (1, 0));
    assert_eq!(
        t.text("past/old plan.md"),
        "[up](../index.md) [[index]] ![[pic.png]]"
    );
    assert_eq!(
        t.text("index.md"),
        "[[old plan]] [[past/old plan#Day 1|x]] [t](past/old%20plan.md#day-1) [u](<past/old plan.md> 'T')\n`[[plan]]` [w](https://x.y/plan.md)"
    );
    assert_eq!(
        t.events()[0],
        VaultEvent::Renamed {
            from: "trips/plan.md".into(),
            to: "past/old plan.md".into()
        }
    );
}

#[test]
fn a_new_name_cannot_capture_other_links() {
    let t = test(&[("a/note.md", "target"), ("z.md", "[[note]]"), ("x.md", "x")]);
    t.rename("x.md", "note.md");
    assert_eq!(t.text("z.md"), "[[a/note]]");
}

#[test]
fn folders_and_case_can_be_renamed() {
    let t = test(&[
        ("a/one.md", "[two](two.md) [out](../b.md)"),
        ("a/two.md", ""),
        ("b.md", "[1](a/one.md) [dir](a/)"),
    ]);
    t.rename("a", "c/d");
    assert_eq!(t.text("c/d/one.md"), "[two](two.md) [out](../../b.md)");
    assert_eq!(t.text("b.md"), "[1](c/d/one.md) [dir](c/d/)");
    t.rename("b.md", "B.md");
    assert!(t.disk.files().contains_key("B.md"));
    t.vault.undo_rename().unwrap();
    assert!(t.disk.files().contains_key("b.md"));
}

fn paths(files: Vec<TreeEntry>) -> Vec<String> {
    files.into_iter().map(|f| f.path).collect()
}

#[test]
fn other_files_are_listed_but_not_tracked() {
    let t = test(&[
        ("a.md", "[t](x/linked.docx)"),
        ("x/linked.docx", ""),
        ("x/other.docx", ""),
        ("x/b.md", ""),
        ("top.zip", ""),
    ]);
    assert_eq!(paths(t.vault.tree()), ["a.md", "x", "x/b.md"]);
    assert_eq!(paths(t.vault.other_files(None).unwrap()), ["top.zip"]);
    let mut inside = paths(t.vault.other_files(Some(&p("x"))).unwrap());
    inside.sort();
    assert_eq!(inside, ["x/linked.docx", "x/other.docx"]);
    assert_eq!(t.vault.quick_open("docx"), ["x/linked.docx"]);
    assert_eq!(t.backlinks("x/linked.docx"), ["a.md"]);

    // An open folder has to show it.
    t.disk.write_outside(&p("x/new.docx"), Some(b""));
    let changed = |path: &str| VaultEvent::FileChanged { path: path.into() };
    assert_eq!(t.events(), [changed("x/new.docx")]);
    // The notes that link to it have to show that it's gone, or back.
    t.vault.trash(&p("x/linked.docx")).unwrap();
    assert_eq!(
        t.events(),
        [VaultEvent::TreeChanged, changed("x/linked.docx")]
    );
    assert_eq!(t.vault.quick_open("docx"), [""; 0]);
}

#[test]
fn links_to_other_files_are_shown_as_soon_as_they_work() {
    let t = test(&[("a.md", "[r](report.docx)"), ("b.md", ""), ("c.docx", "")]);
    let resolved = |note: &str, text: &str| !t.vault.render(&p(note), text, "").contains("unres");
    assert!(!resolved("a.md", "[r](report.docx)"));
    t.disk.write_outside(&p("report.docx"), Some(b""));
    assert_eq!(t.events()[0], VaultEvent::TreeChanged);
    assert!(resolved("a.md", "[r](report.docx)"));

    // The formatted note can be shown before it's saved.
    assert!(!resolved("b.md", "[c](c.docx)"));
    t.save("b.md", "[c](c.docx)");
    assert_eq!(t.events(), [VaultEvent::TreeChanged]);
    assert!(resolved("b.md", "[c](c.docx)"));
    t.save("b.md", "[c](c.docx) and more");
    assert_eq!(t.events(), []);
}

#[test]
fn folders_can_be_removed_and_added_back() {
    let t = test(&[
        ("a.md", "[o](old/plan.md) [[plan]] [n](node_modules/x/y.md)"),
        ("old/plan.md", "word"),
        ("old/keep/b.md", "word"),
        ("node_modules/x/y.md", "word"),
        ("node_modules/z.md", "word"),
    ]);
    let found = || {
        let notes = t.vault.search("word").unwrap().unwrap().notes;
        notes.into_iter().map(|n| n.path).collect::<Vec<_>>()
    };
    let html = |text: &str| t.vault.render(&p("a.md"), text, "");
    let set = |path: &str, included| t.vault.set_in_vault(&p(path), included).unwrap();
    let out = |folder: Option<&str>| -> Vec<_> {
        let files = t.vault.other_files(folder.map(p).as_ref()).unwrap();
        files.into_iter().map(|f| (f.path, f.out)).collect()
    };
    assert_eq!(found(), ["old/keep/b.md", "old/plan.md"]);
    assert_eq!(out(None), [("node_modules".into(), Some(Out::Automatic))]);
    assert!(html("[n](node_modules/x/y.md)").contains("class=\"removed\""));

    set("old", false);
    assert!(t.events().contains(&VaultEvent::TreeChanged));
    assert_eq!(found(), [""; 0]);
    assert!(html("[o](old/plan.md)").contains("class=\"removed\""));
    assert!(html("[[plan]]").contains("class=\"unresolved\""));
    assert_eq!(t.vault.removed(), ["old"]);
    // What happens there doesn't matter, except to the folder itself.
    t.disk.write_outside(&p("old/new.md"), Some(b"word"));
    assert_eq!(t.events(), []);

    // Single items in it can be part of the vault.
    set("old/keep", true);
    set("node_modules/x/y.md", true);
    assert_eq!(found(), ["node_modules/x/y.md", "old/keep/b.md"]);
    let folders: Vec<_> = t
        .vault
        .tree()
        .into_iter()
        .filter(|e| e.out.is_some())
        .collect();
    assert_eq!(paths(folders), ["node_modules", "node_modules/x", "old"]);
    t.disk.write_outside(&p("old/keep/c.md"), Some(b"word"));
    assert_eq!(found().len(), 3);
    assert_eq!(
        out(Some("old")),
        [
            ("old/new.md".into(), Some(Out::Removed)),
            ("old/plan.md".into(), Some(Out::Removed))
        ]
    );
    set("old", true);
    assert_eq!(found().len(), 5);
}

#[test]
fn new_and_renamed_items_stay_in_the_vault() {
    let t = test(&[
        ("a.md", "[b](x/old/b.md)"),
        ("x/c.md", ""),
        ("x/old/b.md", ""),
    ]);
    t.vault.set_in_vault(&p("x/old"), false).unwrap();
    // Removed notes stay removed, and links to them still work.
    t.rename("x", "target");
    assert_eq!(t.text("a.md"), "[b](target/old/b.md)");
    let tree = ["a.md", "target", "target/c.md"];
    assert_eq!(paths(t.vault.tree()), tree);
    assert_eq!(t.vault.removed(), ["target/old"]);
    assert!(matches!(
        t.vault.plan_rename(&p("target/old"), &p("y")),
        Err(Error::Removed(_))
    ));
    t.vault.create_note(&p("target/old/new.md"), "").unwrap();
    assert!(paths(t.vault.tree()).contains(&"target/old/new.md".into()));
    t.vault.undo_rename().unwrap();
    assert_eq!(t.vault.removed(), ["x/old"]);
}

#[test]
fn unreadable_choices_are_set_aside() {
    let choices = Arc::new(MemoryRecord::default());
    choices.store(br#"{"format":2}"#).unwrap();
    let record = || Box::new(MemoryRecord::default());
    let disk = Arc::new(MemoryStorage::new([("a.md", "")]));
    let on_event = Box::new(|_| {});
    let vault = Vault::new(
        disk,
        record(),
        Box::new(Shared(choices.clone())),
        None,
        on_event,
    );
    assert!(vault.read_choices().is_err());
    vault.load().unwrap();
    assert_eq!(paths(vault.tree()), ["a.md"]);
    assert_eq!(choices.load().unwrap(), None);
}

/// The index left them out, but a link to one must not end up leading to another.
#[test]
fn renames_tell_other_files_of_the_same_name_apart() {
    let t = test(&[
        ("a/x.docx", ""),
        ("b/x.docx", ""),
        ("b/y.docx", ""),
        ("n.md", ""),
        ("plan.md", ""),
        ("sub/README", ""),
    ]);
    t.save("n.md", "[[x.docx]] [[plan]]");
    t.rename("b/x.docx", "b/z.docx");
    assert_eq!(t.text("n.md"), "[[x.docx]] [[plan]]");
    // A new name must not take over the link.
    t.save("n.md", "[[y.docx]] [[plan]]");
    t.rename("a/x.docx", "y.docx");
    assert_eq!(t.text("n.md"), "[[b/y.docx]] [[plan]]");
    // `[[README]]` would lead to the file without an extension.
    t.rename("plan.md", "z/README.md");
    assert_eq!(t.text("n.md"), "[[b/y.docx]] [[z/README]]");
}

/// The index doesn't look for such files again until the next walk, but a rename must.
#[test]
fn renaming_other_files_updates_links_typed_since() {
    let t = test(&[
        ("a.md", ""),
        ("x/y/one.docx", ""),
        ("z/two.docx", ""),
        ("three.docx", ""),
        ("b/new.docx", ""),
    ]);
    t.save("a.md", "[[one.docx]] [[two.docx]] [t](three.docx)");
    assert_eq!(t.backlinks("three.docx"), ["a.md"]);
    // `[[new.docx]]` would lead to the one in `b`.
    t.rename("x/y/one.docx", "x/y/new.docx");
    assert_eq!(
        t.text("a.md"),
        "[[y/new.docx]] [[two.docx]] [t](three.docx)"
    );
    t.rename("z", "q");
    t.rename("three.docx", "q/3.docx");
    assert_eq!(t.text("a.md"), "[[y/new.docx]] [[two.docx]] [t](q/3.docx)");
    assert_eq!(t.backlinks("q/two.docx"), ["a.md"]);
    t.rename("q/two.docx", "q/two.md");
    assert_eq!(t.text("a.md"), "[[y/new.docx]] [[two]] [t](q/3.docx)");
}

#[test]
fn unreadable_folders_keep_what_is_known() {
    let t = test(&[("x/a.md", "word"), ("b.md", "")]);
    t.disk.fail_writes(&p("x"));
    t.disk.report(Change::Rescan);
    t.disk.report(Change::Paths(vec![p("x")]));
    assert_eq!(t.vault.search("word").unwrap().unwrap().notes.len(), 1);
    let fresh = open(t.disk.clone(), Arc::default());
    assert_eq!(paths(fresh.vault.tree()), ["b.md", "x"]);
}

#[test]
fn rename_refuses_to_overwrite() {
    let t = test(&[("a.md", "a"), ("b.md", "b")]);
    assert!(t.vault.plan_rename(&p("a.md"), &p("b.md")).is_err());
    // Taken after the plan was made.
    let plan = t.vault.plan_rename(&p("a.md"), &p("c.md")).unwrap();
    t.disk.write_outside(&p("c.md"), Some(b"c"));
    assert!(t.vault.apply_rename(plan.id).is_err());
    assert_eq!((t.text("a.md"), t.text("c.md")), ("a".into(), "c".into()));
    assert!(matches!(t.vault.undo_rename(), Err(Error::NothingToUndo)));
}

#[test]
fn problems_during_rename_are_reported() {
    let t = test(&[
        ("a.md", "a"),
        ("b.md", "[[a]]"),
        ("c.md", "[[a]]"),
        ("d.md", "[[a]]"),
    ]);
    let plan = t.vault.plan_rename(&p("a.md"), &p("z.md")).unwrap();
    assert_eq!((plan.links, plan.notes.len()), (3, 3));
    t.disk.write_outside(&p("b.md"), Some(b"edited [[a]]"));
    t.disk.fail_writes(&p("c.md"));
    let mut r = t.vault.apply_rename(plan.id).unwrap();
    r.skipped.sort();
    assert_eq!(
        (r.updated, r.skipped),
        (vec!["d.md".into()], vec!["b.md".into(), "c.md".into()])
    );
    assert_eq!(t.text("b.md"), "edited [[a]]");
}

#[test]
fn undo_leaves_later_edits_alone() {
    let t = test(&[("a.md", "a"), ("b.md", "[[a]]"), ("c.md", "[[a]]")]);
    t.rename("a.md", "z.md");
    t.save("b.md", "[[z]] and more");
    let r = t.vault.undo_rename().unwrap();
    assert_eq!(
        (r.updated, r.skipped),
        (vec!["c.md".into()], vec!["b.md".into()])
    );
    assert_eq!(t.text("b.md"), "[[z]] and more");
    assert_eq!(t.text("c.md"), "[[a]]");
}

/// Stops a rename after each possible step, then recovers both ways.
#[test]
fn interrupted_renames_can_be_finished_or_undone() {
    let start = [("a.md", "[[b]]"), ("b.md", "[t](a.md)"), ("c.md", "[[a]]")];
    let whole = test(&start);
    whole.rename("a.md", "z/a2.md");
    let finished = whole.disk.files();
    let record = String::from_utf8(whole.journal.load().unwrap().unwrap()).unwrap();
    let record = record.replace("\"done\":true", "\"done\":false");
    for step in 0..=3 {
        for finish in [true, false] {
            let disk = MemoryStorage::new(start);
            let mut left = step;
            if left > 0 {
                disk.rename(&p("a.md"), &p("z/a2.md")).unwrap();
                left -= 1;
            }
            for note in ["b.md", "c.md"].iter().take(left) {
                disk.write_outside(&p(note), Some(finished[*note].as_bytes()));
            }
            let journal = Arc::new(MemoryRecord::default());
            journal.store(record.as_bytes()).unwrap();
            let t = open(disk, journal);
            assert!(t.vault.interrupted_rename().unwrap().is_some());
            assert!(matches!(
                t.vault.plan_rename(&p("c.md"), &p("d.md")),
                Err(Error::UnfinishedRename)
            ));
            let expected = if finish {
                t.vault.finish_rename().unwrap();
                finished.clone()
            } else {
                t.vault.undo_rename().unwrap();
                start
                    .iter()
                    .map(|(p, t)| (p.to_string(), t.to_string()))
                    .collect()
            };
            assert_eq!(t.disk.files(), expected, "step {step}, finish {finish}");
            assert!(t.vault.interrupted_rename().unwrap().is_none());
        }
    }
}

#[test]
fn rename_records_of_other_versions() {
    let files = [("a.md", ""), ("b.md", "[[a]]")];
    // As written by version 0.1, without a format.
    let old = r#"{"from":"a.md","to":"c.md","done":false,"notes":[{"path":"b.md","before":"[[a]]","after":"[[c]]"}]}"#;
    let journal = Arc::new(MemoryRecord::default());
    journal.store(old.as_bytes()).unwrap();
    let t = open(MemoryStorage::new(files), journal);
    t.vault.forget_rename().unwrap();
    assert!(t.vault.interrupted_rename().unwrap().is_some());
    t.vault.finish_rename().unwrap();
    assert_eq!(t.text("b.md"), "[[c]]");

    // Neither lost nor replaced until it's given up.
    for unreadable in [r#"{"format":2,"what":"else"}"#, "damaged"] {
        let journal = Arc::new(MemoryRecord::default());
        journal.store(unreadable.as_bytes()).unwrap();
        let t = open(MemoryStorage::new(files), journal);
        assert!(matches!(
            t.vault.interrupted_rename(),
            Err(Error::Journal(_))
        ));
        assert!(t.vault.plan_rename(&p("a.md"), &p("c.md")).is_err());
        assert_eq!(t.journal.load().unwrap().unwrap(), unreadable.as_bytes());
        t.vault.forget_rename().unwrap();
        t.rename("a.md", "c.md");
        assert_eq!(t.text("b.md"), "[[c]]");
    }
}

#[test]
fn links_can_be_completed_and_created() {
    let t = test(&[
        ("a/plan.md", ""),
        ("b/plan.md", ""),
        ("b/my file.md", ""),
        ("n.md", ""),
    ]);
    let insert = |query: &str, kind| t.vault.complete_link(&p("b/my file.md"), query, kind);
    assert_eq!(insert("a/plan", LinkKind::Wiki)[0].insert, "a/plan");
    assert_eq!(
        insert("a/plan", LinkKind::Markdown)[0].insert,
        "../a/plan.md"
    );
    let new = |path: &str, kind| {
        t.vault
            .path_for_link(&p("b/plan.md"), path, kind)
            .map(|p| p.to_string())
    };
    assert_eq!(new("idea", LinkKind::Wiki).unwrap(), "b/idea.md");
    assert_eq!(new("x/idea", LinkKind::Wiki).unwrap(), "x/idea.md");
    assert_eq!(new("../idea.md", LinkKind::Markdown).unwrap(), "idea.md");
    assert!(new("../../idea.md", LinkKind::Markdown).is_err());
}

#[test]
fn search_and_headings() {
    let t = test(&[(
        "a.md",
        "\u{feff}# 여행 Plan\r\n\r\n## Day 1: Fly\r\nneedle Needle\r\nnone\r\nNEEDLE",
    )]);
    let found = t.vault.search("needle").unwrap().unwrap();
    let lines: Vec<_> = found.notes[0]
        .lines
        .iter()
        .map(|l| (l.line, l.start, l.end))
        .collect();
    assert_eq!(lines, [(4, 0, 6), (6, 0, 6)]);
    assert_eq!(t.vault.heading_line(&p("a.md"), "Day 1: Fly"), Some(3));
    assert_eq!(t.vault.heading_line(&p("a.md"), "day-1-fly"), Some(3));
    assert_eq!(t.vault.heading_line(&p("a.md"), "여행 plan"), Some(1));
    assert!(t.vault.search("(").unwrap().unwrap().notes.is_empty());
}

// ---- Property test: after any rename, every link leads to the same file as before.

const PATHS: &[&str] = &[
    "a.md",
    "b.md",
    "x/a.md",
    "x/b.md",
    "x/y/a.md",
    "x/y/c d.md",
    "z/a.md",
    "z/가.md",
    "x/pic.png",
    "a/b.md",
    "r.docx",
    "x/r.docx",
    "x/y/s.docx",
    "x/y/n",
];
const TARGETS: &[&str] = &[
    "a.md",
    "n.md",
    "x/a.md",
    "x/n.md",
    "z/y/a.md",
    "new/b.md",
    "z/c (1).md",
    "x/y/b.md",
    "가#1.md",
    "A.md",
    "q&a%20.md",
];
const LINKS: &[&str] = &[
    "[[a]]",
    "[[b]]",
    "[[x/a]]",
    "[[y/a#H|t]]",
    "[[c d]]",
    "![[pic.png]]",
    "[[가]]",
    "[t](a.md)",
    "[t](../a.md#h)",
    "[t](x/a.md)",
    "[t](<y/c d.md>)",
    "[t](y/c%20d.md 'q')",
    "[t](/z/a.md)",
    "![i](pic.png)",
    "[t](../x/)",
    "[t](y/a)",
    "[[missing]]",
    "`[[a]]`",
    "[[x/y/a.md]]",
    "[t](./b.md)",
    "[[a/b]]",
    "[t](../../x/pic.png)",
    "[[r.docx]]",
    "[t](x/r.docx)",
    "[[y/s.docx]]",
    "[t](../s.docx)",
    "[[s.docx]]",
    "[[n]]",
];

fn targets(
    vault: &Vault,
    files: &BTreeMap<String, String>,
) -> BTreeMap<String, Vec<Option<String>>> {
    // Ask the vault itself, through the rendered links. Removed notes are left alone.
    let mut out = BTreeMap::new();
    let notes = paths(vault.tree())
        .into_iter()
        .filter(|p| p.ends_with(".md"));
    for path in notes {
        let text = &files[&path];
        assert_eq!(
            parse(text).links.len(),
            text.matches("[t]").count() + text.matches("[i]").count() + text.matches("[[").count()
                - text.matches("`[[").count()
        );
        let mut found = Vec::new();
        for line in text.lines() {
            let html = vault.render(&p(&path), line, "vault://");
            let after = |mark: &str| {
                html.split_once(mark)
                    .map(|(_, r)| r.split('"').next().unwrap().to_owned())
            };
            found.push(match html.contains("class=\"unresolved\"") {
                true => None,
                false => after("data-path=\"").or_else(|| after("src=\"vault://")),
            });
        }
        out.insert(path, found);
    }
    out
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]
    #[test]
    fn renames_keep_every_link(
        notes in proptest::collection::vec((0..PATHS.len(), proptest::collection::vec(0..LINKS.len(), 0..6)), 2..8),
        from in 0..PATHS.len() + 2,
        to in 0..TARGETS.len(),
        typed in proptest::bool::ANY,
        removed in proptest::option::of(0..PATHS.len() + 2),
    ) {
        let disk = MemoryStorage::default();
        for (path, links) in &notes {
            let text: Vec<_> = links.iter().map(|l| LINKS[*l]).collect();
            let text = if PATHS[*path].ends_with(".md") { text.join("\n") } else { String::new() };
            let _ = disk.create_file(&p(PATHS[*path]), text.as_bytes());
        }
        let item = |i: usize| PATHS.get(i).copied().unwrap_or(["x", "x/y"][i.saturating_sub(PATHS.len()).min(1)]);
        let from = item(from);
        let choices = Arc::new(MemoryRecord::default());
        if let Some(removed) = removed {
            let t = open_with(disk.copy(), Arc::default(), choices.clone());
            let _ = t.vault.set_in_vault(&p(item(removed)), false);
        }
        let chosen = choices.load().unwrap();
        let to = if from.ends_with(".md") {
            TARGETS[to]
        } else if from.ends_with(".png") {
            "z/new pic.png"
        } else if from.ends_with(".docx") {
            // Also to a name that other files have, and to another kind.
            ["z/r.docx", "x/s.docx", "a.md"][to % 3]
        } else {
            "z/moved"
        };
        let before = disk.files();
        let fresh = |disk: &MemoryStorage| open_with(disk.copy(), Arc::default(), choices.clone());
        let targets_before = targets(&fresh(&disk).vault, &before);
        // The links may all have been typed since the vault was opened.
        let notes = before.iter().filter(|(path, _)| typed && path.ends_with(".md"));
        for (path, _) in notes.clone() {
            disk.write_outside(&p(path), Some(b""));
        }
        let t = open_with(disk, Arc::default(), choices.clone());
        for (path, text) in notes {
            t.save(path, text);
        }
        let Ok(plan) = t.vault.plan_rename(&p(from), &p(to)) else { return Ok(()) };
        let unfixable = plan.unfixable.len();
        let result = t.vault.apply_rename(plan.id).unwrap();
        prop_assert!(result.skipped.is_empty());

        let moved = |path: &str| match path.strip_prefix(from) {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => format!("{to}{rest}"),
            _ => path.to_owned(),
        };
        let url = |path: String| path.replace(' ', "%20");
        let targets_after = targets(&t.vault, &t.disk.files());
        let mut wrong = 0;
        for (path, old) in &targets_before {
            for (old, new) in old.iter().zip(&targets_after[&moved(path)]) {
                // Links that led nowhere are left as they were.
                let Some(old) = old else { continue };
                let want = moved(&old.replace("%20", " "));
                let got = new.as_deref().unwrap_or("nothing").replace("&amp;", "&");
                if got != want && got != url(want) {
                    wrong += 1;
                }
            }
        }
        prop_assert_eq!(wrong, unfixable, "{} -> {}\n{:?}\n{:?}", from, to, before, t.disk.files());

        // The index updated along the way matches one built from scratch.
        let after = fresh(&t.disk);
        prop_assert_eq!(targets(&after.vault, &t.disk.files()), targets_after);
        prop_assert_eq!(after.vault.tree(), t.vault.tree());

        t.vault.undo_rename().unwrap();
        prop_assert_eq!(t.disk.files(), before);
        prop_assert_eq!(fresh(&t.disk).vault.tree(), t.vault.tree());
        if chosen.is_some() {
            prop_assert_eq!(choices.load().unwrap(), chosen);
        }
    }
}

// ---- Property test: following changes leads to the same index as starting over.

const PLACES: &[&str] = &[
    "a", "A", "b", "a/c", "b/c", "a/c/d", "b/a", "target", "target/a",
];
const NAMES: &[&str] = &["n.md", "N.md", "r.docx", "p.png"];

#[derive(Debug, Clone)]
enum Outside {
    Write(usize, usize),
    Move(usize, usize),
    /// Two folders trade places, which leaves both names in place.
    Swap(usize, usize),
    Trash(usize),
    MoveFile(usize, usize, usize),
    TrashFile(usize, usize),
}

fn outside() -> impl Strategy<Value = Outside> {
    let place = || 0..PLACES.len();
    let name = || 0..NAMES.len();
    prop_oneof![
        3 => (place(), name()).prop_map(|(a, b)| Outside::Write(a, b)),
        3 => (place(), place()).prop_map(|(a, b)| Outside::Move(a, b)),
        2 => (place(), place()).prop_map(|(a, b)| Outside::Swap(a, b)),
        1 => place().prop_map(Outside::Trash),
        1 => (place(), name(), place()).prop_map(|(a, b, c)| Outside::MoveFile(a, b, c)),
        1 => (place(), name()).prop_map(|(a, b)| Outside::TrashFile(a, b)),
    ]
}

/// `path` with its folders spelled as they are on disk.
fn spelled(disk: &MemoryStorage, path: &str) -> RelPath {
    let Some((folder, name)) = path.rsplit_once('/') else {
        return p(path);
    };
    p(&format!("{}/{name}", existing(disk, folder)))
}

/// `path` as it is on disk, if it's there in any spelling.
fn existing(disk: &MemoryStorage, path: &str) -> RelPath {
    let path = spelled(disk, path);
    disk.stat(&path).unwrap().map_or(path, |f| f.path)
}

/// `path` and those of its folders that don't exist yet. macOS names them as well.
fn created(disk: &MemoryStorage, path: &RelPath) -> Vec<RelPath> {
    let missing = |f: &RelPath| disk.stat(f).unwrap().is_none();
    let folders = std::iter::successors(path.parent(), RelPath::parent).take_while(missing);
    folders.chain([path.clone()]).collect()
}

/// Makes the change, and returns the paths macOS would name. Impossible changes do nothing.
fn apply(disk: &MemoryStorage, change: &Outside, size: usize) -> Vec<RelPath> {
    let file = |at: usize, name: usize| spelled(disk, &format!("{}/{}", PLACES[at], NAMES[name]));
    let folder = |at: usize| spelled(disk, PLACES[at]);
    let rename = |from: RelPath, to: RelPath| {
        let mut named = created(disk, &to);
        named.push(from.clone());
        disk.rename(&from, &to).map_or(vec![], |()| named)
    };
    match *change {
        Outside::Write(place, name) => {
            let text = format!("[[r.docx]]\n[t](../n.md)\n{}", "x".repeat(size));
            let named = created(disk, &file(place, name));
            let made = disk.create_file(&file(place, name), text.as_bytes());
            made.map_or(vec![], |()| named)
        }
        Outside::Move(from, to) => rename(existing(disk, PLACES[from]), folder(to)),
        Outside::Swap(a, b) => {
            let lower = |place: usize| p(&PLACES[place].to_lowercase());
            let nested = lower(a).contains(&lower(b)) || lower(b).contains(&lower(a));
            let (a, b) = (existing(disk, PLACES[a]), existing(disk, PLACES[b]));
            let there = |f: &RelPath| disk.stat(f).unwrap().is_some();
            if nested || !there(&a) || !there(&b) {
                return vec![];
            }
            disk.rename(&a, &p("swap")).unwrap();
            disk.rename(&b, &a).unwrap();
            disk.rename(&p("swap"), &b).unwrap();
            vec![a, b, p("swap")]
        }
        Outside::Trash(place) => {
            let _ = disk.trash(&folder(place));
            vec![folder(place)]
        }
        Outside::MoveFile(from, name, to) => rename(file(from, name), file(to, name)),
        Outside::TrashFile(place, name) => {
            let _ = disk.trash(&file(place, name));
            vec![file(place, name)]
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1500))]
    #[test]
    fn following_changes_equals_starting_over(
        batches in proptest::collection::vec(proptest::collection::vec(outside(), 1..5), 1..6),
        choices in proptest::collection::vec((0..PLACES.len(), proptest::bool::ANY), 0..4),
    ) {
        let t = test(&[("hub.md", "[[r.docx]]\n[[n]]\n[[c/n]]\n[t](a/c/r.docx)\n[t](a/c)\n![[p.png]]")]);
        let mut size = 0;
        let mut choices = choices.into_iter();
        for batch in &batches {
            let mut named = Vec::new();
            for change in batch {
                size += 1;
                named.extend(apply(&t.disk, change, size));
            }
            named.sort();
            named.dedup();
            t.disk.report(Change::Paths(named));
            if let Some((place, included)) = choices.next() {
                let _ = t.vault.set_in_vault(&p(PLACES[place]), included);
            }

            let fresh = open_with(t.disk.copy(), Arc::default(), t.choices.clone());
            prop_assert_eq!(t.vault.tree(), fresh.vault.tree());
            let files = t.disk.files();
            prop_assert_eq!(targets(&t.vault, &files), targets(&fresh.vault, &files));
        }
    }
}

/// The same with a real folder, and whatever macOS really reports.
#[test]
fn folder_changes_on_disk_are_followed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("vault");
    let at = |path: &str| root.join(path);
    std::fs::create_dir_all(at("old/deep")).unwrap();
    std::fs::write(at("old/deep/a.md"), "[[r.docx]]").unwrap();
    let load = || {
        let disk = DiskStorage::open(&root, &dir.path().join("data")).unwrap();
        let record = || Box::new(MemoryRecord::default());
        let vault = Vault::new(Arc::new(disk), record(), record(), None, Box::new(|_| {}));
        vault.load().unwrap();
        vault
    };
    let vault = load();
    std::thread::sleep(Duration::from_millis(300));

    let follow = |change: &dyn Fn()| {
        change();
        let fresh = load();
        let state = |v: &Vault| (v.tree(), v.quick_open("r.docx"));
        let end = Instant::now() + Duration::from_secs(10);
        while state(&vault) != state(&fresh) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(state(&vault), state(&fresh));
    };
    follow(&|| {
        std::fs::create_dir_all(at("new/folder")).unwrap();
        std::fs::write(at("new/folder/r.docx"), "").unwrap();
        std::fs::write(at("new/folder/b.md"), "").unwrap();
    });
    follow(&|| std::fs::rename(at("old"), at("new/moved")).unwrap());
    follow(&|| std::fs::rename(at("new"), at("New")).unwrap());
    follow(&|| std::fs::rename(at("New/folder"), dir.path().join("outside")).unwrap());
    follow(&|| std::fs::remove_dir_all(at("New")).unwrap());
    assert_eq!(vault.tree(), []);
}
