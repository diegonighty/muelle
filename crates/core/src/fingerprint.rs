//! Telling versions of a file apart without reading it.

use std::time::UNIX_EPOCH;

use russh_sftp::client::fs::Metadata;

/// Size and modification time, to the second, which is all that servers offer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint {
    /// Size in bytes.
    pub size: u64,
    /// Seconds since the Unix epoch.
    pub modified: Option<u32>,
}

impl Fingerprint {
    /// Describes a file of this computer.
    #[must_use]
    pub fn of_local(metadata: &std::fs::Metadata) -> Self {
        let modified = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .and_then(|age| u32::try_from(age.as_secs()).ok());
        Self {
            size: metadata.len(),
            modified,
        }
    }

    pub(crate) fn of_remote(metadata: &Metadata) -> Self {
        Self {
            size: metadata.len(),
            modified: metadata.mtime,
        }
    }
}
