//! Deciding which files a transfer is made of.

use std::path::{Path, PathBuf};

use futures::{StreamExt, TryStreamExt, stream};
use russh_sftp::client::fs::Metadata;

use super::{Direction, Request};
use crate::{Error, Result, fingerprint::Fingerprint, paths, remote::RemoteFs};

/// Remote folders listed at the same time.
const PARALLEL_LISTINGS: usize = 16;

/// Everything a transfer has to do.
#[derive(Debug, Default)]
pub(crate) struct Plan {
    /// Destination directories, parents first.
    pub(crate) directories: Vec<String>,
    pub(crate) files: Vec<PlannedFile>,
    pub(super) bytes: u64,
    pub(super) skipped: usize,
}

#[derive(Debug)]
pub(crate) struct PlannedFile {
    pub(crate) source: String,
    pub(crate) target: String,
    pub(crate) version: Fingerprint,
}

/// Name of the item being copied.
pub(super) fn source_name(request: &Request) -> Result<String> {
    let name = match request.direction {
        Direction::Upload => Path::new(&request.source)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned()),
        Direction::Download => paths::remote_name(&request.source).map(str::to_owned),
    };
    name.ok_or_else(|| Error::InvalidName(request.source.clone()))
}

pub(super) async fn build(remote: &RemoteFs, request: &Request, name: &str) -> Result<Plan> {
    match request.direction {
        Direction::Upload => {
            paths::check_remote_name(name)?;
            let target = paths::join_remote(&request.destination, name);
            let source = PathBuf::from(&request.source);
            tokio::task::spawn_blocking(move || plan_upload(source, target))
                .await
                .map_err(|error| Error::Io(error.to_string()))?
        }
        Direction::Download => {
            let target = paths::join_local(Path::new(&request.destination), name)?;
            plan_download(remote, request.source.clone(), target).await
        }
    }
}

fn plan_upload(source: PathBuf, target: String) -> Result<Plan> {
    let mut plan = Plan::default();
    let metadata = source
        .metadata()
        .map_err(|error| Error::from_io(&error, &source))?;
    if !metadata.is_dir() {
        plan.add_file(
            source.display().to_string(),
            target,
            Fingerprint::of_local(&metadata),
        );
        return Ok(plan);
    }
    let mut pending = vec![(source, target)];
    while let Some((source, target)) = pending.pop() {
        let failed = |error: std::io::Error| Error::from_io(&error, &source);
        for item in std::fs::read_dir(&source).map_err(failed)? {
            let item = item.map_err(failed)?;
            let name = item.file_name();
            let name = name
                .to_str()
                .ok_or_else(|| Error::InvalidName(name.to_string_lossy().into_owned()))?;
            paths::check_remote_name(name)?;
            let target = paths::join_remote(&target, name);
            let path = item.path();
            let is_link = item.file_type().map_err(failed)?.is_symlink();
            match path.metadata() {
                Ok(metadata) if metadata.is_file() => {
                    plan.add_file(
                        path.display().to_string(),
                        target,
                        Fingerprint::of_local(&metadata),
                    );
                }
                // Following links to directories could loop forever.
                Ok(metadata) if metadata.is_dir() && !is_link => pending.push((path, target)),
                Ok(_) => plan.skipped += 1,
                Err(_) if is_link => plan.skipped += 1,
                Err(error) => return Err(Error::from_io(&error, &path)),
            }
        }
        plan.directories.push(target);
    }
    plan.directories.sort_by_key(|directory| depth(directory));
    Ok(plan)
}

pub(crate) async fn plan_download(
    remote: &RemoteFs,
    source: String,
    target: PathBuf,
) -> Result<Plan> {
    let mut plan = Plan::default();
    let metadata = remote
        .sftp
        .metadata(source.as_str())
        .await
        .map_err(|error| Error::from_sftp(error, &source))?;
    if !metadata.file_type().is_dir() {
        plan.add_file(
            source,
            target.display().to_string(),
            Fingerprint::of_remote(&metadata),
        );
        return Ok(plan);
    }
    // One level at a time: distant servers take long to answer, but can answer
    // many questions at once.
    let mut level = vec![(source, target)];
    while !level.is_empty() {
        let folders: Vec<Folder> = stream::iter(level)
            .map(|(source, target)| list_folder(remote, source, target))
            .buffered(PARALLEL_LISTINGS)
            .try_collect()
            .await?;
        level = Vec::new();
        for folder in folders {
            plan.directories.push(folder.target.display().to_string());
            for (path, target, metadata) in folder.entries {
                match metadata {
                    Some(metadata) if metadata.file_type().is_dir() => level.push((path, target)),
                    Some(metadata) if metadata.file_type().is_file() => plan.add_file(
                        path,
                        target.display().to_string(),
                        Fingerprint::of_remote(&metadata),
                    ),
                    _ => plan.skipped += 1,
                }
            }
        }
    }
    Ok(plan)
}

/// A remote folder, and where each of its entries has to go. Links that cannot
/// be followed have no metadata.
struct Folder {
    target: PathBuf,
    entries: Vec<(String, PathBuf, Option<Metadata>)>,
}

async fn list_folder(remote: &RemoteFs, source: String, target: PathBuf) -> Result<Folder> {
    let items = remote
        .sftp
        .read_dir(source.as_str())
        .await
        .map_err(|error| Error::from_sftp(error, &source))?;
    let mut entries = Vec::new();
    for item in items {
        let name = item.file_name();
        let path = paths::join_remote(&source, &name);
        let target = paths::join_local(&target, &name)?;
        let metadata = if item.file_type().is_symlink() {
            // Broken links, and links to directories that could loop, are left out.
            let followed = remote.sftp.metadata(path.as_str()).await.ok();
            followed.filter(|metadata| metadata.file_type().is_file())
        } else {
            Some(item.metadata())
        };
        entries.push((path, target, metadata));
    }
    Ok(Folder { target, entries })
}

/// How deep a path is, compared with others of the same plan.
pub(super) fn depth(path: &str) -> usize {
    path.matches(['/', '\\']).count()
}

impl Plan {
    fn add_file(&mut self, source: String, target: String, version: Fingerprint) {
        self.bytes += version.size;
        self.files.push(PlannedFile {
            source,
            target,
            version,
        });
    }
}
