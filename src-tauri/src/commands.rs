//! What the window can ask for. These only convert types and call the engine.

use crate::state::{AppState, OpenVault, Session};
use mdvault_engine::*;
use mdvault_storage::{
    ContentHash, DiskRecord, DiskStorage, Error as StorageError, ReadOnlyStorage, RelPath, Storage,
};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FailureCode {
    NotFound,
    AlreadyExists,
    ReadOnly,
    NotReady,
    Other,
}

#[derive(Debug, Serialize, TS)]
#[ts(export)]
pub struct Failure {
    pub code: FailureCode,
    pub message: String,
}

impl Failure {
    pub fn other(message: impl ToString) -> Self {
        Self {
            code: FailureCode::Other,
            message: message.to_string(),
        }
    }
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        let code = match &e {
            Error::Storage(StorageError::NotFound(_)) => FailureCode::NotFound,
            Error::Storage(StorageError::AlreadyExists(_)) => FailureCode::AlreadyExists,
            Error::Storage(StorageError::ReadOnly) => FailureCode::ReadOnly,
            Error::NotReady => FailureCode::NotReady,
            _ => FailureCode::Other,
        };
        Self {
            code,
            message: e.to_string(),
        }
    }
}

impl From<StorageError> for Failure {
    fn from(e: StorageError) -> Self {
        Error::from(e).into()
    }
}

pub type Reply<T> = std::result::Result<T, Failure>;

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct VaultInfo {
    pub id: u32,
    pub name: String,
    pub root: String,
    pub read_only: bool,
    /// Search, backlinks and rename are available already.
    pub ready: bool,
    pub session: Session,
    pub interrupted: Option<Interrupted>,
    /// Why the record of the last rename can't be read, if it can't.
    pub rename_problem: Option<String>,
    /// Why the list of what was removed from the vault can't be read, if it can't.
    pub choices_problem: Option<String>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct EventMessage {
    pub vault: u32,
    pub event: VaultEvent,
}

fn vault(state: &AppState, id: u32) -> Reply<Arc<OpenVault>> {
    state
        .get(id)
        .ok_or_else(|| Failure::other("this vault is no longer open"))
}

fn path(path: &str) -> Reply<RelPath> {
    Ok(RelPath::new(path)?)
}

fn open(app: &AppHandle, state: &AppState, root: &Path) -> Reply<VaultInfo> {
    let root = root.canonicalize().map_err(Failure::other)?;
    let mut choices_problem = None;
    let open = match state.find(&root) {
        Some(open) => open,
        None => {
            let id = state.new_id();
            let disk = Arc::new(DiskStorage::open(&root, &state.data).map_err(Failure::other)?);
            let storage: Arc<dyn Storage> = match state.read_only {
                true => Arc::new(ReadOnlyStorage(disk.clone())),
                false => disk.clone(),
            };
            let name = ContentHash::of(root.to_string_lossy().as_bytes()).to_hex();
            let journal = state
                .data
                .join("journal")
                .join(&name[..16])
                .join("rename.json");
            let choices = state
                .data
                .join("choices")
                .join(format!("{}.json", &name[..16]));
            let home = app.path().home_dir().and_then(|h| Ok(h.canonicalize()?));
            let library = home.ok().and_then(|home| {
                let library = home.join("Library");
                RelPath::new(library.strip_prefix(&root).ok()?.to_str()?).ok()
            });
            let target = app.clone();
            let vault = Vault::new(
                storage,
                Box::new(DiskRecord(journal)),
                Box::new(DiskRecord(choices)),
                library,
                Box::new(move |event| {
                    let _ = target.emit("vault", EventMessage { vault: id, event });
                }),
            );
            choices_problem = vault.read_choices().err();
            let open = Arc::new(OpenVault {
                id,
                root,
                vault,
                disk,
            });
            state.set_open(open.clone()).map_err(Failure::other)?;
            let (loading, app) = (open.vault.clone(), app.clone());
            std::thread::spawn(move || {
                if let Err(e) = loading.load() {
                    let _ = app.emit("vault-failed", e.to_string());
                }
            });
            open
        }
    };
    let (interrupted, rename_problem) = match open.vault.interrupted_rename() {
        _ if state.read_only => (None, None),
        Ok(interrupted) => (interrupted, None),
        Err(e) => (None, Some(e.to_string())),
    };
    Ok(VaultInfo {
        id: open.id,
        name: open
            .root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        root: open.root.to_string_lossy().into_owned(),
        read_only: state.read_only,
        ready: open.vault.is_ready(),
        session: state.session(&open.root),
        interrupted,
        rename_problem,
        choices_problem,
    })
}

/// Reopens the vault given on the command line, or the last one.
#[tauri::command(async)]
pub fn startup(app: AppHandle, state: State<AppState>) -> Reply<Option<VaultInfo>> {
    // After the page reloads, stay with the vault that is open.
    if let Some(root) = state.current() {
        return open(&app, &state, &root).map(Some);
    }
    let given = std::env::args_os()
        .skip(1)
        .find(|a| !a.to_string_lossy().starts_with('-'));
    let root = given.map(PathBuf::from).or_else(|| state.last_vault());
    root.filter(|r| r.is_dir())
        .map(|root| open(&app, &state, &root))
        .transpose()
}

#[tauri::command(async)]
pub fn choose_vault(app: AppHandle, state: State<AppState>) -> Reply<Option<VaultInfo>> {
    let Some(folder) = app
        .dialog()
        .file()
        .set_can_create_directories(true)
        .blocking_pick_folder()
    else {
        return Ok(None);
    };
    let folder = folder.into_path().map_err(Failure::other)?;
    open(&app, &state, &folder).map(Some)
}

#[tauri::command(async)]
pub fn save_session(state: State<AppState>, vault_id: u32, session: Session) -> Reply<()> {
    let open = vault(&state, vault_id)?;
    state
        .set_session(&open.root, session)
        .map_err(Failure::other)
}

/// What changed in each version.
#[tauri::command]
pub fn release_notes() -> &'static str {
    include_str!("../../CHANGELOG.md")
}

