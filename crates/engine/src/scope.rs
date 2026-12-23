//! What belongs to the vault. Everything in its folder does, except what is left out
//! automatically and what someone removed. Nothing here touches the disk.

use crate::Out;
use crate::refactor::moved;
use crate::resolve::key;
use mdvault_storage::RelPath;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Folders that programs fill and nobody keeps notes in. Spelled exactly like this.
const NAMES: &[&str] = &["node_modules", "target", "venv", "__pycache__"];
const EXTENSIONS: &[&str] = &["app", "photoslibrary", "musiclibrary", "tvlibrary"];

/// Raise this when an older mdvault could no longer read the choices.
const FORMAT: u32 = 1;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scope {
    /// By the key of the path. The one closest to a file decides about it.
    choices: BTreeMap<String, Choice>,
    /// The user's `Library` folder, if it's in the vault.
    library: Option<RelPath>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Choice {
    path: String,
    included: bool,
}

#[derive(Serialize, Deserialize)]
struct Record {
    format: u32,
    choices: Vec<Choice>,
}

impl Scope {
    pub fn new(library: Option<RelPath>) -> Self {
        Self {
            library,
            ..Self::default()
        }
    }

    /// Takes over the choices in a record made by `record`.
    pub fn read(&mut self, record: &[u8]) -> Result<(), String> {
        let record: Record = serde_json::from_slice(record).map_err(|e| e.to_string())?;
        if record.format > FORMAT {
            return Err("it was written by a newer version of mdvault".into());
        }
        let choices = record.choices.into_iter();
        self.choices = choices.map(|c| (key(&c.path), c)).collect();
        Ok(())
    }

    pub fn record(&self) -> Vec<u8> {
        let record = Record {
            format: FORMAT,
            choices: self.choices.values().cloned().collect(),
        };
        serde_json::to_vec_pretty(&record).expect("plain data")
    }

    /// `None` if it belongs to the vault.
    pub fn out(&self, path: &RelPath, is_folder: bool) -> Option<Out> {
        let text = path.as_str();
        let above = text.match_indices('/').map(|(end, _)| (&text[..end], true));
        above
            .chain([(text, is_folder)])
            .fold(None, |out, (path, is_folder)| {
                self.step(path, is_folder, out)
            })
    }

    pub fn includes(&self, path: &RelPath, is_folder: bool) -> bool {
        self.out(path, is_folder).is_none()
    }

    /// The same for something in a folder that belongs to the vault.
    pub fn includes_here(&self, path: &str, is_folder: bool) -> bool {
        self.step(path, is_folder, None).is_none()
    }

    /// The same for a file of a kind that mdvault can't show, of which there are many.
    pub fn includes_other(&self, folder: Option<&RelPath>, name: &str) -> bool {
        self.choices.is_empty()
            || match folder {
                Some(folder) => self.includes_here(&format!("{folder}/{name}"), false),
                None => self.includes_here(name, false),
            }
    }

    fn step(&self, path: &str, is_folder: bool, above: Option<Out>) -> Option<Out> {
        if !self.choices.is_empty()
            && let Some(choice) = self.choices.get(&key(path))
        {
            return (!choice.included).then_some(Out::Removed);
        }
        if is_folder && self.is_automatic(path) {
            return Some(Out::Automatic);
        }
        above
    }

    fn is_automatic(&self, path: &str) -> bool {
        let name = path.rsplit('/').next().unwrap_or(path);
        let extension = name.rsplit_once('.').map_or("", |(_, e)| e);
        NAMES.contains(&name)
            || EXTENSIONS.contains(&extension)
            || self.library.as_ref().is_some_and(|l| l.as_str() == path)
    }

    /// What belongs to the vault although the folder it's in doesn't, below `folder` or in
    /// the whole vault.
    pub fn islands(&self, folder: Option<&RelPath>) -> Vec<RelPath> {
        let below = folder.map_or(String::new(), |f| key(f.as_str()) + "/");
        let choices = self.choices.iter();
        let added = choices.filter(|(key, c)| c.included && key.starts_with(&below));
        added
            .filter_map(|(_, c)| RelPath::new(&*c.path).ok())
            .filter(|p| {
                p.parent()
                    .is_some_and(|parent| !self.includes(&parent, true))
            })
            .collect()
    }

    /// Whether a change at `path` can matter: to the vault, or to what is listed as left out
    /// in one of its folders.
    pub fn concerns(&self, path: &RelPath) -> bool {
        path.parent().is_none_or(|p| self.includes(&p, true))
            || self.includes(path, true)
            || !self.islands(Some(path)).is_empty()
    }

    /// What was removed, not counting what is left out automatically.
    pub fn removed(&self) -> Vec<RelPath> {
        let removed = self.choices.values().filter(|c| !c.included);
        removed.flat_map(|c| RelPath::new(&*c.path)).collect()
    }

    /// Only remembers what wouldn't be so anyway, so doing the opposite undoes it.
    pub fn set(&mut self, path: &RelPath, is_folder: bool, included: bool) {
        self.choices.remove(&key(path.as_str()));
        if self.includes(path, is_folder) != included {
            let path = path.to_string();
            self.choices.insert(key(&path), Choice { path, included });
        }
    }

    /// After a rename. What belonged to the vault still does, and what was removed stays
    /// removed. Doing it twice changes nothing.
    pub fn rename(&mut self, from: &RelPath, to: &RelPath) {
        for choice in self.take(from) {
            if let Ok(path) = RelPath::new(&*choice.path) {
                let path = moved(&path, from, to).to_string();
                self.choices.insert(key(&path), Choice { path, ..choice });
            }
        }
        let own = self.choices.get(&key(to.as_str()));
        if own.is_none_or(|c| c.included) {
            self.set(to, true, true);
        }
    }

    /// Takes out the choices about `path` and everything in it.
    pub fn take(&mut self, path: &RelPath) -> Vec<Choice> {
        let own = key(path.as_str());
        let below = format!("{own}/");
        let taken = |k: &String| *k == own || k.starts_with(&below);
        let (taken, rest) = std::mem::take(&mut self.choices)
            .into_iter()
            .partition(|(k, _)| taken(k));
        self.choices = rest;
        BTreeMap::into_values(taken).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(path: &str) -> RelPath {
        RelPath::new(path).unwrap()
    }

    #[test]
    fn the_closest_choice_decides() {
        let mut s = Scope::new(Some(p("me/Library")));
        for (path, out) in [
            ("a/target/x.md", Some(Out::Automatic)),
            ("a/Target/x.md", None),
            ("a/build/x.md", None),
            ("Photos.photoslibrary", Some(Out::Automatic)),
            ("me/Library/x", Some(Out::Automatic)),
            ("Library/x", None),
        ] {
            assert_eq!(s.out(&p(path), true), out, "{path}");
        }
        // Only folders are left out by name.
        assert!(s.includes(&p("target"), false));

        s.set(&p("Old"), true, false);
        s.set(&p("old/target/keep"), true, true);
        assert_eq!(s.out(&p("OLD/x.md"), false), Some(Out::Removed));
        assert!(s.includes(&p("old/target/keep/x.md"), false));
        assert_eq!(s.islands(None), [p("old/target/keep")]);
        assert_eq!(s.islands(Some(&p("old/target/keep"))), []);
        for (path, concerns) in [
            ("old", true),
            ("old/x.md", false),
            ("old/target", true),
            ("old/target/keep", true),
            ("old/target/keep/deep/x.md", true),
            ("a/target", true),
            ("a/target/x", false),
        ] {
            assert_eq!(s.concerns(&p(path)), concerns, "{path}");
        }

        let mut read = Scope::new(Some(p("me/Library")));
        read.read(&s.record()).unwrap();
        assert_eq!(read, s);
        // The opposite leaves nothing behind.
        s.set(&p("old"), true, true);
        s.set(&p("old/target/keep"), true, false);
        assert_eq!(s, Scope::new(Some(p("me/Library"))));
    }

    #[test]
    fn choices_follow_a_rename() {
        let mut s = Scope::default();
        s.set(&p("a/old"), true, false);
        let before = s.clone();
        s.rename(&p("a"), &p("target"));
        assert!(s.includes(&p("target/x.md"), false));
        assert!(!s.includes(&p("target/old/x.md"), false));
        let after = s.clone();
        s.rename(&p("a"), &p("target"));
        assert_eq!(s, after);
        s.rename(&p("target"), &p("a"));
        assert_eq!(s, before);
        // Removed before the rename is undone.
        s.set(&p("a"), true, false);
        s.rename(&p("a"), &p("b"));
        s.rename(&p("a"), &p("b"));
        assert!(!s.includes(&p("b"), true));
    }
}
