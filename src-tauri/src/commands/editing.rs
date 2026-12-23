//! Editing remote files in a local program.

use std::path::{Path, PathBuf};

use base64::{Engine, engine::general_purpose::STANDARD};
use muelle_core::{Error, Result};
use serde::Serialize;
use tauri::{AppHandle, State};
use uuid::Uuid;

use crate::{
    commands::window_named,
    editing,
    state::{AppState, blocking},
};

/// What an editor is expected to open.
const TEXT_EXTENSION: &str = ".txt";

/// A program that may be chosen as the editor.
#[derive(Serialize)]
pub struct Program {
    name: String,
    path: PathBuf,
    recommended: bool,
    /// Address of an image that needs no further requests.
    icon: Option<String>,
}

/// Opens a file in the text editor. Without a session it is of this computer.
/// Otherwise, saving it uploads it.
#[tauri::command]
pub async fn edit_file(
    app: AppHandle,
    state: State<'_, AppState>,
    session: Option<Uuid>,
    path: String,
) -> Result<()> {
    if let Some(session) = session {
        return state.editing.open(&app, &state, session, path).await;
    }
    let settings = state.settings().editing;
    blocking(move || editing::launch(&settings, Path::new(&path))).await
}

/// Asks which program should open a file of this computer, and opens it.
#[tauri::command]
pub async fn open_with(app: AppHandle, window: String, path: PathBuf) -> Result<()> {
    let window = window_named(&app, &window)?;
    blocking(move || {
        muelle_shell::open_with(window, &path).map_err(|error| Error::from_io(&error, &path))
    })
    .await
}

/// Lists the installed programs that can edit text.
#[tauri::command]
pub async fn list_editors() -> Result<Vec<Program>> {
    let programs = blocking(|| {
        muelle_shell::programs_for(TEXT_EXTENSION).map_err(|error| Error::Io(error.to_string()))
    })
    .await?;
    Ok(programs
        .into_iter()
        .map(|program| Program {
            name: program.name,
            path: program.path,
            recommended: program.recommended,
            icon: program
                .icon
                .map(|image| format!("data:image/bmp;base64,{}", STANDARD.encode(image))),
        })
        .collect())
}

/// Answers whether to replace a file that also changed on the server.
#[tauri::command(async)]
pub fn answer_edit(state: State<'_, AppState>, id: Uuid, replace: bool) {
    state.editing.answer(id, replace);
}
