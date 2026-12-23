//! Deciding where links lead, and how to write a link to a given file.

use crate::refactor::moved;
use mdvault_markdown::{Link, LinkStyle, encode_path};
use mdvault_storage::{FileKind, RelPath};
use std::collections::HashMap;
use unicode_normalization::{UnicodeNormalization, is_nfc};

/// Names compare without regard to case or Unicode form, as they do on a Mac volume.
pub fn key(name: &str) -> String {
    if name.is_ascii() {
        name.to_ascii_lowercase()
    } else if is_nfc(name) {
        name.to_lowercase()
    } else {
        name.nfc().collect::<String>().to_lowercase()
    }
}

fn last(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Every path in the vault, arranged for lookup.
#[derive(Clone, Default)]
pub struct Names {
    by_path: HashMap<String, Vec<(RelPath, bool)>>,
    /// Keys of full paths, by the key of their last part.
    by_name: HashMap<String, Vec<String>>,
    /// Files outside the vault, by the key of their path. Only found by links that name them
    /// directly and lead nowhere else.
    removed: HashMap<String, RelPath>,
}

impl Names {
    pub fn insert(&mut self, path: &RelPath, kind: FileKind) {
        let full = key(path.as_str());
        let entries = self.by_path.entry(full.clone()).or_default();
        if entries.iter().any(|(p, _)| p == path) {
            return;
        }
        entries.push((path.clone(), kind == FileKind::Folder));
        entries.sort();
        if entries.len() == 1 {
            self.by_name
                .entry(last(&full).to_owned())
                .or_default()
                .push(full);
        }
    }

    pub fn remove(&mut self, path: &RelPath) {
        let full = key(path.as_str());
        let Some(entries) = self.by_path.get_mut(&full) else {
            return;
        };
        entries.retain(|(p, _)| p != path);
        if entries.is_empty() {
            self.by_path.remove(&full);
            if let Some(paths) = self.by_name.get_mut(last(&full)) {
                paths.retain(|p| *p != full);
                if paths.is_empty() {
                    self.by_name.remove(last(&full));
                }
            }
        }
    }

    pub fn insert_removed(&mut self, path: RelPath) {
        self.removed.insert(key(path.as_str()), path);
    }

    /// Follows a rename.
    pub fn move_removed(&mut self, from: &RelPath, to: &RelPath) {
        for path in std::mem::take(&mut self.removed).into_values() {
            self.insert_removed(moved(&path, from, to));
        }
    }

    fn removed_at(&self, path: &str) -> Option<RelPath> {
        let mut keys = with_note(&key(path)).into_iter();
        keys.find_map(|key| self.removed.get(&key).cloned())
    }

    /// An exact path: as a file, then as a note without its extension, then as a folder.
    fn at(&self, path: &str) -> Option<RelPath> {
        let full = key(path);
        let pick = |key: &str, folder: bool| {
            let entries = self.by_path.get(key)?;
            let mut matching = entries.iter().filter(|(_, is_folder)| *is_folder == folder);
            let first = matching.clone().next();
            matching
                .find(|(p, _)| p.as_str() == path)
                .or(first)
                .map(|(p, _)| p.clone())
        };
        pick(&full, false)
            .or_else(|| pick(&format!("{full}.md"), false))
            .or_else(|| pick(&full, true))
    }

    /// The shortest path ending in `path`, then the first alphabetically.
    fn ending(&self, path: &str) -> Option<RelPath> {
        let full = key(path);
        let find = |wanted: &str| {
            let suffix = format!("/{wanted}");
            let paths = self.by_name.get(last(wanted))?;
            let best = paths
                .iter()
                .filter(|p| *p == wanted || p.ends_with(&suffix))
                .min_by_key(|p| (p.matches('/').count(), p.len(), *p))?;
            self.at(best)
        };
        let direct = find(&full);
        // Prefer a note over a folder of the same name.
        let is_folder = |p: &RelPath| {
            self.by_path[&key(p.as_str())]
                .iter()
                .any(|(q, folder)| q == p && *folder)
        };
        match direct {
            Some(p) if !is_folder(&p) => Some(p),
            direct => find(&format!("{full}.md")).or(direct),
        }
    }

    pub fn resolve(&self, source: &RelPath, path: &str, style: LinkStyle) -> Option<RelPath> {
        if path.is_empty() {
            return None;
        }
        let exact = exact_paths(source, path, style);
        let found = exact.iter().find_map(|p| self.at(p));
        found
            .or_else(|| {
                let path = path.trim_matches('/');
                (style.is_wiki() && !has_dots(path)).then(|| self.ending(path))?
            })
            .or_else(|| exact.iter().find_map(|p| self.removed_at(p)))
    }

    pub fn resolve_link(&self, source: &RelPath, link: &Link) -> Option<RelPath> {
        self.resolve(source, &link.path, link.style)
    }

    /// Text for a link from `source` to `target`, staying close to how it `was` written.
    /// `None` if this kind of link can't express the target.
    pub fn write_link(
        &self,
        source: &RelPath,
        target: &RelPath,
        was: &WrittenAs,
    ) -> Option<String> {
        let full = target.as_str();
        let short = full
            .strip_suffix(".md")
            .filter(|s| !s.is_empty() && !s.ends_with('/'));
        let forms: Vec<&str> = match short {
            Some(short) if !was.extension => vec![short, full],
            _ => vec![full],
        };
        for form in forms {
            for candidate in candidates(source, form, was) {
                let candidate = if was.trailing_slash {
                    candidate + "/"
                } else {
                    candidate
                };
                if self.resolve(source, &candidate, was.style).as_ref() == Some(target)
                    && let Some(text) = encode_path(was.style, was.bracketed, &candidate)
                {
                    return Some(text);
                }
            }
        }
        None
    }
}

/// `..` has no meaning when searching by name, but works from the note's folder.
fn has_dots(path: &str) -> bool {
    path.split('/').any(|part| part == ".." || part == ".")
}

/// A path a link names, then the note it can mean.
pub fn with_note(path: &str) -> [String; 2] {
    [path.to_owned(), format!("{path}.md")]
}

/// The places a link names directly, the preferred one first.
pub fn exact_paths(source: &RelPath, path: &str, style: LinkStyle) -> Vec<String> {
    let folder = source.parent();
    let folder = folder.as_ref().map_or("", RelPath::as_str);
    if !style.is_wiki() {
        return join(folder, path).into_iter().collect();
    }
    let path = path.trim_matches('/');
    let from_root = (!has_dots(path)).then(|| path.to_owned());
    from_root.into_iter().chain(join(folder, path)).collect()
}

/// How a link was written, so a rewritten one can look the same.
pub struct WrittenAs {
    pub style: LinkStyle,
    pub bracketed: bool,
    pub extension: bool,
    /// A Markdown link that starts at the vault root.
    pub from_root: bool,
    pub trailing_slash: bool,
    /// Number of path parts.
    pub parts: usize,
}

impl WrittenAs {
    pub fn like(link: &Link) -> Self {
        Self {
            style: link.style,
            bracketed: link.bracketed,
            extension: key(&link.path).ends_with(".md"),
            from_root: link.path.starts_with('/'),
            trailing_slash: link.path.ends_with('/'),
            parts: link.path.trim_matches('/').split('/').count(),
        }
    }
}

fn candidates(source: &RelPath, target: &str, was: &WrittenAs) -> Vec<String> {
    if !was.style.is_wiki() {
        if was.from_root {
            return vec![format!("/{target}")];
        }
        let folder = source.parent();
        return vec![relative(
            folder.as_ref().map_or("", RelPath::as_str),
            target,
        )];
    }
    // From the shortest ending of the path to all of it.
    let parts: Vec<&str> = target.split('/').collect();
    let fewest = was.parts.clamp(1, parts.len());
    (fewest..=parts.len())
        .map(|n| parts[parts.len() - n..].join("/"))
        .collect()
}

/// Applies `path` to `folder`. `None` if that leaves the vault.
pub fn join(folder: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = match path.starts_with('/') {
        true => Vec::new(),
        false => folder.split('/').filter(|p| !p.is_empty()).collect(),
    };
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => drop(parts.pop()?),
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The way from `folder` to `target`, using `..` where needed.
fn relative(folder: &str, target: &str) -> String {
    let from: Vec<&str> = folder.split('/').filter(|p| !p.is_empty()).collect();
    let to: Vec<&str> = target.split('/').collect();
    let shared = from
        .iter()
        .zip(&to[..to.len() - 1])
        .take_while(|(a, b)| a == b)
        .count();
    let up = std::iter::repeat_n("..", from.len() - shared);
    let path = up
        .chain(to[shared..].iter().copied())
        .collect::<Vec<_>>()
        .join("/");
    // `a:b.md` alone would read as a web address.
    if mdvault_markdown::is_external(&path) {
        format!("./{path}")
    } else {
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use LinkStyle::{Markdown, Wiki};

    fn p(path: &str) -> RelPath {
        RelPath::new(path).unwrap()
    }

    fn names(paths: &[&str]) -> Names {
        let mut names = Names::default();
        for path in paths {
            let folder = path.ends_with('/');
            let path = p(path.trim_end_matches('/'));
            let kind = if folder {
                FileKind::Folder
            } else {
                FileKind::of(&path)
            };
            names.insert(&path, kind);
        }
        names
    }

    #[test]
    fn resolution_rules() {
        let n = names(&[
            "plan.md",
            "a/",
            "a/plan.md",
            "a/b/",
            "a/b/plan.md",
            "a/b/only.md",
            "a/pic.PNG",
            "z/deep/er/x.md",
            "y/deep/x.md",
            "여행.md",
            "topic/",
            "topic.md",
            "v1.2.md",
        ]);
        let check = |source: &str, path: &str, style, expected: Option<&str>| {
            let found = n.resolve(&p(source), path, style);
            assert_eq!(
                found.as_ref().map(RelPath::as_str),
                expected,
                "{path} from {source}"
            );
        };
        // The vault root first, then the note's own folder, then the shortest path.
        check("a/b/x.md", "plan", Wiki, Some("plan.md"));
        check("a/b/x.md", "b/plan", Wiki, Some("a/b/plan.md"));
        check("a/b/x.md", "only", Wiki, Some("a/b/only.md"));
        check("plan.md", "only", Wiki, Some("a/b/only.md"));
        check("plan.md", "x", Wiki, Some("y/deep/x.md"));
        check("plan.md", "PIC.png", Wiki, Some("a/pic.PNG"));
        check("plan.md", "v1.2", Wiki, Some("v1.2.md"));
        check(
            "a/plan.md",
            "여행".nfd().collect::<String>().as_str(),
            Wiki,
            Some("여행.md"),
        );
        // A note wins over a folder of the same name. Folders can be linked too.
        check("plan.md", "topic", Wiki, Some("topic.md"));
        check("a/plan.md", "b/", Markdown, Some("a/b"));
        // Markdown links are only ever relative to the note.
        check("a/plan.md", "plan.md", Markdown, Some("a/plan.md"));
        check("a/plan.md", "../plan.md", Markdown, Some("plan.md"));
        check("a/plan.md", "/plan.md", Markdown, Some("plan.md"));
        check("a/plan.md", "b/only", Markdown, Some("a/b/only.md"));
        check("a/plan.md", "only.md", Markdown, None);
        // Never outside the vault.
        check("a/plan.md", "../../plan.md", Markdown, None);
        check("a/plan.md", "../../etc/passwd", Wiki, None);
        check("a/plan.md", "", Markdown, None);
    }

    #[test]
    fn removing_forgets() {
        let mut n = names(&["a/x.md", "b/x.md"]);
        n.remove(&p("a/x.md"));
        assert_eq!(n.resolve(&p("n.md"), "x", Wiki), Some(p("b/x.md")));
        n.remove(&p("b/x.md"));
        assert_eq!(n.resolve(&p("n.md"), "x", Wiki), None);
        assert!(n.by_name.is_empty() && n.by_path.is_empty());
    }

    #[test]
    fn relative_paths() {
        assert_eq!(relative("", "a/b.md"), "a/b.md");
        assert_eq!(relative("a", "a/b.md"), "b.md");
        assert_eq!(relative("a/c", "a/b.md"), "../b.md");
        assert_eq!(relative("a/b", "a"), "../../a");
        assert_eq!(relative("", "ab:c.md"), "./ab:c.md");
    }
}