/// Lets a test script choose from the menu bar.
#[cfg(feature = "smoke")]
#[tauri::command]
pub fn choose_menu(app: AppHandle, id: &str) {
    crate::menu::chosen(&app, id);
}

pub fn remember_window(app: &AppHandle, state: &AppState) {
    if let Some(window) = app.get_webview_window("main")
        && let (Ok(size), Ok(scale)) = (window.inner_size(), window.scale_factor())
    {
        let size = size.to_logical::<f64>(scale);
        let _ = state.set_window((size.width, size.height));
    }
}

/// The window calls this once everything is saved.
#[tauri::command]
pub fn quit(app: AppHandle, state: State<AppState>) {
    remember_window(&app, &state);
    app.exit(0);
}

#[tauri::command(async)]
pub fn tree(state: State<AppState>, vault_id: u32) -> Reply<Vec<TreeEntry>> {
    Ok(vault(&state, vault_id)?.vault.tree())
}

/// What is in a folder that isn't part of `tree`. An empty path is the top level.
#[tauri::command(async)]
pub fn other_files(state: State<AppState>, vault_id: u32, folder: &str) -> Reply<Vec<TreeEntry>> {
    let folder = (!folder.is_empty()).then(|| path(folder)).transpose()?;
    Ok(vault(&state, vault_id)?
        .vault
        .other_files(folder.as_ref())?)
}

#[tauri::command(async)]
pub fn set_in_vault(
    state: State<AppState>,
    vault_id: u32,
    item: &str,
    included: bool,
) -> Reply<()> {
    Ok(vault(&state, vault_id)?
        .vault
        .set_in_vault(&path(item)?, included)?)
}

#[tauri::command(async)]
pub fn removed(state: State<AppState>, vault_id: u32) -> Reply<Vec<String>> {
    Ok(vault(&state, vault_id)?.vault.removed())
}

#[tauri::command(async)]
pub fn read_note(state: State<AppState>, vault_id: u32, note: &str) -> Reply<NoteText> {
    Ok(vault(&state, vault_id)?.vault.read_note(&path(note)?)?)
}

#[tauri::command(async)]
pub fn save_note(
    state: State<AppState>,
    vault_id: u32,
    note: &str,
    text: &str,
    format: TextFormat,
    base: &str,
) -> Reply<SaveResult> {
    let base = ContentHash::from_hex(base).ok_or_else(|| Failure::other("invalid version"))?;
    Ok(vault(&state, vault_id)?
        .vault
        .save_note(&path(note)?, text, format, base)?)
}

#[tauri::command(async)]
pub fn create_note(state: State<AppState>, vault_id: u32, note: &str, text: &str) -> Reply<()> {
    Ok(vault(&state, vault_id)?
        .vault
        .create_note(&path(note)?, text)?)
}

#[tauri::command(async)]
pub fn create_folder(state: State<AppState>, vault_id: u32, folder: &str) -> Reply<()> {
    Ok(vault(&state, vault_id)?
        .vault
        .create_folder(&path(folder)?)?)
}

#[tauri::command(async)]
pub fn trash(state: State<AppState>, vault_id: u32, item: &str) -> Reply<()> {
    Ok(vault(&state, vault_id)?.vault.trash(&path(item)?)?)
}

#[tauri::command(async)]
pub fn plan_rename(
    state: State<AppState>,
    vault_id: u32,
    from: &str,
    to: &str,
) -> Reply<RenamePreview> {
    if state.read_only {
        return Err(StorageError::ReadOnly.into());
    }
    Ok(vault(&state, vault_id)?
        .vault
        .plan_rename(&path(from)?, &path(to)?)?)
}

