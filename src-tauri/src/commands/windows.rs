//! What the interface needs to know about the windows.

use muelle_core::{Error, Result};
use serde::Serialize;
use tauri::{AppHandle, Manager};

use crate::commands::window_named;

/// A point of one of the windows, in the units of the interface.
#[derive(Serialize)]
pub struct Spot {
    label: String,
    x: f64,
    y: f64,
}

/// Finds the window of Muelle under the pointer. While dragging, the interface
/// only knows about the window where the drag started.
#[tauri::command(async)]
pub fn window_at_pointer(app: AppHandle) -> Result<Option<Spot>> {
    let failed = |error: tauri::Error| Error::Io(error.to_string());
    let pointer = app.cursor_position().map_err(failed)?;
    for (label, window) in app.webview_windows() {
        let origin = window.inner_position().map_err(failed)?;
        let size = window.inner_size().map_err(failed)?;
        let x = pointer.x - f64::from(origin.x);
        let y = pointer.y - f64::from(origin.y);
        let inside =
            (0.0..f64::from(size.width)).contains(&x) && (0.0..f64::from(size.height)).contains(&y);
        // Another program may be in front, where the system can tell.
        let covered =
            muelle_shell::SUPPORTED && !muelle_shell::has_pointer(window_named(&app, &label)?);
        if inside && !covered {
            let scale = window.scale_factor().map_err(failed)?;
            return Ok(Some(Spot {
                label,
                x: x / scale,
                y: y / scale,
            }));
        }
    }
    Ok(None)
}
