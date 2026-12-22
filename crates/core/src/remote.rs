//! Files on the server, over SFTP.

use std::sync::Arc;

use futures::{StreamExt, TryStreamExt, future::join_all, stream};
use russh_sftp::{
    client::{Config, SftpSession, fs::Metadata},
    protocol::StatusCode,
};
use tokio::sync::OnceCell;

use crate::{
    Error, Result,
    entry::{self, Entry, Kind, Listing},
    paths,
    settings::Transfers,
    ssh::Connection,
};

/// Links resolved at the same time while listing a directory.
const PARALLEL_LOOKUPS: usize = 16;

const PERMISSION_BITS: u32 = 0o7777;
const SUBSYSTEM: &str = "sftp";

/// An SFTP channel. Cloning it is cheap and shares the channel.
#[derive(Clone)]
pub struct RemoteFs {
    pub(crate) sftp: Arc<SftpSession>,
    // Dropping the connection would close the channel.
    connection: Arc<Connection>,
    settings: Arc<Transfers>,
    /// More channels like this one, opened the first time they are needed.
    others: Arc<OnceCell<Vec<Arc<SftpSession>>>>,
}

async fn open_channel(connection: &Connection, settings: &Transfers) -> Result<SftpSession> {
    let channel = connection.channel_open_session().await?;
    channel.request_subsystem(true, SUBSYSTEM).await?;
    let config = Config {
        max_concurrent_reads: settings.requests_in_flight,
        max_concurrent_writes: settings.requests_in_flight,
        max_write_packet_len: settings.request_bytes,
        request_timeout_secs: settings.request_timeout_secs,
        ..Config::default()
    };
    let sftp = SftpSession::new_with_config(channel.into_stream(), config)
        .await
        .map_err(|error| Error::from_sftp(error, SUBSYSTEM))?;
    Ok(sftp)
}

impl RemoteFs {
    pub(crate) async fn open(connection: Arc<Connection>, settings: &Transfers) -> Result<Self> {
        Ok(Self {
            sftp: Arc::new(open_channel(&connection, settings).await?),
            connection,
            settings: Arc::new(settings.clone()),
            others: Arc::default(),
        })
    }

    /// Returns this channel and the others that share the work with it.
    pub(crate) async fn channels(&self) -> Vec<Self> {
        let others = self.others.get_or_init(|| async {
            let opening =
                (1..self.settings.channels).map(|_| open_channel(&self.connection, &self.settings));
            join_all(opening)
                .await
                .into_iter()
                // Servers limit how many there may be. Fewer are only slower.
                .filter_map(|channel| {
                    channel
                        .inspect_err(|error| tracing::debug!(%error, "one channel less"))
                        .ok()
                })
                .map(Arc::new)
                .collect()
        });
        let others = others.await;
        // They share one connection, so an answer may have to wait for the others.
        let patience = self.settings.request_timeout_secs * (others.len() as u64 + 1);
        for sftp in std::iter::once(&self.sftp).chain(others) {
            sftp.set_timeout(patience);
        }
        let others = others.iter().map(|sftp| Self {
            sftp: Arc::clone(sftp),
            ..self.clone()
        });
        std::iter::once(self.clone()).chain(others).collect()
    }

    /// Lists a directory. An empty path means the home directory.
    pub async fn list(&self, path: &str) -> Result<Listing> {
        let requested = if path.is_empty() { "." } else { path };
        let failed = |error| Error::from_sftp(error, requested);
        let directory = self.sftp.canonicalize(requested).await.map_err(failed)?;
        let (items, volume) = tokio::join!(
            self.sftp.read_dir(directory.as_str()),
            self.sftp.fs_info(directory.as_str()),
        );
        let mut entries: Vec<Entry> = stream::iter(items.map_err(failed)?)
            .map(|item| self.describe(&directory, item.file_name(), item.metadata()))
            .buffer_unordered(PARALLEL_LOOKUPS)
            .collect()
            .await;
        entry::sort(&mut entries);
        Ok(Listing {
            parent: paths::remote_parent(&directory),
            entries,
            free_bytes: volume
                .ok()
                .flatten()
                .map(|v| v.blocks_avail.saturating_mul(v.fragment_size)),
            path: directory,
        })
    }

