use crate::{Error, Result};
use std::borrow::Borrow;
use std::fmt;

/// A path relative to the vault root, such as `trips/plan.md`.
///
/// Always stays inside the vault as written: no `..`, no absolute paths, and no hidden
/// (dot) names, which keeps folders like `.obsidian` and `.git` out of reach.
/// Spelled exactly as on disk, never Unicode-normalized.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RelPath(String);

impl RelPath {
    pub fn new(path: impl Into<String>) -> Result<Self> {
        let path = path.into();
        let ok = path.split('/').all(|part| {
            !part.is_empty() && !part.starts_with('.') && !part.contains('\0') && part.len() <= 255
        });
        if ok {
            Ok(Self(path))
        } else {
            Err(Error::InvalidPath(path))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// `None` for something at the top level.
    pub fn parent(&self) -> Option<RelPath> {
        self.0
            .rsplit_once('/')
            .map(|(parent, _)| Self(parent.to_owned()))
    }

    pub fn name(&self) -> &str {
        self.0.rsplit_once('/').map_or(&self.0, |(_, name)| name)
    }

    pub fn extension(&self) -> Option<&str> {
        self.name().rsplit_once('.').map(|(_, ext)| ext)
    }

    /// True for `self` itself and anything below it.
    pub fn contains(&self, other: &RelPath) -> bool {
        other
            .0
            .strip_prefix(&self.0)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
    }
}

/// Paths sort and compare as their text does.
impl Borrow<str> for RelPath {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RelPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
