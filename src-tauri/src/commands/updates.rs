//! Updating the application itself.
//!
//! Where updates come from, and the key that has to sign them, are in
//! `tauri.conf.json`. Nothing that is not signed with it is ever run.

use std::sync::Mutex;

use muelle_core::{Error, Result};
use serde::Serialize;
use tauri::{AppHandle, Manager, State, ipc::Channel};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::state::{AppState, blocking, lock};

/// Whether new versions are published for this system.
pub const SUPPORTED: bool = cfg!(windows);

/// The new version that was found, until it is installed.
#[derive(Default)]
pub struct Updates(Mutex<Option<Update>>);

/// How much of the new version has been downloaded.
#[derive(Clone, Serialize)]
pub struct Progress {
    downloaded: u64,
    total: Option<u64>,
}

/// Looks for a newer version and returns its number.
#[tauri::command]
pub async fn check_update(app: AppHandle, state: State<'_, AppState>) -> Result<Option<String>> {
    let handle = app.clone();
    let found = app
        .updater_builder()
        // The process ends without the usual events once the installer starts.
        .on_before_exit(move || {
            handle.state::<AppState>().editing.finish();
            handle.cleanup_before_exit();
        })
        .build()
        .map_err(|error| failed(&error))?
        .check()
        .await
        .map_err(|error| failed(&error))?;
    let version = found.as_ref().map(|update| update.version.clone());
    *lock(&state.updates.0) = found;
    Ok(version)
}

/// Downloads the version that was found, verifies its signature and replaces
/// this one. The application closes, so it only returns if something fails.
#[tauri::command]
pub async fn install_update(
    state: State<'_, AppState>,
    on_progress: Channel<Progress>,
) -> Result<()> {
    let update = lock(&state.updates.0)
        .clone()
        .ok_or_else(|| Error::Update("there is no new version".to_owned()))?;
    let mut downloaded = 0;
    let installer = update
        .download(
            |bytes, total| {
                downloaded += bytes as u64;
                // Without anyone to look at it, the progress does not matter.
                let _ = on_progress.send(Progress { downloaded, total });
            },
            || {},
        )
        .await
        .map_err(|error| failed(&error))?;
    blocking(move || update.install(installer).map_err(|error| failed(&error))).await
}

fn failed(error: &tauri_plugin_updater::Error) -> Error {
    Error::Update(error.to_string())
}
