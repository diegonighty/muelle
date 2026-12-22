//! Dragging files out to other programs.

use std::{
    io::{self, Read, Seek, SeekFrom},
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::{Duration, UNIX_EPOCH},
};

use muelle_core::{
    Error, Result,
    export::{Exported, ExportedFile},
    remote::RemoteFs,
};
use muelle_dragout::{Contents, Item, Kind, Outcome, Source, Window};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncSeek, AsyncSeekExt},
    runtime::Handle,
};
use uuid::Uuid;

use crate::state::{AppState, blocking};

/// Tells the interface why files that were dragged out could not be read.
const FAILED_EVENT: &str = "drag-out-failed";

/// How a drag ended, for the interface.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DragEnd {
    Dropped,
    Cancelled,
    Returned,
}

/// Continues outside of the window a drag that started in it. Without a session
/// the files are of this computer.
#[tauri::command]
pub async fn drag_out(
    app: AppHandle,
    window: tauri::Window,
    state: State<'_, AppState>,
    session: Option<Uuid>,
    paths: Vec<String>,
) -> Result<DragEnd> {
    let window = handle(&window)?;
    let source = match session {
        Some(session) => {
            let files = state.session(session)?.session.files().await?;
            Some(Arc::new(RemoteSource {
                app,
                remote: files.transfer,
                paths: paths.clone(),
                exported: OnceLock::new(),
                runtime: Handle::current(),
            }))
        }
        None => None,
    };
    let outcome = blocking(move || {
        if let Some(source) = source {
            muelle_dragout::drag_source(window, source)
        } else {
            let paths = paths.into_iter().map(PathBuf::from).collect();
            muelle_dragout::drag_files(window, paths)
        }
        .map_err(|error| Error::Io(error.to_string()))
    })
    .await?;
    Ok(match outcome {
        Outcome::Dropped => DragEnd::Dropped,
        Outcome::Cancelled => DragEnd::Cancelled,
        Outcome::Returned => DragEnd::Returned,
    })
}

/// Whether the pointer is over this window. The interface cannot tell when
/// another window is in front, as it keeps receiving the pointer while dragging.
#[tauri::command(async)]
pub fn has_pointer(window: tauri::Window) -> Result<bool> {
    Ok(muelle_dragout::has_pointer(handle(&window)?))
}

#[cfg(windows)]
fn handle(window: &tauri::Window) -> Result<Window> {
    let handle = window
        .hwnd()
        .map_err(|error| Error::Io(error.to_string()))?;
    Ok(Window(handle.0 as isize))
}

#[cfg(not(windows))]
fn handle(_: &tauri::Window) -> Result<Window> {
    Err(Error::Io(
        io::Error::from(io::ErrorKind::Unsupported).to_string(),
    ))
}

/// Files of a server, read while the other program copies them.
struct RemoteSource {
    app: AppHandle,
    remote: RemoteFs,
    paths: Vec<String>,
    exported: OnceLock<Vec<Exported>>,
    runtime: Handle,
}

impl RemoteSource {
    /// The other program only says that something failed, so say what.
    fn report(&self, error: &Error) -> io::Error {
        if let Err(error) = self.app.emit(FAILED_EVENT, error) {
            tracing::warn!(%error, "could not report a failed drag");
        }
        io::Error::other(error.to_string())
    }
}

impl Source for RemoteSource {
    fn items(&self) -> io::Result<Vec<Item>> {
        let exported = self
            .runtime
            .block_on(self.remote.export(&self.paths))
            .map_err(|error| self.report(&error))?;
        let items = exported.iter().map(item).collect();
        // It is called once, so there is nothing to replace.
        let _ = self.exported.set(exported);
        Ok(items)
    }

    fn open(&self, index: usize) -> io::Result<Box<dyn Contents>> {
        let file = self
            .exported
            .get()
            .and_then(|exported| exported.get(index)?.file.as_ref())
            .ok_or(io::ErrorKind::NotFound)?;
        let reader = self
            .runtime
            .block_on(self.remote.read(&file.source))
            .map_err(|error| self.report(&error))?;
        Ok(Box::new(Blocking {
            runtime: self.runtime.clone(),
            inner: reader,
        }))
    }
}

fn item(exported: &Exported) -> Item {
    let kind = match &exported.file {
        None => Kind::Directory,
        Some(ExportedFile { version, .. }) => Kind::File {
            size: version.size,
            modified: version
                .modified
                .map(|seconds| UNIX_EPOCH + Duration::from_secs(seconds.into())),
        },
    };
    Item {
        path: exported.path.clone(),
        kind,
    }
}

/// Waits for an asynchronous reader, from threads that are free to wait.
struct Blocking<T> {
    runtime: Handle,
    inner: T,
}

impl<T: AsyncRead + Unpin> Read for Blocking<T> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.runtime.block_on(self.inner.read(buffer))
    }
}

impl<T: AsyncSeek + Unpin> Seek for Blocking<T> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.runtime.block_on(self.inner.seek(position))
    }
}
