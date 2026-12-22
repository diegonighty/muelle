//! Editing remote files in a local program.

use muelle_core::Result;
use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::state::AppState;

/// Opens a remote file in the text editor. Saving it uploads it.
#[tauri::command]
pub async fn edit_file(
    app: AppHandle,
    state: State<'_, AppState>,
    session: Uuid,
    path: String,
) -> Result<()> {
    state.editing.open(&app, &state, session, path).await
}

/// Answers whether to replace a file that also changed on the server.
#[tauri::command(async)]
pub fn answer_edit(state: State<'_, AppState>, id: Uuid, replace: bool) {
    state.editing.answer(id, replace);
}
