//! Directory entries, shared by the local and the remote file systems.

use serde::Serialize;

/// What an entry is, after following symbolic links.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    /// A directory, or a link to one.
    Directory,
    /// A regular file, or a link to one.
    File,
    /// Sockets, devices and broken links.
    Other,
}

/// One item of a directory.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    /// Name inside its directory.
    pub name: String,
    /// What the entry is.
    pub kind: Kind,
    /// Whether the entry is a symbolic link.
    pub link: bool,
    /// Whether the entry is hidden by convention.
    pub hidden: bool,
    /// Size in bytes.
    pub size: u64,
    /// Modification time in seconds since the Unix epoch.
    pub modified: Option<u64>,
    /// Unix permission bits, where they exist.
    pub mode: Option<u32>,
}

/// The contents of a directory.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Listing {
    /// Absolute path of the directory.
    pub path: String,
    /// Absolute path of its parent, unless it is a root.
    pub parent: Option<String>,
    /// Its entries, directories first.
    pub entries: Vec<Entry>,
    /// Free space on its volume, when known.
    pub free_bytes: Option<u64>,
}

/// Sorts directories first and then by name, ignoring case.
pub(crate) fn sort(entries: &mut [Entry]) {
    entries.sort_by_cached_key(|entry| (entry.kind != Kind::Directory, entry.name.to_lowercase()));
}
