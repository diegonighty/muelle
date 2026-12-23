//! The main window, and the ones that panels are moved to.
//!
//! The page of the main window opens the others with `window.open` and draws in
//! them, so a terminal moves between windows without being interrupted. They
//! run no code of their own and have no permissions.

use tauri::{
    AppHandle, PhysicalPosition, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder,
    webview::{Color, NewWindowFeatures, NewWindowResponse},
};

/// Label of the main window.
pub const MAIN: &str = "main";

/// Start of the label of every other window.
const PANEL_PREFIX: &str = "panel-";

/// Smallest size of a window of panels.
const MIN_SIZE: (f64, f64) = (360.0, 240.0);

/// Where the pointer holds a new window, from its corner.
const GRIP: (f64, f64) = (120.0, 20.0);

/// Opens the window described in the configuration.
pub fn open_main(app: &AppHandle) -> tauri::Result<()> {
    let config = app
        .config()
        .app
        .windows
        .iter()
        .find(|window| window.label == MAIN)
        .ok_or(tauri::Error::WindowNotFound)?;
    let handle = app.clone();
    WebviewWindowBuilder::from_config(app, config)?
        .on_new_window(move |url, features| {
            let Some(label) = panel_label(&url) else {
                return NewWindowResponse::Deny;
            };
            match open_panel(&handle, label, features) {
                Ok(window) => NewWindowResponse::Create { window },
                Err(error) => {
                    tracing::error!(%error, "could not open a window");
                    NewWindowResponse::Deny
                }
            }
        })
        .build()?;
    Ok(())
}

/// Reads the label from the address of an empty page. Nothing else is opened.
fn panel_label(url: &Url) -> Option<&str> {
    let is_empty = url.scheme() == "about" && url.path() == "blank";
    url.fragment()
        .filter(|label| is_empty && label.starts_with(PANEL_PREFIX))
}

fn open_panel(
    app: &AppHandle,
    label: &str,
    features: NewWindowFeatures,
) -> tauri::Result<WebviewWindow> {
    let blank = Url::parse("about:blank").map_err(|_| tauri::Error::WindowNotFound)?;
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::External(blank))
        .window_features(features)
        .title("Muelle")
        .min_inner_size(MIN_SIZE.0, MIN_SIZE.1)
        .decorations(false)
        // Shown once it is in its place.
        .visible(false)
        .background_color(Color(0, 0, 0, 255))
        .on_document_title_changed(|window, title| {
            if let Err(error) = window.set_title(&title) {
                tracing::warn!(%error, "could not name a window");
            }
        })
        .build()?;
    // The place is a detail: the window works anywhere.
    if let Err(error) = place_at_pointer(app, &window) {
        tracing::warn!(%error, "could not place a window");
    }
    window.show()?;
    window.set_focus()?;
    Ok(window)
}

/// Puts a window under the pointer, inside of its screen.
fn place_at_pointer(app: &AppHandle, window: &WebviewWindow) -> tauri::Result<()> {
    let pointer = app.cursor_position()?;
    let Some(monitor) = app.monitor_from_point(pointer.x, pointer.y)? else {
        return Ok(());
    };
    let area = monitor.work_area();
    let size = window.outer_size()?;
    let scale = monitor.scale_factor();
    let fit = |pointer: f64, grip: f64, start: i32, length: u32, needed: u32| {
        let start = f64::from(start);
        let last = start + f64::from(length) - f64::from(needed);
        (pointer - grip * scale).min(last).max(start)
    };
    window.set_position(PhysicalPosition::new(
        fit(
            pointer.x,
            GRIP.0,
            area.position.x,
            area.size.width,
            size.width,
        ),
        fit(
            pointer.y,
            GRIP.1,
            area.position.y,
            area.size.height,
            size.height,
        ),
    ))
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn panel_label_should_only_accept_empty_pages_with_a_label() {
        let label = |url: &str| panel_label(&Url::parse(url).unwrap()).map(str::to_owned);
        assert_eq!(label("about:blank#panel-1"), Some("panel-1".into()));
        assert_eq!(label("about:blank#main"), None);
        assert_eq!(label("about:blank"), None);
        assert_eq!(label("https://example.com/#panel-1"), None);
    }
}
