//! Browsing and managing files, on either side.
//!
//! A command without a session refers to this computer.

use muelle_core::{Result, entry::Listing, local, remote::RemoteFs};
use tauri::State;
use uuid::Uuid;

use crate::state::{AppState, blocking};

async fn remote(state: &AppState, session: Uuid) -> Result<RemoteFs> {
    Ok(state.session(session)?.session.files().await?.browse)
}

#[tauri::command]
pub async fn list_directory(
    state: State<'_, AppState>,
    session: Option<Uuid>,
    path: String,
) -> Result<Listing> {
    match session {
        Some(session) => remote(&state, session).await?.list(&path).await,
        None => blocking(move || local::list(&path)).await,
    }
}

#[tauri::command]
pub async fn create_directory(
    state: State<'_, AppState>,
    session: Option<Uuid>,
    directory: String,
    name: String,
) -> Result<()> {
    match session {
        Some(session) => {
            remote(&state, session)
                .await?
                .create_directory(&directory, &name)
                .await
        }
        None => blocking(move || local::create_directory(&directory, &name)).await,
    }
}

#[tauri::command]
pub async fn rename_entry(
    state: State<'_, AppState>,
    session: Option<Uuid>,
    directory: String,
    from: String,
    to: String,
) -> Result<()> {
    match session {
        Some(session) => {
            remote(&state, session)
                .await?
                .rename(&directory, &from, &to)
                .await
        }
        None => blocking(move || local::rename(&directory, &from, &to)).await,
    }
}

/// Deletes for good on a server, and moves to the recycle bin on this computer.
#[tauri::command]
pub async fn delete_entries(
    state: State<'_, AppState>,
    session: Option<Uuid>,
    directory: String,
    names: Vec<String>,
) -> Result<()> {
    match session {
        Some(session) => {
            remote(&state, session)
                .await?
                .delete(&directory, &names)
                .await
        }
        None => blocking(move || local::delete(&directory, &names)).await,
    }
}
