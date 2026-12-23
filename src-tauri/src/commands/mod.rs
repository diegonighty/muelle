//! Commands the interface can call.

#![expect(
    clippy::needless_pass_by_value,
    reason = "Tauri hands every argument over by value"
)]

pub mod agent;
pub mod app;
pub mod drag;
pub mod editing;
pub mod files;
pub mod profiles;
pub mod sessions;
pub mod transfers;
pub mod updates;
pub mod windows;

use muelle_core::{Error, Result};
use muelle_shell::Window;
use tauri::{AppHandle, Manager};

/// Finds a window for the shell of the system. The page of the main window acts
/// for every other one, so commands are told which one they are about.
fn window_named(app: &AppHandle, label: &str) -> Result<Window> {
    let window = app
        .get_webview_window(label)
        .ok_or_else(|| Error::Io(format!("there is no window {label}")))?;
    window_handle(&window)
}

/// Identifies a window for the shell of the system.
#[cfg(windows)]
fn window_handle(window: &tauri::WebviewWindow) -> Result<Window> {
    let handle = window
        .hwnd()
        .map_err(|error| Error::Io(error.to_string()))?;
    Ok(Window(handle.0 as isize))
}

#[cfg(not(windows))]
fn window_handle(_: &tauri::WebviewWindow) -> Result<Window> {
    Err(Error::Io(
        std::io::Error::from(std::io::ErrorKind::Unsupported).to_string(),
    ))
}
