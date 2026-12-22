//! Copying one file, with support for picking up where it was left.

use std::{
    collections::HashMap,
    io::SeekFrom,
    path::{Path, PathBuf},
    pin::pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, UNIX_EPOCH},
};

use futures::{
    StreamExt, TryStreamExt,
    future::{join_all, try_join_all},
    stream::{self, FuturesUnordered},
};
use russh_sftp::{
    client::fs::{File as RemoteFile, Metadata},
    protocol::OpenFlags,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncSeekExt, AsyncWrite, AsyncWriteExt},
    sync::Semaphore,
};

use super::{
    Direction, Partial, lock,
    plan::{self, PlannedFile},
    stripes::Stripes,
};
use crate::{Error, Result, fingerprint::Fingerprint, remote::RemoteFs, settings::Transfers};

const ACCESS_BITS: u32 = 0o7777;
/// Directories created at the same time.
const PARALLEL_DIRECTORIES: usize = 16;

pub(super) struct Copier<'a> {
    /// Never empty.
    pub(super) channels: Vec<RemoteFs>,
    pub(super) next_channel: AtomicUsize,
    /// Room for files that fill a channel by themselves. More at the same time
    /// would only wait for each other, until the server seems not to answer.
    pub(super) large_files: Semaphore,
    /// Bytes of the whole transfer.
    pub(super) total: u64,
    /// Whether the destination was created just now, so nothing can be there.
    pub(super) fresh: bool,
    pub(super) settings: &'a Transfers,
    pub(super) direction: Direction,
    pub(super) overwrite: bool,
    pub(super) progress: &'a AtomicU64,
    pub(super) partials: &'a Mutex<HashMap<String, Partial>>,
}

