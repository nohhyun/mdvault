//! Data exchanged with the window. The TypeScript versions are generated from these.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Kind {
    Folder,
    Markdown,
    Image,
    Pdf,
    Html,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct TreeEntry {
    pub path: String,
    pub kind: Kind,
    pub downloaded: bool,
    /// Why it isn't part of the vault, if it isn't.
    pub out: Option<Out>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Out {
    /// Someone removed it, or a folder it's in.
    Removed,
    /// Folders like this are left out unless someone adds them.
    Automatic,
    /// Hidden folders can't be added.
    Hidden,
}

/// What must be put back when saving, so that untouched content keeps its exact bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct TextFormat {
    /// The file starts with a byte order mark.
    pub bom: bool,
    /// Every line ends in CRLF. The text given to the editor uses LF.
    pub crlf: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct NoteText {
    pub text: String,
    pub hash: String,
    pub format: TextFormat,
    /// False if the file isn't UTF-8. `text` is then only an approximation.
    pub editable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum SaveResult {
    Saved {
        hash: String,
    },
    /// The file changed on disk since it was read. Nothing was overwritten.
    Conflict,
    /// The file is gone.
    Missing,
}

/// A line of a note with a marked part. Positions are in UTF-16 units, as in JavaScript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Snippet {
    /// 1-based.
    pub line: u32,
    pub text: String,
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct NoteMatches {
    pub path: String,
    pub lines: Vec<Snippet>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, TS)]
#[ts(export)]
pub struct SearchResult {
    pub notes: Vec<NoteMatches>,
    /// There are more matches than returned.
    pub more: bool,
    /// Notes that couldn't be searched because they aren't downloaded.
    pub skipped: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum LinkKind {
    Wiki,
    Markdown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct LinkSuggestion {
    pub path: String,
    /// What to write in the link.
    pub insert: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct RenamePreview {
    #[ts(type = "number")]
    pub id: u64,
    pub from: String,
    pub to: String,
    pub links: u32,
    pub notes: Vec<String>,
    /// Notes whose links couldn't be checked: not downloaded, or not UTF-8.
    pub unchecked: Vec<String>,
    /// Links that can't be written for the new name, as `note: link`.
    pub unfixable: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, TS)]
#[ts(export)]
pub struct RenameResult {
    pub updated: Vec<String>,
    /// Notes left alone because they changed in the meantime, or couldn't be written.
    pub skipped: Vec<String>,
}

/// A rename that was interrupted, for example by a crash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[ts(export)]
pub struct Interrupted {
    pub from: String,
    pub to: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(export)]
pub enum VaultEvent {
    /// Files were added, removed, renamed or downloaded.
    TreeChanged,
    /// A file changed other than through `save_note`.
    FileChanged { path: String },
    /// Something was renamed from within the app.
    Renamed { from: String, to: String },
    /// Search, backlinks and rename are available.
    Ready {
        notes: u32,
        /// Notes not in the index because they aren't downloaded.
        skipped: u32,
        /// Folders that couldn't be read.
        unreadable: u32,
    },
}
