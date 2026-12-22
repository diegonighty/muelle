//! Saved connections.

use muelle_core::{Result, profile::Profile};
use tauri::State;
use uuid::Uuid;

use crate::state::AppState;

/// Saves a profile and returns the updated list.
#[tauri::command(async)]
pub fn save_profile(state: State<'_, AppState>, mut profile: Profile) -> Result<Vec<Profile>> {
    let previous = state.profiles.get(profile.id).ok();
    let id = profile.id;
    // Neither a saved secret nor a permission may reach a different account.
    if previous.is_some_and(|old| !old.same_account(&profile)) {
        state.secrets.remove(id)?;
        profile.agent_commands.clear();
    }
    state.profiles.save(profile)?;
    state.profiles.list()
}

/// Deletes a profile with its secret and returns the updated list.
#[tauri::command(async)]
pub fn delete_profile(state: State<'_, AppState>, id: Uuid) -> Result<Vec<Profile>> {
    state.secrets.remove(id)?;
    state.profiles.remove(id)?;
    state.profiles.list()
}
