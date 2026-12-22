//! Decisions about what agents ask for.

use tauri::State;
use uuid::Uuid;

use crate::state::AppState;

#[tauri::command]
pub fn answer_agent(state: State<'_, AppState>, id: Uuid, allow: bool) {
    state.agents.answer(id, allow);
}
