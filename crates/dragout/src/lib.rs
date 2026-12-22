//! Dragging files out of a window, to the file explorer or to other programs.
//!
//! The files do not need to exist on this computer: their contents are read
//! from a [`Source`] once they are dropped somewhere.
//!
//! Only Windows is supported for now. See [`SUPPORTED`].

use std::{
    io::{self, Read, Seek},
    path::PathBuf,
    sync::Arc,
    time::SystemTime,
};

#[cfg(windows)]
mod windows;

/// Whether this system can drag files out.
pub const SUPPORTED: bool = cfg!(windows);

/// Identifies the window the drag starts from.
#[derive(Debug, Clone, Copy)]
pub struct Window(pub isize);

/// A file or directory being offered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// Relative path. A directory comes before what it contains.
    pub path: PathBuf,
    /// What it is.
    pub kind: Kind,
}

/// What an [`Item`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A directory. Its contents are items of their own.
    Directory,
    /// A file.
    File {
        /// Size in bytes.
        size: u64,
        /// Modification time.
        modified: Option<SystemTime>,
    },
}

/// The contents of a file.
pub trait Contents: Read + Seek + Send {}

impl<T: Read + Seek + Send> Contents for T {}

/// Files that are not on this computer.
///
/// It is used from other threads, and possibly for a long time after the drag
/// has ended: until the other program has finished copying.
pub trait Source: Send + Sync + 'static {
    /// Lists everything that is being dragged. Called once at most.
    fn items(&self) -> io::Result<Vec<Item>>;

    /// Opens a file, given its position in the list.
    fn open(&self, index: usize) -> io::Result<Box<dyn Contents>>;
}

/// How a drag ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Something accepted the files. It may still be copying them.
    Dropped,
    /// Nothing was dropped.
    Cancelled,
    /// The pointer came back to the window, still pressed.
    Returned,
}

/// Whether the pointer is over the window, and not over another one in front.
#[must_use]
#[cfg_attr(not(windows), expect(unused_variables))]
pub fn has_pointer(window: Window) -> bool {
    #[cfg(windows)]
    return windows::has_pointer(window);
    #[cfg(not(windows))]
    true
}

/// Drags files of this computer. Blocks until the drag ends.
#[cfg_attr(not(windows), expect(unused_variables, clippy::needless_pass_by_value))]
pub fn drag_files(window: Window, paths: Vec<PathBuf>) -> io::Result<Outcome> {
    #[cfg(windows)]
    return windows::drag_files(window, paths);
    #[cfg(not(windows))]
    Err(io::ErrorKind::Unsupported.into())
}

/// Drags files from anywhere else. Blocks until the drag ends.
#[cfg_attr(not(windows), expect(unused_variables, clippy::needless_pass_by_value))]
pub fn drag_source(window: Window, source: Arc<dyn Source>) -> io::Result<Outcome> {
    #[cfg(windows)]
    return windows::drag_source(window, source);
    #[cfg(not(windows))]
    Err(io::ErrorKind::Unsupported.into())
}
