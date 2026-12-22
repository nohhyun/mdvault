use mdvault_engine::*;
use mdvault_markdown::parse;
use mdvault_storage::{ContentHash, JournalStore, MemoryJournal, MemoryStorage, RelPath};
use proptest::prelude::*;
use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};

fn p(path: &str) -> RelPath {
    RelPath::new(path).unwrap()
}

struct Shared(Arc<MemoryJournal>);
impl JournalStore for Shared {
    fn load(&self) -> io::Result<Option<Vec<u8>>> {
        self.0.load()
    }
    fn store(&self, record: &[u8]) -> io::Result<()> {
        self.0.store(record)
    }
    fn clear(&self) -> io::Result<()> {
        self.0.clear()
    }
}

struct Test {
    disk: MemoryStorage,
    vault: Arc<Vault>,
    journal: Arc<MemoryJournal>,
    events: Arc<Mutex<Vec<VaultEvent>>>,
}

fn open(disk: MemoryStorage, journal: Arc<MemoryJournal>) -> Test {
    let events: Arc<Mutex<Vec<VaultEvent>>> = Arc::default();
    let sink = events.clone();
    let vault = Vault::new(
        Arc::new(disk.clone()),
        Box::new(Shared(journal.clone())),
        Box::new(move |e| sink.lock().unwrap().push(e)),
    );
    vault.load().unwrap();
    events.lock().unwrap().clear();
    Test {
        disk,
        vault,
        journal,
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
                use mdvault_storage::Storage;
                disk.rename(&p("a.md"), &p("z/a2.md")).unwrap();
                left -= 1;
            }
            for note in ["b.md", "c.md"].iter().take(left) {
                disk.write_outside(&p(note), Some(finished[*note].as_bytes()));
            }
            let journal = Arc::new(MemoryJournal::default());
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
    let journal = Arc::new(MemoryJournal::default());
    journal.store(old.as_bytes()).unwrap();
    let t = open(MemoryStorage::new(files), journal);
    t.vault.forget_rename().unwrap();
    assert!(t.vault.interrupted_rename().unwrap().is_some());
    t.vault.finish_rename().unwrap();
    assert_eq!(t.text("b.md"), "[[c]]");

    // Neither lost nor replaced until it's given up.
    for unreadable in [r#"{"format":2,"what":"else"}"#, "damaged"] {
        let journal = Arc::new(MemoryJournal::default());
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
];

fn targets(
    vault: &Vault,
    files: &BTreeMap<String, String>,
) -> BTreeMap<String, Vec<Option<String>>> {
    // Ask the vault itself, through the rendered links.
    let mut out = BTreeMap::new();
    for (path, text) in files.iter().filter(|(p, _)| p.ends_with(".md")) {
        assert_eq!(
            parse(text).links.len(),
            text.matches("[t]").count() + text.matches("[i]").count() + text.matches("[[").count()
                - text.matches("`[[").count()
        );
        let mut found = Vec::new();
        for line in text.lines() {
            let html = vault.render(&p(path), line, "vault://");
            let after = |mark: &str| {
                html.split_once(mark)
                    .map(|(_, r)| r.split('"').next().unwrap().to_owned())
            };
            found.push(match html.contains("class=\"unresolved\"") {
                true => None,
                false => after("data-path=\"").or_else(|| after("src=\"vault://")),
            });
        }
        out.insert(path.clone(), found);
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
    ) {
        let disk = MemoryStorage::default();
        for (path, links) in &notes {
            let text: Vec<_> = links.iter().map(|l| LINKS[*l]).collect();
            let text = if PATHS[*path].ends_with(".md") { text.join("\n") } else { String::new() };
            let _ = mdvault_storage::Storage::create_file(&disk, &p(PATHS[*path]), text.as_bytes());
        }
        let from = PATHS.get(from).copied().unwrap_or(["x", "x/y"][from.saturating_sub(PATHS.len()).min(1)]);
        let to = if from.ends_with(".md") { TARGETS[to] } else if from.ends_with(".png") { "z/new pic.png" } else { "z/moved" };
        let t = open(disk, Arc::default());
        let before = t.disk.files();
        let targets_before = targets(&t.vault, &before);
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
        let fresh = open(t.disk.clone(), Arc::default());
        prop_assert_eq!(targets(&fresh.vault, &t.disk.files()), targets_after);
        prop_assert_eq!(fresh.vault.tree(), t.vault.tree());

        t.vault.undo_rename().unwrap();
        prop_assert_eq!(t.disk.files(), before);
    }
}