impl Copier<'_> {
    /// Creates the destination directories, merging with existing ones only if
    /// that was allowed. Returns whether all of them are new.
    pub(super) async fn create_directories(&self, directories: &[String]) -> Result<bool> {
        // The first directory contains all others: if it is new, so are they.
        let Some((root, others)) = directories.split_first() else {
            return Ok(false);
        };
        let fresh = self.create_directory(root, false).await?;
        if !fresh && !self.overwrite {
            return Err(Error::AlreadyExists(root.clone()));
        }
        // Each one needs its parent, but not its siblings.
        for level in others.chunk_by(|a, b| plan::depth(a) == plan::depth(b)) {
            stream::iter(level.iter().map(Ok))
                .try_for_each_concurrent(PARALLEL_DIRECTORIES, async |directory| {
                    self.create_directory(directory, fresh).await.map(drop)
                })
                .await?;
        }
        Ok(fresh)
    }

    /// Returns whether the directory did not exist. `fresh` means that this is
    /// already known.
    async fn create_directory(&self, directory: &str, fresh: bool) -> Result<bool> {
        match self.direction {
            Direction::Upload => {
                let sftp = &self.next_channel().sftp;
                if !fresh && let Ok(metadata) = sftp.metadata(directory).await {
                    return if metadata.file_type().is_dir() {
                        Ok(false)
                    } else {
                        Err(Error::AlreadyExists(directory.to_owned()))
                    };
                }
                sftp.create_dir(directory)
                    .await
                    .map_err(|error| Error::from_sftp(error, directory))?;
                Ok(true)
            }
            Direction::Download => match tokio::fs::create_dir(directory).await {
                Ok(()) => Ok(true),
                Err(_) if Path::new(directory).is_dir() => Ok(false),
                Err(error) => Err(Error::from_io(&error, Path::new(directory))),
            },
        }
    }

    /// Takes turns, so that all channels get a similar number of files.
    fn next_channel(&self) -> &RemoteFs {
        let turn = self.next_channel.fetch_add(1, Ordering::Relaxed);
        &self.channels[turn % self.channels.len()]
    }

    /// Copies one file and returns its size.
    pub(super) async fn copy(&self, file: &PlannedFile) -> Result<u64> {
        let _room = if file.version.size > self.settings.window() {
            self.large_files.acquire().await.ok()
        } else {
            None
        };
        let remote = self.next_channel();
        match self.direction {
            Direction::Upload => self.upload(remote, &file.source, &file.target).await,
            Direction::Download => self.download(remote, &file.source, &file.target).await,
        }
    }

    async fn upload(&self, remote: &RemoteFs, source: &str, target: &str) -> Result<u64> {
        let source_path = Path::new(source);
        let read_failed = |error: std::io::Error| Error::from_io(&error, source_path);
        let reader = tokio::fs::File::open(source).await.map_err(read_failed)?;
        let fingerprint = Fingerprint::of_local(&reader.metadata().await.map_err(read_failed)?);

        let existing = if self.fresh {
            None
        } else {
            remote.symlink_metadata(target).await?
        };
        if existing.is_some() && !self.overwrite {
            return Err(Error::AlreadyExists(target.to_owned()));
        }
        // Write through links, instead of replacing the link with a file.
        let (target, existing) = match existing {
            Some(metadata) if metadata.file_type().is_symlink() => {
                let failed = |error| Error::from_sftp(error, target);
                let sftp = &remote.sftp;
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
        let (writer, offset) = match self
            .open_remote_partial(remote, &partial, fingerprint, existing.as_ref())
            .await
        {
            // The file may be writable even though its directory is not.
            Err(Error::PermissionDenied(_)) if existing.is_some() => {
                return self
                    .upload_in_place(remote, reader, &target, fingerprint)
                    .await;
            }
            other => other?,
        };
        let writer = self
            .send(remote, reader, writer, &partial, offset, fingerprint.size)
            .await
            .map_err(|failure| failure.describe(source, &partial))?;
        self.apply_attributes(&writer, fingerprint, existing.as_ref())
            .await;
        writer
            .close()
            .await
            .map_err(|error| describe(&error, &partial))?;

        self.replace_remote(remote, &partial, &target, existing.is_some())
            .await?;
        lock(self.partials).remove(&partial);
        Ok(fingerprint.size)
    }

    async fn open_remote_partial(
        &self,
        remote: &RemoteFs,
        partial: &str,
        fingerprint: Fingerprint,
        existing: Option<&Metadata>,
    ) -> Result<(RemoteFile, u64)> {
        let failed = |error| Error::from_sftp(error, partial);
        let confirmed = lock(self.partials)
            .get(partial)
            .filter(|known| known.source == fingerprint)
            .and_then(|known| known.stripes.as_ref())
            .map(|stripes| stripes.confirmed());
        if let Some(confirmed) = confirmed
            && let Some(metadata) = remote.symlink_metadata(partial).await?
        {
            let file = remote
                .sftp
                .open_with_flags(partial, OpenFlags::WRITE)
                .await
                .map_err(failed)?;
            return Ok((file, confirmed.min(metadata.len())));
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
        let create = || {
            let attributes = attributes.clone();
            remote
                .sftp
                .open_with_flags_and_attributes(partial, flags, attributes)
        };
        let file = match create().await {
            Ok(file) => file,
            // Leftovers are rare, so they are only looked for after failing.
            Err(error) => {
                if !remote.exists(partial).await.unwrap_or(false) {
                    return Err(failed(error));
                }
                remote.delete_file(partial.to_owned()).await?;
                create().await.map_err(failed)?
            }
        };
        lock(self.partials).insert(
            partial.to_owned(),
            Partial {
                source: fingerprint,
                stripes: None,
            },
        );
        Ok((file, 0))
    }

    /// Sends a file through as many channels as its size deserves. Nothing is
    /// certain to be written until the returned file is closed.
    async fn send(
        &self,
        remote: &RemoteFs,
        reader: tokio::fs::File,
        writer: RemoteFile,
        partial: &str,
        offset: u64,
        size: u64,
    ) -> std::result::Result<RemoteFile, Failure> {
        self.progress.fetch_add(offset, Ordering::Relaxed);
        let mut writers = vec![(remote, writer)];
        let others = self
            .channels
            .iter()
            .filter(|channel| !Arc::ptr_eq(&channel.sftp, &remote.sftp))
            .take(self.share_of(size - offset) - 1);
        let opening = others.map(async |channel| {
            let writer = channel.sftp.open_with_flags(partial, OpenFlags::WRITE);
            Some((channel, writer.await.ok()?))
        });
        writers.extend(join_all(opening).await.into_iter().flatten());

        let stripes = Arc::new(Stripes::new(
            offset,
            size,
            self.settings.buffer_bytes as u64,
            self.settings.window(),
            writers.len(),
        ));
        if let Some(known) = lock(self.partials).get_mut(partial) {
            known.stripes = Some(Arc::clone(&stripes));
        }
        let reader = tokio::sync::Mutex::new(reader);
        let sending = writers
            .into_iter()
            .enumerate()
            .map(|(index, (channel, writer))| {
                self.send_stripes(channel, &reader, writer, partial, &stripes, index)
            });
        let mut writers = try_join_all(sending).await?.into_iter();
        let first = writers.next().ok_or(Failure::Changed)?;
        try_join_all(writers.map(RemoteFile::close))
            .await
            .map_err(Failure::Write)?;
        let now = reader
            .into_inner()
            .metadata()
            .await
            .map_err(Failure::Read)?;
        if now.len() == size {
            Ok(first)
        } else {
            Err(Failure::Changed)
        }
    }

    async fn send_stripes(
        &self,
        remote: &RemoteFs,
        reader: &tokio::sync::Mutex<tokio::fs::File>,
        mut writer: RemoteFile,
        partial: &str,
        stripes: &Stripes,
        index: usize,
    ) -> std::result::Result<RemoteFile, Failure> {
        // Several megabytes may be on their way. A server answers in order, so any
        // question sent after a piece tells when that piece arrived.
        let mut arrivals = FuturesUnordered::new();
        let arrived = |length| {
            self.progress.fetch_add(length, Ordering::Relaxed);
        };
        let mut buffer = Vec::new();
        while let Some((start, length)) = stripes.claim(index) {
            buffer.clear();
            {
                // The disk is much faster than any network, so sharing it is fine.
                let mut reader = reader.lock().await;
                reader
                    .seek(SeekFrom::Start(start))
                    .await
                    .map_err(Failure::Read)?;
                (&mut *reader)
                    .take(length)
                    .read_to_end(&mut buffer)
                    .await
                    .map_err(Failure::Read)?;
            }
            if buffer.len() as u64 != length {
                return Err(Failure::Changed);
            }
            writer
                .seek(SeekFrom::Start(start))
                .await
                .map_err(Failure::Write)?;
            {
                let mut write = pin!(writer.write_all(&buffer));
                loop {
                    tokio::select! {
                        biased;
                        written = &mut write => break written.map_err(Failure::Write)?,
                        Some(length) = arrivals.next() => arrived(length),
                    }
                }
            }
            if stripes.is_single() {
                // Not worth the wait.
                arrived(length);
            } else {
                arrivals.push(async move {
                    // Only the moment of the answer matters. Failed writes are
                    // reported by the writer.
                    let _ = remote.sftp.metadata(partial).await;
                    length
                });
            }
        }
        while let Some(length) = arrivals.next().await {
            arrived(length);
        }
        Ok(writer)
    }

    /// How many channels a file gets: its part of the whole transfer, so that
    /// large files do not open more than they can use.
    fn share_of(&self, bytes: u64) -> usize {
        let channels = self.channels.len() as u64;
        let share = bytes.saturating_mul(channels).div_ceil(self.total.max(1));
        // Another channel is of no use before the first one is full.
        let useful = bytes.div_ceil(self.settings.window().max(1));
        usize::try_from(share.min(useful).clamp(1, channels)).unwrap_or(1)
    }

    async fn upload_in_place(
        &self,
        remote: &RemoteFs,
        mut reader: tokio::fs::File,
        target: &str,
        fingerprint: Fingerprint,
    ) -> Result<u64> {
        let mut writer = remote
            .sftp
            .open_with_flags(target, OpenFlags::WRITE | OpenFlags::TRUNCATE)
            .await
            .map_err(|error| Error::from_sftp(error, target))?;
        self.pump(&mut reader, &mut writer, 0, fingerprint.size)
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

    async fn replace_remote(
        &self,
        remote: &RemoteFs,
        partial: &str,
        target: &str,
        exists: bool,
    ) -> Result<()> {
        let sftp = &remote.sftp;
        let failed = |error| Error::from_sftp(error, target);
        if sftp.posix_rename(partial, target).await.map_err(failed)? {
            return Ok(());
        }
        // Plain SFTP cannot rename over an existing file.
        if exists {
            remote.delete_file(target.to_owned()).await?;
        }
        sftp.rename(partial, target).await.map_err(failed)
    }

    async fn download(&self, remote: &RemoteFs, source: &str, target: &str) -> Result<u64> {
        let failed = |error| Error::from_sftp(error, source);
        let sftp = &remote.sftp;
        let (mut reader, metadata) =
            tokio::try_join!(sftp.open(source), sftp.metadata(source)).map_err(failed)?;
        let fingerprint = Fingerprint::of_remote(&metadata);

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
        // Asking for more, only to learn that it is the end, takes as long as
        // reading a small file.
        let mut reader = reader.take(fingerprint.size - offset);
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
        lock(self.partials).insert(
            partial.to_owned(),
            Partial {
                source: fingerprint,
                stripes: None,
            },
        );
        Ok((file, 0))
    }

    /// Only partial files of this very job and source version can be continued.
    fn can_resume(&self, partial: &str, fingerprint: Fingerprint) -> bool {
        lock(self.partials)
            .get(partial)
            .is_some_and(|known| known.source == fingerprint)
    }

    /// Requests travel in parallel, so the end of a partial file may have holes.
    /// Copying the last window again is cheap and removes any doubt.
    fn safe_offset(&self, length: u64, size: u64) -> u64 {
        let window = self
            .settings
            .window()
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
        let needed = usize::try_from(size - offset).unwrap_or(usize::MAX);
        let mut buffer = vec![0; self.settings.buffer_bytes.min(needed).max(1)];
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
