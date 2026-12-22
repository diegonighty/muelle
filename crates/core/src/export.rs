//! Handing remote files to programs that copy them on their own.

use std::path::{Path, PathBuf};

use tokio::io::{AsyncRead, AsyncSeek};

use crate::{
    Error, Result, fingerprint::Fingerprint, paths, remote::RemoteFs, transfer::plan::plan_download,
};

/// A remote file or directory, and where its copy goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exported {
    /// Relative path of the copy, valid on this computer.
    pub path: PathBuf,
    /// The file to read. Directories have none.
    pub file: Option<ExportedFile>,
}

/// A remote file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportedFile {
    /// Path on the server.
    pub source: String,
    /// Size and date.
    pub version: Fingerprint,
}

impl RemoteFs {
    /// Lists files and whole directories, each directory before its contents.
    ///
    /// Names are checked exactly as in a download, and links to directories are
    /// left out in the same way.
    pub async fn export(&self, sources: &[String]) -> Result<Vec<Exported>> {
        let mut exported = Vec::new();
        for source in sources {
            let name =
                paths::remote_name(source).ok_or_else(|| Error::InvalidName(source.clone()))?;
            let target = paths::join_local(Path::new(""), name)?;
            let plan = plan_download(self, source.clone(), target).await?;
            exported.extend(plan.directories.into_iter().map(|path| Exported {
                path: path.into(),
                file: None,
            }));
            exported.extend(plan.files.into_iter().map(|file| Exported {
                path: file.target.into(),
                file: Some(ExportedFile {
                    source: file.source,
                    version: file.version,
                }),
            }));
        }
        Ok(exported)
    }

    /// Opens a file to read it.
    pub async fn read(
        &self,
        path: &str,
    ) -> Result<impl AsyncRead + AsyncSeek + Send + Unpin + use<>> {
        self.sftp
            .open(path)
            .await
            .map_err(|error| Error::from_sftp(error, path))
    }

    /// Identifies the current version of a file. `None` if it does not exist.
    pub async fn fingerprint(&self, path: &str) -> Result<Option<Fingerprint>> {
        match self.sftp.metadata(path).await {
            Ok(metadata) => Ok(Some(Fingerprint::of_remote(&metadata))),
            Err(error) => match Error::from_sftp(error, path) {
                Error::NotFound(_) => Ok(None),
                error => Err(error),
            },
        }
    }
}