#[tauri::command(async)]
pub fn apply_rename(state: State<AppState>, vault_id: u32, plan: u64) -> Reply<RenameResult> {
    Ok(vault(&state, vault_id)?.vault.apply_rename(plan)?)
}

#[tauri::command(async)]
pub fn undo_rename(state: State<AppState>, vault_id: u32) -> Reply<RenameResult> {
    Ok(vault(&state, vault_id)?.vault.undo_rename()?)
}

#[tauri::command(async)]
pub fn finish_rename(state: State<AppState>, vault_id: u32) -> Reply<RenameResult> {
    Ok(vault(&state, vault_id)?.vault.finish_rename()?)
}

#[tauri::command(async)]
pub fn forget_rename(state: State<AppState>, vault_id: u32) -> Reply<()> {
    Ok(vault(&state, vault_id)?.vault.forget_rename()?)
}

#[tauri::command(async)]
pub fn render(state: State<AppState>, vault_id: u32, note: &str, text: &str) -> Reply<String> {
    let base = format!("vault://localhost/{vault_id}/");
    Ok(vault(&state, vault_id)?
        .vault
        .render(&path(note)?, text, &base))
}

#[tauri::command(async)]
pub fn search(state: State<AppState>, vault_id: u32, query: &str) -> Reply<Option<SearchResult>> {
    Ok(vault(&state, vault_id)?.vault.search(query)?)
}

#[tauri::command(async)]
pub fn quick_open(state: State<AppState>, vault_id: u32, query: &str) -> Reply<Vec<String>> {
    Ok(vault(&state, vault_id)?.vault.quick_open(query))
}

#[tauri::command(async)]
pub fn complete_link(
    state: State<AppState>,
    vault_id: u32,
    note: &str,
    query: &str,
    kind: LinkKind,
) -> Reply<Vec<LinkSuggestion>> {
    Ok(vault(&state, vault_id)?
        .vault
        .complete_link(&path(note)?, query, kind))
}

#[tauri::command(async)]
pub fn path_for_link(
    state: State<AppState>,
    vault_id: u32,
    note: &str,
    target: &str,
    kind: LinkKind,
) -> Reply<String> {
    Ok(vault(&state, vault_id)?
        .vault
        .path_for_link(&path(note)?, target, kind)?
        .to_string())
}

#[tauri::command(async)]
pub fn heading_line(
    state: State<AppState>,
    vault_id: u32,
    note: &str,
    heading: &str,
) -> Reply<Option<u32>> {
    Ok(vault(&state, vault_id)?
        .vault
        .heading_line(&path(note)?, heading))
}

#[tauri::command(async)]
pub fn backlinks(state: State<AppState>, vault_id: u32, target: &str) -> Reply<Vec<NoteMatches>> {
    Ok(vault(&state, vault_id)?.vault.backlinks(&path(target)?)?)
}

/// Opens a web or mail link in its default app.
#[tauri::command(async)]
pub fn open_external(url: &str) -> Reply<()> {
    let lower = url.to_ascii_lowercase();
    if !["https://", "http://", "mailto:"]
        .iter()
        .any(|s| lower.starts_with(s))
    {
        return Err(Failure::other("only web and mail links can be opened"));
    }
    run_open(&[url.as_ref()])
}

/// Types that open as documents. Anything else could run code, so it's only shown in Finder.
const DOCUMENTS: &[&str] = &[
    "md", "markdown", "txt", "log", "csv", "tsv", "json", "xml", "yaml", "yml", "toml", "pdf",
    "html", "htm", "png", "jpg", "jpeg", "gif", "svg", "webp", "heic", "heif", "avif", "bmp",
    "tiff", "mov", "mp4", "m4v", "mp3", "m4a", "wav", "doc", "docx", "xls", "xlsx", "ppt", "pptx",
    "pages", "numbers", "key", "epub", "rtf",
];

#[tauri::command(async)]
pub fn open_file(state: State<AppState>, vault_id: u32, item: &str) -> Reply<()> {
    let item = path(item)?;
    let real = vault(&state, vault_id)?.disk.locate(&item)?;
    let extension = real.extension().map(|e| e.to_string_lossy().to_lowercase());
    if real.is_file() && extension.is_some_and(|e| DOCUMENTS.contains(&e.as_str())) {
        run_open(&[real.as_os_str()])
    } else {
        run_open(&["-R".as_ref(), real.as_os_str()])
    }
}

#[tauri::command(async)]
pub fn reveal(state: State<AppState>, vault_id: u32, item: &str) -> Reply<()> {
    let real = vault(&state, vault_id)?.disk.locate(&path(item)?)?;
    run_open(&["-R".as_ref(), real.as_os_str()])
}

pub fn run_open(args: &[&std::ffi::OsStr]) -> Reply<()> {
    let status = Command::new("/usr/bin/open")
        .args(args)
        .status()
        .map_err(Failure::other)?;
    if status.success() {
        Ok(())
    } else {
        Err(Failure::other("macOS could not open it"))
    }
}
