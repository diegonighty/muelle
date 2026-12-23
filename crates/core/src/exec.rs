//! Single commands, run without a terminal.

use std::time::Duration;

use russh::{Channel, ChannelMsg, Sig, client::Msg};
use serde::Serialize;
use tokio_util::sync::CancellationToken;

use crate::{Error, Result, ssh::Connection};

/// Limits of a command.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// How long it may run.
    pub timeout: Duration,
    /// Bytes kept of each output stream.
    pub max_output_bytes: usize,
}

/// What a command produced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Output {
    /// Exit status, unless the command was killed by a signal.
    pub exit_status: Option<u32>,
    /// Standard output, with invalid UTF-8 replaced.
    pub stdout: String,
    /// Standard error, with invalid UTF-8 replaced.
    pub stderr: String,
    /// Whether output beyond the limit was discarded.
    pub truncated: bool,
}

/// Runs a command. Dropping the future stops it.
pub(crate) async fn run(connection: &Connection, command: &str, limits: Limits) -> Result<Output> {
    let channel = connection.channel_open_session().await?;
    channel.exec(true, command).await?;
    let stop = CancellationToken::new();
    // The task outlives a dropped future just long enough to stop the command.
    let _guard = stop.clone().drop_guard();
    tokio::spawn(supervise(channel, limits, stop))
        .await
        .unwrap_or(Err(Error::Disconnected))
}

async fn supervise(
    mut channel: Channel<Msg>,
    limits: Limits,
    stop: CancellationToken,
) -> Result<Output> {
    let result = tokio::select! {
        output = collect(&mut channel, limits.max_output_bytes) => output,
        () = tokio::time::sleep(limits.timeout) => Err(Error::Timeout),
        () = stop.cancelled() => Err(Error::Cancelled),
    };
    if result.is_err() {
        // Not every server supports signals. Closing the channel is what is left.
        let _ = channel.signal(Sig::KILL).await;
    }
    let _ = channel.close().await;
    result
}

async fn collect(channel: &mut Channel<Msg>, limit: usize) -> Result<Output> {
    let mut stdout = Capture::new(limit);
    let mut stderr = Capture::new(limit);
    let mut exit_status = None;
    let mut ended = false;
    while let Some(message) = channel.wait().await {
        match message {
            ChannelMsg::Data { data } => stdout.push(&data),
            ChannelMsg::ExtendedData { data, .. } => stderr.push(&data),
            ChannelMsg::ExitStatus {
                exit_status: status,
            } => {
                exit_status = Some(status);
                ended = true;
            }
            ChannelMsg::ExitSignal { .. } => ended = true,
            ChannelMsg::Failure => return Err(Error::Ssh("the command was refused".to_owned())),
            ChannelMsg::Close => {
                ended = true;
                break;
            }
            _ => {}
        }
    }
    if !ended {
        return Err(Error::Disconnected);
    }
    Ok(Output {
        exit_status,
        truncated: stdout.truncated || stderr.truncated,
        stdout: stdout.into_text(),
        stderr: stderr.into_text(),
    })
}

pub(crate) struct Capture {
    bytes: Vec<u8>,
    limit: usize,
    pub(crate) truncated: bool,
}

impl Capture {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            bytes: Vec::new(),
            limit,
            truncated: false,
        }
    }

    pub(crate) fn push(&mut self, data: &[u8]) {
        let room = self.limit - self.bytes.len();
        self.truncated |= data.len() > room;
        self.bytes.extend_from_slice(&data[..data.len().min(room)]);
    }

    pub(crate) fn into_text(self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capture_should_keep_the_beginning_and_report_the_rest() {
        let mut capture = Capture::new(5);
        capture.push(b"abc");
        capture.push(b"defg");
        assert!(capture.truncated);
        assert_eq!(capture.into_text(), "abcde");
    }

    #[test]
    fn capture_should_not_report_output_that_fits_exactly() {
        let mut capture = Capture::new(3);
        capture.push(b"abc");
        assert!(!capture.truncated);
    }
}
