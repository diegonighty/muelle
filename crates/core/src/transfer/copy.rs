//! Copying one file, with support for picking up where it was left.

use std::{
    collections::HashMap,
    io::SeekFrom,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, UNIX_EPOCH},
};

use russh_sftp::{
    client::fs::{File as RemoteFile, Metadata},
    protocol::OpenFlags,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt};

use super::{Direction, lock, plan::PlannedFile};
use crate::{Error, Result, remote::RemoteFs, settings::Transfers};

const ACCESS_BITS: u32 = 0o7777;

/// Identifies the version of the source a partial copy was made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Fingerprint {
    size: u64,
    modified: Option<u32>,
}

impl Fingerprint {
    fn of_local(metadata: &std::fs::Metadata) -> Self {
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

    fn of_remote(metadata: &Metadata) -> Self {
        Self {
            size: metadata.len(),
            modified: metadata.mtime,
        }
    }
}

pub(super) struct Copier<'a> {
    pub(super) remote: &'a RemoteFs,
    pub(super) settings: &'a Transfers,
    pub(super) direction: Direction,
    pub(super) overwrite: bool,
    pub(super) progress: &'a AtomicU64,
    pub(super) partials: &'a Mutex<HashMap<String, Fingerprint>>,
}

impl Copier<'_> {
    /// Creates the destination directories, merging with existing ones only if
    /// that was allowed.
    pub(super) async fn create_directories(&self, directories: &[String]) -> Result<()> {
        // The first directory contains all others: if it is new, so are they.
        for (index, directory) in directories.iter().enumerate() {
            let exists = match self.direction {
                Direction::Upload => match self.remote.sftp.metadata(directory.as_str()).await {
                    Ok(metadata) if metadata.file_type().is_dir() => true,
                    Ok(_) => return Err(Error::AlreadyExists(directory.clone())),
                    Err(_) => {
                        self.remote
                            .sftp
                            .create_dir(directory.as_str())
                            .await
                            .map_err(|error| Error::from_sftp(error, directory))?;
                        false
                    }
                },
                Direction::Download => match tokio::fs::create_dir(directory).await {
                    Ok(()) => false,
                    Err(_) if Path::new(directory).is_dir() => true,
                    Err(error) => return Err(Error::from_io(&error, Path::new(directory))),
                },
            };
            if index == 0 && exists && !self.overwrite {
                return Err(Error::AlreadyExists(directory.clone()));
            }
        }
        Ok(())
    }

    /// Copies one file and returns its size.
    pub(super) async fn copy(&self, file: &PlannedFile) -> Result<u64> {
        match self.direction {
            Direction::Upload => self.upload(&file.source, &file.target).await,
            Direction::Download => self.download(&file.source, &file.target).await,
        }
    }

    async fn upload(&self, source: &str, target: &str) -> Result<u64> {
        let source_path = Path::new(source);
        let read_failed = |error: std::io::Error| Error::from_io(&error, source_path);
        let mut reader = tokio::fs::File::open(source).await.map_err(read_failed)?;
        let fingerprint = Fingerprint::of_local(&reader.metadata().await.map_err(read_failed)?);

        let existing = self.remote.symlink_metadata(target).await?;
        if existing.is_some() && !self.overwrite {
            return Err(Error::AlreadyExists(target.to_owned()));
        }
        // Write through links, instead of replacing the link with a file.
        let (target, existing) = match existing {
            Some(metadata) if metadata.file_type().is_symlink() => {
                let failed = |error| Error::from_sftp(error, target);
                let sftp = &self.remote.sftp;
                let resolved = sftp.canonicalize(target).await.map_err(failed)?;
                let metadata = sftp.metadata(resolved.as_str()).await.map_err(failed)?;
                (resolved, Some(metadata))
            }
            other => (target.to_owned(), other),
        };
        if existing.as_ref().is_some_and(|m| m.file_type().is_dir()) {
            return Err(Error::AlreadyExists(target));
        }

        let partial = format!("{target}{}", self.settings.partial_suffix);
        let (mut writer, offset) = match self
            .open_remote_partial(&partial, fingerprint, existing.as_ref())
            .await
        {
            // The file may be writable even though its directory is not.
            Err(Error::PermissionDenied(_)) if existing.is_some() => {
                return self
                    .upload_in_place(&mut reader, &target, fingerprint)
                    .await;
            }
            other => other?,
        };
        reader
            .seek(SeekFrom::Start(offset))
            .await
            .map_err(read_failed)?;
        self.pump(&mut reader, &mut writer, offset, fingerprint.size)
            .await
            .map_err(|failure| failure.describe(source, &partial))?;
        self.apply_attributes(&writer, fingerprint, existing.as_ref())
            .await;
        writer
            .close()
            .await
            .map_err(|error| describe(&error, &partial))?;

        self.replace_remote(&partial, &target, existing.is_some())
            .await?;
        lock(self.partials).remove(&partial);
        Ok(fingerprint.size)
    }

    async fn open_remote_partial(
        &self,
        partial: &str,
        fingerprint: Fingerprint,
        existing: Option<&Metadata>,
    ) -> Result<(RemoteFile, u64)> {
        let sftp = &self.remote.sftp;
        let failed = |error| Error::from_sftp(error, partial);
        if self.can_resume(partial, fingerprint)
            && let Some(metadata) = self.remote.symlink_metadata(partial).await?
        {
            let offset = self.safe_offset(metadata.len(), fingerprint.size);
            let mut file = sftp
                .open_with_flags(partial, OpenFlags::WRITE)
                .await
                .map_err(failed)?;
            file.seek(SeekFrom::Start(offset))
                .await
                .map_err(|error| describe(&error, partial))?;
            return Ok((file, offset));
        }
        if self.remote.exists(partial).await? {
            self.remote.delete_file(partial.to_owned()).await?;
        }
        // Start with the final permissions: a private file must not be readable
        // by others while it is being replaced. EXCLUDE refuses planted links.
        let attributes = Metadata {
            permissions: existing
                .and_then(|metadata| metadata.permissions)
                .map(|mode| mode & ACCESS_BITS),
            ..Metadata::empty()
        };
        let flags = OpenFlags::CREATE | OpenFlags::EXCLUDE | OpenFlags::WRITE;
        let file = sftp
            .open_with_flags_and_attributes(partial, flags, attributes)
            .await
            .map_err(failed)?;
        lock(self.partials).insert(partial.to_owned(), fingerprint);
        Ok((file, 0))
    }

    async fn upload_in_place(
        &self,
        reader: &mut tokio::fs::File,
        target: &str,
        fingerprint: Fingerprint,
    ) -> Result<u64> {
        let mut writer = self
            .remote
            .sftp
            .open_with_flags(target, OpenFlags::WRITE | OpenFlags::TRUNCATE)
            .await
            .map_err(|error| Error::from_sftp(error, target))?;
        self.pump(reader, &mut writer, 0, fingerprint.size)
            .await
            .map_err(|failure| failure.describe(target, target))?;
        writer
            .close()
            .await
            .map_err(|error| describe(&error, target))?;
        Ok(fingerprint.size)
    }

    /// Gives the new file the owner and permissions of the one it replaces.
    /// Failures are expected without privileges and do not affect the contents.
    async fn apply_attributes(
        &self,
        file: &RemoteFile,
        source: Fingerprint,
        replaced: Option<&Metadata>,
    ) {
        if let Some(replaced) = replaced {
            let ownership = Metadata {
                uid: replaced.uid,
                gid: replaced.gid,
                ..Metadata::empty()
            };
            // Changing the owner may reset permission bits, so it goes first.
            if let Err(error) = file.set_metadata(ownership).await {
                tracing::debug!(%error, "could not keep the owner of a replaced file");
            }
            let permissions = Metadata {
                permissions: replaced.permissions.map(|mode| mode & ACCESS_BITS),
                ..Metadata::empty()
            };
            if let Err(error) = file.set_metadata(permissions).await {
                tracing::debug!(%error, "could not keep the permissions of a replaced file");
            }
        }
        if self.settings.preserve_times && source.modified.is_some() {
            let times = Metadata {
                atime: source.modified,
                mtime: source.modified,
                ..Metadata::empty()
            };
            if let Err(error) = file.set_metadata(times).await {
                tracing::debug!(%error, "could not keep the modification time");
            }
        }
    }

    async fn replace_remote(&self, partial: &str, target: &str, exists: bool) -> Result<()> {
        let sftp = &self.remote.sftp;
        let failed = |error| Error::from_sftp(error, target);
        if sftp.posix_rename(partial, target).await.map_err(failed)? {
            return Ok(());
        }
        // Plain SFTP cannot rename over an existing file.
        if exists {
            self.remote.delete_file(target.to_owned()).await?;
        }
        sftp.rename(partial, target).await.map_err(failed)
    }

    async fn download(&self, source: &str, target: &str) -> Result<u64> {
        let failed = |error| Error::from_sftp(error, source);
        let mut reader = self.remote.sftp.open(source).await.map_err(failed)?;
        let fingerprint = Fingerprint::of_remote(&reader.metadata().await.map_err(failed)?);

        let mut target = PathBuf::from(target);
        match tokio::fs::symlink_metadata(&target).await {
            Ok(_) if !self.overwrite => {
                return Err(Error::AlreadyExists(target.display().to_string()));
            }
            Ok(metadata) if metadata.is_dir() => {
                return Err(Error::AlreadyExists(target.display().to_string()));
            }
            Ok(metadata) if metadata.is_symlink() => {
                target = tokio::fs::canonicalize(&target)
                    .await
                    .map_err(|error| Error::from_io(&error, &target))?;
            }
            _ => {}
        }

        let partial = format!("{}{}", target.display(), self.settings.partial_suffix);
        let partial_path = Path::new(&partial);
        let (mut writer, offset) = self.open_local_partial(&partial, fingerprint).await?;
        reader
            .seek(SeekFrom::Start(offset))
            .await
            .map_err(|error| describe(&error, source))?;
        self.pump(&mut reader, &mut writer, offset, fingerprint.size)
            .await
            .map_err(|failure| failure.describe(source, &partial))?;

        let write_failed = |error: std::io::Error| Error::from_io(&error, partial_path);
        let writer = writer.into_std().await;
        if self.settings.preserve_times
            && let Some(modified) = fingerprint.modified
        {
            let time = UNIX_EPOCH + Duration::from_secs(modified.into());
            writer.set_modified(time).map_err(write_failed)?;
        }
        drop(writer);
        tokio::fs::rename(partial_path, &target)
            .await
            .map_err(|error| Error::from_io(&error, &target))?;
        lock(self.partials).remove(&partial);
        Ok(fingerprint.size)
    }

    async fn open_local_partial(
        &self,
        partial: &str,
        fingerprint: Fingerprint,
    ) -> Result<(tokio::fs::File, u64)> {
        let path = Path::new(partial);
        let failed = |error: std::io::Error| Error::from_io(&error, path);
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true);
        if self.can_resume(partial, fingerprint)
            && let Ok(mut file) = options.open(path).await
        {
            let length = file.metadata().await.map_err(failed)?.len();
            let offset = self.safe_offset(length, fingerprint.size);
            file.seek(SeekFrom::Start(offset)).await.map_err(failed)?;
            return Ok((file, offset));
        }
        match tokio::fs::remove_file(path).await {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(failed(error));
            }
            _ => {}
        }
        let file = options.create_new(true).open(path).await.map_err(failed)?;
        lock(self.partials).insert(partial.to_owned(), fingerprint);
        Ok((file, 0))
    }

    /// Only partial files of this very job and source version can be continued.
    fn can_resume(&self, partial: &str, fingerprint: Fingerprint) -> bool {
        lock(self.partials).get(partial) == Some(&fingerprint)
    }

    /// Requests travel in parallel, so the end of a partial file may have holes.
    /// Copying the last window again is cheap and removes any doubt.
    fn safe_offset(&self, length: u64, size: u64) -> u64 {
        let window = u64::from(self.settings.request_bytes)
            .saturating_mul(self.settings.requests_in_flight as u64)
            .saturating_add(self.settings.buffer_bytes as u64);
        length.min(size).saturating_sub(window)
    }

    async fn pump(
        &self,
        reader: &mut (impl AsyncRead + Unpin),
        writer: &mut (impl AsyncWrite + Unpin),
        offset: u64,
        size: u64,
    ) -> std::result::Result<(), Failure> {
        self.progress.fetch_add(offset, Ordering::Relaxed);
        let mut buffer = vec![0; self.settings.buffer_bytes];
        let mut copied = offset;
        loop {
            let count = reader.read(&mut buffer).await.map_err(Failure::Read)?;
            if count == 0 {
                break;
            }
            writer
                .write_all(&buffer[..count])
                .await
                .map_err(Failure::Write)?;
            copied += count as u64;
            self.progress.fetch_add(count as u64, Ordering::Relaxed);
        }
        writer.flush().await.map_err(Failure::Write)?;
        if copied == size {
            Ok(())
        } else {
            Err(Failure::Changed)
        }
    }
}

enum Failure {
    Read(std::io::Error),
    Write(std::io::Error),
    /// The source grew or shrank while it was being copied.
    Changed,
}

impl Failure {
    fn describe(self, source: &str, target: &str) -> Error {
        match self {
            Self::Read(error) => describe(&error, source),
            Self::Write(error) => describe(&error, target),
            Self::Changed => Error::Io(format!("{source}: the file changed while being copied")),
        }
    }
}

/// Converts an I/O error that may be wrapping an SFTP one.
fn describe(error: &std::io::Error, path: &str) -> Error {
    if error.kind() == std::io::ErrorKind::TimedOut {
        return Error::Timeout;
    }
    let sftp = error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<russh_sftp::client::error::Error>());
    match sftp {
        Some(inner) => Error::from_sftp(inner.clone(), path),
        None => Error::from_io(error, Path::new(path)),
    }
}
