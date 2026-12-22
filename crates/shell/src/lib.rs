//! What Muelle needs from the shell of the system.
//!
//! It drags files out of a window, to the file explorer or to other programs,
//! and finds the programs that can open a file.
//!
//! The files do not need to exist on this computer: their contents are read
//! from a [`Source`] once they are dropped somewhere.
//!
//! Only Windows is supported for now. See [`SUPPORTED`].

use std::{
    io::{self, Read, Seek},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};

#[cfg(windows)]
mod windows;

/// Whether this system can do what this crate offers.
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

/// An installed program that can open some kind of file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// Name to show.
    pub name: String,
    /// Its executable.
    pub path: PathBuf,
    /// Whether the system suggests it for that kind of file.
    pub recommended: bool,
    /// Its icon, as a BMP image.
    pub icon: Option<Vec<u8>>,
}

/// Lists the programs that can open files with an extension, such as `.txt`.
/// The suggested ones come first.
#[cfg_attr(not(windows), expect(unused_variables))]
pub fn programs_for(extension: &str) -> io::Result<Vec<Program>> {
    #[cfg(windows)]
    return windows::programs::programs_for(extension);
    #[cfg(not(windows))]
    Err(io::ErrorKind::Unsupported.into())
}

/// Asks the user which program should open a file, and opens it. Blocks until
/// the user answers.
#[cfg_attr(not(windows), expect(unused_variables))]
pub fn open_with(window: Window, file: &Path) -> io::Result<()> {
    #[cfg(windows)]
    return windows::programs::open_with(window, file);
    #[cfg(not(windows))]
    Err(io::ErrorKind::Unsupported.into())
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