    async fn describe(&self, directory: &str, name: String, own: Metadata) -> Entry {
        let link = own.file_type().is_symlink();
        let target = if link {
            self.sftp
                .metadata(paths::join_remote(directory, &name))
                .await
                .ok()
        } else {
            None
        };
        let metadata = target.as_ref().unwrap_or(&own);
        let kind = match metadata.file_type() {
            kind if kind.is_dir() => Kind::Directory,
            kind if kind.is_file() => Kind::File,
            _ => Kind::Other,
        };
        Entry {
            hidden: name.starts_with('.'),
            name,
            kind,
            link,
            size: metadata.size.filter(|_| kind == Kind::File).unwrap_or(0),
            modified: metadata.mtime.map(u64::from),
            mode: metadata.permissions.map(|mode| mode & PERMISSION_BITS),
        }
    }

    /// Creates a directory.
    pub async fn create_directory(&self, directory: &str, name: &str) -> Result<()> {
        paths::check_remote_name(name)?;
        let path = paths::join_remote(directory, name);
        if self.exists(&path).await? {
            return Err(Error::AlreadyExists(path));
        }
        self.sftp
            .create_dir(path.as_str())
            .await
            .map_err(|error| Error::from_sftp(error, &path))
    }

    /// Renames an entry inside its directory, without replacing another one.
    pub async fn rename(&self, directory: &str, from: &str, to: &str) -> Result<()> {
        paths::check_remote_name(from)?;
        paths::check_remote_name(to)?;
        let source = paths::join_remote(directory, from);
        let target = paths::join_remote(directory, to);
        if self.exists(&target).await? {
            return Err(Error::AlreadyExists(target));
        }
        self.sftp
            .rename(source.as_str(), target.as_str())
            .await
            .map_err(|error| Error::from_sftp(error, &source))
    }

    /// Deletes entries permanently, including the contents of directories.
    pub async fn delete(&self, directory: &str, names: &[String]) -> Result<()> {
        for name in names {
            paths::check_remote_name(name)?;
        }
        for name in names {
            self.delete_tree(paths::join_remote(directory, name))
                .await?;
        }
        Ok(())
    }

    /// Links are removed, never followed: their target may be anywhere.
    async fn delete_tree(&self, root: String) -> Result<()> {
        let metadata = self
            .sftp
            .symlink_metadata(root.as_str())
            .await
            .map_err(|error| Error::from_sftp(error, &root))?;
        if !metadata.file_type().is_dir() {
            return self.delete_file(root).await;
        }
        let mut pending = vec![root];
        let mut directories = Vec::new();
        while let Some(directory) = pending.pop() {
            let items = self
                .sftp
                .read_dir(directory.as_str())
                .await
                .map_err(|error| Error::from_sftp(error, &directory))?;
            let mut files = Vec::new();
            for item in items {
                let name = item.file_name();
                paths::check_remote_name(&name)?;
                let path = paths::join_remote(&directory, &name);
                if item.file_type().is_dir() {
                    pending.push(path);
                } else {
                    files.push(path);
                }
            }
            stream::iter(files.into_iter().map(Ok))
                .try_for_each_concurrent(PARALLEL_LOOKUPS, |path| self.delete_file(path))
                .await?;
            directories.push(directory);
        }
        // Parents were visited before their children.
        for directory in directories.iter().rev() {
            self.sftp
                .remove_dir(directory.as_str())
                .await
                .map_err(|error| Error::from_sftp(error, directory))?;
        }
        Ok(())
    }

    pub(crate) async fn delete_file(&self, path: String) -> Result<()> {
        self.sftp
            .remove_file(path.as_str())
            .await
            .map_err(|error| Error::from_sftp(error, &path))
    }

    /// Whether something, even a broken link, has this path.
    pub(crate) async fn exists(&self, path: &str) -> Result<bool> {
        Ok(self.symlink_metadata(path).await?.is_some())
    }

    pub(crate) async fn symlink_metadata(&self, path: &str) -> Result<Option<Metadata>> {
        use russh_sftp::client::error::Error as Sftp;
        match self.sftp.symlink_metadata(path).await {
            Ok(metadata) => Ok(Some(metadata)),
            Err(Sftp::Status(status)) if status.status_code == StatusCode::NoSuchFile => Ok(None),
            Err(error) => Err(Error::from_sftp(error, path)),
        }
    }
}
