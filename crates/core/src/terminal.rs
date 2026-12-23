//! Interactive shells.

pub mod account;
mod typist;

use std::sync::Arc;

use russh::{ChannelMsg, ChannelReadHalf, ChannelWriteHalf, client::Msg};
use tokio::sync::{Semaphore, mpsc};
use tokio_util::sync::CancellationToken;

pub use typist::Typist;
use typist::{Tap, feed_tap, set_tap};

use crate::{Error, Result, settings::Terminal as TerminalSettings, ssh::Connection};

/// Size of a terminal in character cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// Columns.
    pub columns: u32,
    /// Rows.
    pub rows: u32,
}

/// What a shell reports to its owner.
#[derive(Debug)]
pub enum Event {
    /// Bytes to feed to the terminal emulator.
    Output(Vec<u8>),
    /// The shell ended. Nothing follows.
    Closed {
        /// Exit status, unless the connection was lost.
        status: Option<u32>,
    },
}

#[derive(Debug)]
enum Input {
    Data(Vec<u8>),
    Resize(Size),
}

/// A running shell. Dropping it closes the shell.
#[derive(Debug)]
pub struct Terminal {
    input: mpsc::UnboundedSender<Input>,
    credit: Arc<Semaphore>,
    closed: CancellationToken,
    tap: Tap,
    turn: Arc<tokio::sync::Mutex<()>>,
}

impl Terminal {
    pub(crate) async fn open(
        connection: &Connection,
        size: Size,
        settings: &TerminalSettings,
        on_event: impl Fn(Event) + Send + 'static,
    ) -> Result<Self> {
        let channel = connection.channel_open_session().await?;
        channel
            .request_pty(
                false,
                &settings.term_type,
                size.columns,
                size.rows,
                0,
                0,
                &[],
            )
            .await?;
        channel.request_shell(false).await?;

        let (reader, writer) = channel.split();
        let (input, inputs) = mpsc::unbounded_channel();
        let credit = Arc::new(Semaphore::new(settings.flow_control_bytes as usize));
        let closed = CancellationToken::new();
        let tap = Tap::default();

        // Reading and writing are independent so that Ctrl+C still gets through
        // while a flood of output is waiting to be drawn.
        tokio::spawn(write_input(writer, inputs, closed.clone()));
        tokio::spawn(read_output(
            reader,
            Arc::clone(&credit),
            closed.clone(),
            Arc::clone(&tap),
            on_event,
        ));
        Ok(Self {
            input,
            credit,
            closed,
            tap,
            turn: Arc::default(),
        })
    }

    /// Sends keystrokes to the shell.
    pub fn write(&self, data: Vec<u8>) -> Result<()> {
        self.send(Input::Data(data))
    }

    /// Returns something that can type commands and read what they print.
    #[must_use]
    pub fn typist(&self) -> Typist {
        Typist {
            input: self.input.clone(),
            tap: Arc::clone(&self.tap),
            turn: Arc::clone(&self.turn),
        }
    }

    /// Tells the shell that the terminal changed its size.
    pub fn resize(&self, size: Size) -> Result<()> {
        self.send(Input::Resize(size))
    }

    /// Reports that `bytes` of output were drawn, so more can be delivered.
    pub fn acknowledge(&self, bytes: usize) {
        let room = Semaphore::MAX_PERMITS - self.credit.available_permits();
        self.credit.add_permits(bytes.min(room));
    }

    fn send(&self, input: Input) -> Result<()> {
        self.input.send(input).map_err(|_| Error::Disconnected)
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.closed.cancel();
    }
}

async fn write_input(
    writer: ChannelWriteHalf<Msg>,
    mut inputs: mpsc::UnboundedReceiver<Input>,
    closed: CancellationToken,
) {
    loop {
        let input = tokio::select! {
            () = closed.cancelled() => break,
            input = inputs.recv() => input,
        };
        let sent = match input {
            Some(Input::Data(data)) => writer.data_bytes(data).await,
            Some(Input::Resize(size)) => writer.window_change(size.columns, size.rows, 0, 0).await,
            None => break,
        };
        if sent.is_err() {
            break;
        }
    }
    // Failing to close only means that the connection is already gone.
    let _ = writer.close().await;
}

async fn read_output(
    mut reader: ChannelReadHalf,
    credit: Arc<Semaphore>,
    closed: CancellationToken,
    tap: Tap,
    on_event: impl Fn(Event),
) {
    let mut status = None;
    loop {
        let message = tokio::select! {
            () = closed.cancelled() => break,
            message = reader.wait() => message,
        };
        match message {
            Some(ChannelMsg::Data { data } | ChannelMsg::ExtendedData { data, .. }) => {
                let size = u32::try_from(data.len()).unwrap_or(u32::MAX);
                tokio::select! {
                    () = closed.cancelled() => break,
                    permit = credit.acquire_many(size) => match permit {
                        Ok(permit) => permit.forget(),
                        Err(_) => break,
                    },
                }
                feed_tap(&tap, &data);
                on_event(Event::Output(data.to_vec()));
            }
            Some(ChannelMsg::ExitStatus { exit_status }) => status = Some(exit_status),
            Some(ChannelMsg::Close) | None => break,
            Some(_) => {}
        }
    }
    closed.cancel();
    set_tap(&tap, None);
    on_event(Event::Closed { status });
}
