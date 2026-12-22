//! A session: one server, one shell connection and one file connection.

use std::sync::Arc;

use futures::{
    FutureExt,
    future::{BoxFuture, Shared},
};
use russh::Disconnect;

use crate::{
    Error, Result, exec,
    profile::Profile,
    remote::RemoteFs,
    secret::Secret,
    settings::Settings,
    ssh::{self, Connection},
    terminal::{Event, Size, Terminal},
};

/// The two SFTP channels of a session.
#[derive(Clone)]
pub struct Files {
    /// Used to browse, so that listings stay quick during transfers.
    pub browse: RemoteFs,
    /// Used by the transfer queue.
    pub transfer: RemoteFs,
}

/// An authenticated session with a server.
///
/// Files travel over their own connection: a large transfer never delays the
/// keystrokes of the terminal.
pub struct Session {
    shell: Connection,
    files: Shared<BoxFuture<'static, Result<Files>>>,
    settings: Settings,
}

impl Session {
    /// Connects to a server.
    ///
    /// The file connection is opened in the background, only after the first one
    /// proved that the server and the credentials are good.
    pub async fn connect(
        profile: Profile,
        secret: Option<Secret>,
        settings: Settings,
    ) -> Result<Self> {
        let shell = ssh::connect(&profile, secret.as_ref(), &settings.connection).await?;
        let task = tokio::spawn({
            let settings = settings.clone();
            async move { open_files(&profile, secret.as_ref(), &settings).await }
        });
        let files = async move { task.await.unwrap_or(Err(Error::Disconnected)) }
            .boxed()
            .shared();
        Ok(Self {
            shell,
            files,
            settings,
        })
    }

    /// Starts a shell. `on_event` runs on the network task and must not block.
    pub async fn open_terminal(
        &self,
        size: Size,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Result<Terminal> {
        Terminal::open(&self.shell, size, &self.settings.terminal, on_event).await
    }

    /// Runs a single command. Dropping the future stops it.
    pub async fn run(&self, command: &str, limits: exec::Limits) -> Result<exec::Output> {
        exec::run(&self.shell, command, limits).await
    }

    /// Returns the file channels, waiting for them if they are not ready.
    pub async fn files(&self) -> Result<Files> {
        self.files.clone().await
    }

    /// Says goodbye to the server.
    pub async fn close(&self) {
        // Nothing useful can be done if the connection is already lost.
        let _ = self
            .shell
            .disconnect(Disconnect::ByApplication, "", "")
            .await;
    }
}

async fn open_files(
    profile: &Profile,
    secret: Option<&Secret>,
    settings: &Settings,
) -> Result<Files> {
    let connection = Arc::new(ssh::connect(profile, secret, &settings.connection).await?);
    let (browse, transfer) = tokio::try_join!(
        RemoteFs::open(Arc::clone(&connection), &settings.transfers),
        RemoteFs::open(connection, &settings.transfers),
    )?;
    Ok(Files { browse, transfer })
}
