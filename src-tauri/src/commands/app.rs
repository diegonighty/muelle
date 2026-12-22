//! Start-up data and settings.

use std::path::PathBuf;

use muelle_core::{Error, Result, local, profile::Profile, settings::Settings};
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::{commands::updates, state::AppState};

/// Everything the interface needs to draw its first frame.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    settings: Settings,
    profiles: Vec<Profile>,
    local_roots: Vec<String>,
    version: &'static str,
    /// Program that agents start, followed by the argument `mcp`.
    executable: PathBuf,
    agent_log: PathBuf,
    /// Whether files can be dragged to other programs.
    drag_out: bool,
    /// Whether the system can list programs and ask for one.
    open_with: bool,
    /// Whether there are updates for this system.
    updates: bool,
}

#[tauri::command(async)]
pub fn bootstrap(state: State<'_, AppState>) -> Result<Bootstrap> {
    Ok(Bootstrap {
        settings: state.settings(),
        profiles: state.profiles.list()?,
        local_roots: local::roots(),
        version: env!("CARGO_PKG_VERSION"),
        executable: std::env::current_exe().map_err(|error| Error::Io(error.to_string()))?,
        agent_log: state.agents.audit_path(),
        drag_out: muelle_shell::SUPPORTED,
        open_with: muelle_shell::SUPPORTED,
        updates: updates::SUPPORTED,
    })
}

#[tauri::command(async)]
pub fn save_settings(app: AppHandle, state: State<'_, AppState>, settings: Settings) -> Result<()> {
    let agents = settings.agent.enabled;
    state.save_settings(settings)?;
    state
        .agents
        .set_enabled(&app, agents)
        .map_err(|error| Error::Io(error.to_string()))
}
