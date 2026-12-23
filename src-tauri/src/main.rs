//! Desktop shell of Muelle: exposes `muelle-core` to the interface.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod agent;
mod commands;
mod editing;
mod state;
mod windows;

use tauri::{Manager, RunEvent, WindowEvent};
use tracing_subscriber::EnvFilter;

use crate::state::{AppState, config_directory};

/// Environment variable that controls logging, such as `MUELLE_LOG=debug`.
const LOG_VARIABLE: &str = "MUELLE_LOG";

/// Runs as a server for AI agents, instead of opening a window.
const MCP_ARGUMENT: &str = "mcp";

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let filter = EnvFilter::try_from_env(LOG_VARIABLE).unwrap_or_else(|_| EnvFilter::new("warn"));
    // Standard output belongs to the agent when running as its server.
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    let context = tauri::generate_context!();
    if std::env::args().nth(1).as_deref() == Some(MCP_ARGUMENT) {
        return agent::mcp::serve(config_directory(&context.config().identifier)?);
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(|app| {
            let state = AppState::new(app.handle())?;
            let agents = state.settings().agent.enabled;
            app.manage(state);
            // Agents are an extra: the application is useful without them.
            let state = app.state::<AppState>();
            if let Err(error) = state.agents.set_enabled(app.handle(), agents) {
                tracing::error!(%error, "agents cannot connect");
            }
            windows::open_main(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            // The other windows live inside the page of the main one.
            if matches!(event, WindowEvent::Destroyed) && window.label() == windows::MAIN {
                window.app_handle().exit(0);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::agent::answer_agent,
            commands::app::bootstrap,
            commands::app::save_settings,
            commands::profiles::save_profile,
            commands::profiles::delete_profile,
            commands::sessions::connect,
            commands::sessions::trust_host,
            commands::sessions::disconnect,
            commands::sessions::open_terminal,
            commands::sessions::write_terminal,
            commands::sessions::resize_terminal,
            commands::sessions::acknowledge_terminal,
            commands::drag::drag_out,
            commands::drag::has_pointer,
            commands::editing::edit_file,
            commands::editing::answer_edit,
            commands::editing::open_with,
            commands::editing::list_editors,
            commands::files::list_directory,
            commands::files::create_directory,
            commands::files::rename_entry,
            commands::files::delete_entries,
            commands::transfers::add_transfers,
            commands::transfers::pause_transfer,
            commands::transfers::resume_transfer,
            commands::transfers::cancel_transfer,
            commands::transfers::clear_finished_transfers,
            commands::updates::check_update,
            commands::updates::install_update,
            commands::windows::window_at_pointer,
        ])
        .build(context)?
        .run(|app, event| {
            if matches!(event, RunEvent::Exit) {
                app.state::<AppState>().editing.finish();
            }
        });
    Ok(())
}
