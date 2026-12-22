//! The transfer queue. Progress is reported through events.

use muelle_core::{Result, transfer::Request};
use tauri::State;
use uuid::Uuid;

use crate::state::AppState;

#[tauri::command]
pub async fn add_transfers(
    state: State<'_, AppState>,
    session: Uuid,
    requests: Vec<Request>,
) -> Result<()> {
    let files = state.session(session)?.session.files().await?;
    let settings = state.settings().transfers;
    for request in requests {
        state
            .transfers
            .add(session, files.transfer.clone(), request, settings.clone())?;
    }
    Ok(())
}

#[tauri::command(async)]
pub fn pause_transfer(state: State<'_, AppState>, id: Uuid) -> Result<()> {
    state.transfers.pause(id)
}

/// Continues a transfer over `session`, which may be newer than the original.
#[tauri::command]
pub async fn resume_transfer(
    state: State<'_, AppState>,
    id: Uuid,
    session: Uuid,
    overwrite: bool,
) -> Result<()> {
    let files = state.session(session)?.session.files().await?;
    state
        .transfers
        .resume(id, session, files.transfer, overwrite)
}

#[tauri::command]
pub async fn cancel_transfer(state: State<'_, AppState>, id: Uuid) -> Result<()> {
    state.transfers.cancel(id)
}

#[tauri::command(async)]
pub fn clear_finished_transfers(state: State<'_, AppState>) {
    state.transfers.clear_finished();
}
