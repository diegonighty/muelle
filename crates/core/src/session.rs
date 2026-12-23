//! A session: one server, one shell connection and one file connection.

use std::{sync::Arc, time::Duration};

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
    terminal::{
        Event, Size, Terminal, Typist,
        account::{self, Account, Occupant},
    },
};

const PROBE_LIMITS: exec::Limits = exec::Limits {
    timeout: Duration::from_secs(10),
    max_output_bytes: 4 * 1024 * 1024,
};
/// A command that just ended may need a moment to leave the terminal.
const PROBE_ATTEMPTS: usize = 8;
const PROBE_INTERVAL: Duration = Duration::from_millis(250);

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

    /// Finds out who would run something typed in a terminal of this session,
    /// once nobody else is typing in it.
    pub async fn occupant(&self, terminal: &Typist) -> Result<Occupant> {
        let _turn = terminal.turn().await;
        self.probe().await
    }

    /// Types a command in a terminal of this session, as long as `account` is
    /// still the one using it. Dropping the future interrupts the command.
    pub async fn run_typed(
        &self,
        terminal: &Typist,
        account: &Account,
        command: &str,
        limits: exec::Limits,
    ) -> Result<exec::Output> {
        let turn = terminal.turn().await;
        match self.probe().await? {
            Occupant::Other(current) if current == *account => {
                turn.run(account, command, limits).await
            }
            _ => Err(Error::TerminalBusy),
        }
    }

    async fn probe(&self) -> Result<Occupant> {
        let mut attempt = 1;
        loop {
            let output = self.run(account::PROBE, PROBE_LIMITS).await?;
            let occupant = account::occupant(&output.stdout)?;
            if occupant != Occupant::Busy || attempt == PROBE_ATTEMPTS {
                return Ok(occupant);
            }
            attempt += 1;
            tokio::time::sleep(PROBE_INTERVAL).await;
        }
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
