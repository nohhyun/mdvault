//! Updates from GitHub, only when asked for. Nothing else in mdvault uses the network.
//!
//! The window calls these in order and saves all notes in between. The updater refuses files
//! that aren't signed with our key, and versions that aren't newer. Previews are only offered
//! when the user has included them.

use crate::commands::{Failure, Reply, remember_window};
use crate::keys::{Link, current_key};
use crate::previews::{Release, newest, offers};
use crate::state::AppState;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use tauri::{AppHandle, State, Url};
use tauri_plugin_updater::{Error, Update, UpdaterBuilder, UpdaterExt};
use ts_rs::TS;

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct UpdateCheck {
    pub current: String,
    /// Whether this copy is a preview.
    pub preview: bool,
    /// Whether newer previews were looked for.
    pub previews: bool,
    /// `null` if there is nothing newer to offer.
    pub newer: Option<NewVersion>,
}

#[derive(Debug, Clone, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct NewVersion {
    pub version: String,
    pub preview: bool,
    pub notes: String,
    /// False if this copy can't replace itself, because it isn't in an Applications folder.
    pub installable: bool,
}

/// The update found last, and its file once downloaded.
#[derive(Default)]
pub struct Found(Mutex<Option<(Update, Vec<u8>)>>);

impl Found {
    fn set(&self, found: Option<(Update, Vec<u8>)>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = found;
    }

    fn get(&self) -> Reply<(Update, Vec<u8>)> {
        let found = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        found
            .clone()
            .ok_or_else(|| Failure::other("check for updates first"))
    }
}

fn describe(e: Error) -> Failure {
    Failure::other(match e {
        Error::ReleaseNotFound => "GitHub has no update information right now.".into(),
        Error::Reqwest(_) | Error::Network(_) => format!("GitHub couldn't be reached. ({e})"),
        Error::Minisign(_) | Error::Base64(_) | Error::SignatureUtf8(_) => {
            format!(
                "The download's signature isn't one this copy accepts, so it was thrown away. \
                 The release notes on GitHub say if this version has to be installed by hand. ({e})"
            )
        }
        e => e.to_string(),
    })
}

/// Tests put a copy in a folder of the same name.
fn in_applications(executable: &Path) -> bool {
    executable
        .ancestors()
        .find(|p| p.extension().is_some_and(|e| e == "app"))
        .and_then(Path::parent)
        .and_then(Path::file_name)
        .is_some_and(|name| name == "Applications")
}

#[tauri::command]
pub async fn check_update(
    app: AppHandle,
    state: State<'_, AppState>,
    found: State<'_, Found>,
) -> Reply<UpdateCheck> {
    found.set(None);
    let previews = state.previews();
    let update = match find(&app, previews).await.map_err(describe)? {
        Some(update) => expect_current_key(&app, update, previews)?,
        None => None,
    };
    let newer = update.as_ref().map(|u| NewVersion {
        version: u.version.clone(),
        preview: Version::parse(&u.version).is_ok_and(|v| !v.pre.is_empty()),
        notes: u.body.clone().unwrap_or_default(),
        installable: std::env::current_exe().is_ok_and(|exe| in_applications(&exe)),
    });
    if let Some(mut update) = update {
        // The limit covers the whole download, which may be slow.
        update.timeout = Some(Duration::from_secs(600));
        found.set(Some((update, Vec::new())));
    }
    Ok(UpdateCheck {
        current: app.package_info().version.to_string(),
        preview: !app.package_info().version.pre.is_empty(),
        previews,
        newer,
    })
}

const TIMEOUT: Duration = Duration::from_secs(20);

fn updater(app: &AppHandle, previews: bool) -> UpdaterBuilder {
    app.updater_builder()
        .timeout(TIMEOUT)
        .version_comparator(move |current, found| offers(&current, &found.version, previews))
}

/// The newest version to offer: the latest release or, if included, a preview that's newer.
async fn find(app: &AppHandle, previews: bool) -> Result<Option<Update>, Error> {
    let release = updater(app, previews).build()?.check().await;
    if !previews {
        return release;
    }
    let Some((version, info)) = newest(list(app).await?) else {
        return release;
    };
    let release = match release {
        // There may be previews before the first release.
        Err(Error::ReleaseNotFound) => None,
        release => release?,
    };
    if let Some(release) = &release
        && Version::parse(&release.version).is_ok_and(|v| v >= version)
    {
        return Ok(Some(release.clone()));
    }
    let preview = updater(app, previews).endpoints(vec![info])?.build()?;
    Ok(preview.check().await?.or(release))
}

/// GitHub's list of the latest releases, without drafts.
async fn list(app: &AppHandle) -> Result<Vec<Release>, Error> {
    let url = app
        .config()
        .plugins
        .0
        .get("previews")
        .and_then(|previews| previews.get("list")?.as_str())
        .and_then(|url| Url::parse(url).ok())
        .ok_or(Error::EmptyEndpoints)?;
    // The updater has chosen the encryption for all connections in the check before this one.
    let client = reqwest::Client::builder()
        .user_agent("mdvault")
        .timeout(TIMEOUT)
        .build()?;
    let reply = client.get(url).send().await?.error_for_status()?;
    Ok(reply.json().await?)
}

/// The updater only knows the key this copy was built with. If the release proves that there is
/// a newer one, the same update has to be signed with that.
fn expect_current_key(app: &AppHandle, update: Update, previews: bool) -> Reply<Option<Update>> {
    let own = app
        .config()
        .plugins
        .0
        .get("updater")
        .and_then(|updater| updater.get("pubkey")?.as_str())
        .ok_or_else(|| Failure::other("this copy has no key for updates"))?;
    let links = match update.raw_json.get("keys") {
        Some(links) => Vec::<Link>::deserialize(links).map_err(Failure::other)?,
        None => Vec::new(),
    };
    updater(app, previews)
        .pubkey(current_key(own, &links))
        .build()
        .and_then(|updater| updater.restore_update(update.raw_json))
        .map_err(describe)
}

/// Downloads the update and checks its signature.
#[tauri::command]
pub async fn download_update(state: State<'_, AppState>, found: State<'_, Found>) -> Reply<()> {
    state.check_no_open_rename()?;
    let (update, _) = found.get()?;
    let file = update.download(|_, _| {}, || {}).await.map_err(describe)?;
    found.set(Some((update, file)));
    Ok(())
}

/// Replaces the app on disk. This one keeps running until `restart`.
#[tauri::command(async)]
pub fn install_update(state: State<AppState>, found: State<Found>) -> Reply<()> {
    // The next version may not understand the record of this one.
    state.check_no_open_rename()?;
    let (update, file) = found.get()?;
    if !std::env::current_exe().is_ok_and(|exe| in_applications(&exe)) {
        return Err(Failure::other("this copy isn't in an Applications folder"));
    }
    update.install(file).map_err(describe)?;
    found.set(None);
    Ok(())
}

/// The window calls this once everything is saved.
#[tauri::command]
pub fn restart(app: AppHandle, state: State<AppState>) {
    remember_window(&app, &state);
    app.request_restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_replaces_copies_in_an_applications_folder() {
        let inside = |p: &str| in_applications(Path::new(p));
        assert!(inside("/Applications/mdvault.app/Contents/MacOS/mdvault"));
        assert!(inside(
            "/Users/x/Applications/mdvault.app/Contents/MacOS/mdvault"
        ));
        assert!(!inside(
            "/x/target/release/bundle/macos/mdvault.app/Contents/MacOS/mdvault"
        ));
        assert!(!inside("/x/target/release/mdvault"));
        assert!(!inside("/Applications/mdvault"));
    }
}
