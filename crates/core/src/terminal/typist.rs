//! Commands typed in a terminal, as if the user had written them.

use std::{
    fmt::Write,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

use base64::{Engine, prelude::BASE64_STANDARD};
use tokio::sync::{MutexGuard, mpsc};
use uuid::Uuid;

use super::{Input, account::Account};
use crate::{
    Error, Result,
    exec::{Capture, Limits, Output},
};

/// Longest command. A line much longer would take a shell too long to read.
const MAX_COMMAND_BYTES: usize = 32 * 1024;
/// How much of the command is shown in the terminal.
const SHOWN_CHARACTERS: usize = 2_000;
/// A shell that is waiting for commands starts them at once.
const START_TIMEOUT: Duration = Duration::from_secs(10);
/// Go to the end of the line and erase it, in case something was half-written.
const ERASE_LINE: &[u8] = b"\x05\x15";
const INTERRUPT: &[u8] = b"\x03";

/// Receives a copy of what the terminal prints.
pub(super) type Tap = Arc<Mutex<Option<mpsc::UnboundedSender<Vec<u8>>>>>;

pub(super) fn set_tap(tap: &Tap, listener: Option<mpsc::UnboundedSender<Vec<u8>>>) {
    *tap.lock().unwrap_or_else(PoisonError::into_inner) = listener;
}

pub(super) fn feed_tap(tap: &Tap, data: &[u8]) {
    if let Some(listener) = &*tap.lock().unwrap_or_else(PoisonError::into_inner) {
        // It may have just stopped listening.
        let _ = listener.send(data.to_vec());
    }
}

/// Types commands in a terminal, one at a time.
#[derive(Debug, Clone)]
pub struct Typist {
    pub(super) input: mpsc::UnboundedSender<Input>,
    pub(super) tap: Tap,
    pub(super) turn: Arc<tokio::sync::Mutex<()>>,
}

/// The right to type, until it is dropped.
pub(crate) struct Turn<'a> {
    typist: &'a Typist,
    _turn: MutexGuard<'a, ()>,
}

impl Typist {
    pub(crate) async fn turn(&self) -> Turn<'_> {
        Turn {
            typist: self,
            _turn: self.turn.lock().await,
        }
    }

    fn write(&self, data: Vec<u8>) -> Result<()> {
        self.input
            .send(Input::Data(data))
            .map_err(|_| Error::Disconnected)
    }
}

impl Turn<'_> {
    /// Runs a command, but only as `account`. Dropping the future interrupts it.
    ///
    /// A terminal has a single output, so errors come mixed with the rest.
    pub(crate) async fn run(
        &self,
        account: &Account,
        command: &str,
        limits: Limits,
    ) -> Result<Output> {
        if command.len() > MAX_COMMAND_BYTES {
            return Err(Error::InvalidInput(format!(
                "a command for the terminal can have {MAX_COMMAND_BYTES} bytes at most"
            )));
        }
        let mark = Uuid::new_v4().simple().to_string();
        let (listener, mut heard) = mpsc::unbounded_channel();
        set_tap(&self.typist.tap, Some(listener));
        let mut running = Running {
            typist: self.typist,
            armed: true,
        };
        let mut line = ERASE_LINE.to_vec();
        line.extend(type_line(&script(&mark, account, command)).into_bytes());
        self.typist.write(line)?;

        let mut scanner = Scanner::new(&mark, limits.max_output_bytes);
        tokio::time::timeout(START_TIMEOUT, async {
            while !scanner.started && scanner.status.is_none() {
                scanner.push(&heard.recv().await.ok_or(Error::Disconnected)?);
            }
            Ok::<_, Error>(())
        })
        .await
        .map_err(|_| Error::TerminalBusy)??;
        let status = tokio::time::timeout(limits.timeout, async {
            loop {
                if let Some(status) = scanner.status {
                    return Ok::<_, Error>(status);
                }
                scanner.push(&heard.recv().await.ok_or(Error::Disconnected)?);
            }
        })
        .await
        .map_err(|_| Error::Timeout)??;
        running.armed = false;
        if !scanner.started {
            return Err(Error::TerminalBusy);
        }
        Ok(scanner.into_output(status))
    }
}

/// Stops listening, and interrupts a command that did not finish.
struct Running<'a> {
    typist: &'a Typist,
    armed: bool,
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        set_tap(&self.typist.tap, None);
        if self.armed {
            // Fails only if the terminal is already gone.
            let _ = self.typist.write(INTERRUPT.to_vec());
        }
    }
}

/// The line to type. It has nothing that a shell could expand or complete, and
/// does nothing if its end is lost.
fn type_line(script: &str) -> String {
    // Many shells keep lines that start with a space out of their history.
    format!(" echo {}|base64 -d|sh\r", BASE64_STANDARD.encode(script))
}

/// Runs the command between two marks that terminals do not show.
fn script(mark: &str, account: &Account, command: &str) -> String {
    let mark = |value: &str| format!("printf '\\033]{MARK_CODE};{mark};%s\\007' {value}");
    let mut shown = String::new();
    for character in command.chars().take(SHOWN_CHARACTERS) {
        // Nothing in it may move the cursor or change colors.
        if character.is_control() && character != '\n' {
            shown.push('\u{fffd}');
        } else {
            shown.push(character);
        }
    }
    let mut script = String::new();
    // Writing to a string cannot fail.
    let _ = write!(
        script,
        // Interrupting it with the keyboard has to be noticed too.
        "trap '{interrupted}; exit 130' INT\n\
         if [ \"$(id -u)\" != {uid} ]; then {changed}; exit; fi\n\
         printf '\\033[2m%s\\033[0m\\n' {shown}\n\
         {start}\n\
         cd\n\
         {{ \"${{SHELL:-sh}}\" -c {command} </dev/null 2>&1; {end}; }} | cat\n",
        interrupted = mark("130").replace('\'', "'\\''"),
        uid = account.uid,
        changed = mark("1"),
        shown = quote(&shown),
        start = mark(START),
        command = quote(command),
        end = mark("\"$?\""),
    );
    script
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// An operating system command that no terminal uses.
const MARK_CODE: u32 = 7717;
const START: &str = "start";
const MARK_END: u8 = 0x07;

/// Finds the marks, and keeps what is between them.
struct Scanner {
    mark: Vec<u8>,
    buffer: Vec<u8>,
    started: bool,
    /// Exit status, once the command ends.
    status: Option<u32>,
    output: Capture,
}

impl Scanner {
    fn new(mark: &str, limit: usize) -> Self {
        Self {
            mark: format!("\x1b]{MARK_CODE};{mark};").into_bytes(),
            buffer: Vec::new(),
            started: false,
            status: None,
            output: Capture::new(limit),
        }
    }

    fn push(&mut self, data: &[u8]) {
        self.buffer.extend_from_slice(data);
        while self.status.is_none() {
            let found = self
                .buffer
                .windows(self.mark.len())
                .position(|window| window == self.mark);
            let Some(position) = found else {
                // The end may be the beginning of a mark.
                let sure = self.buffer.len().saturating_sub(self.mark.len() - 1);
                self.keep(sure);
                return;
            };
            self.keep(position);
            let value = &self.buffer[self.mark.len()..];
            let length = value.iter().position(|byte| *byte == MARK_END);
            let Some(length) = length else {
                return;
            };
            let value = String::from_utf8_lossy(&value[..length]).into_owned();
            self.buffer.drain(..=self.mark.len() + length);
            if value == START {
                self.started = true;
            } else {
                self.status = Some(value.parse().unwrap_or(1));
            }
        }
    }

    fn keep(&mut self, count: usize) {
        let bytes = self.buffer.drain(..count);
        if self.started {
            self.output.push(bytes.as_slice());
        }
    }

    fn into_output(self, status: u32) -> Output {
        Output {
            exit_status: Some(status),
            truncated: self.output.truncated,
            // Terminals end lines in their own way.
            stdout: self.output.into_text().replace("\r\n", "\n"),
            stderr: String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scan(chunks: &[&str]) -> (Option<u32>, Output) {
        let mut scanner = Scanner::new("m", 100);
        for chunk in chunks {
            scanner.push(chunk.as_bytes());
        }
        (scanner.status, scanner.into_output(0))
    }

    #[test]
    fn scanner_should_keep_only_what_is_between_the_marks() {
        let (status, output) =
            scan(&["$ echo\r\n\x1b]7717;m;start\x07a\r\nb\r\n\x1b]7717;m;3\x07$ "]);
        assert_eq!(status, Some(3));
        assert_eq!(output.stdout, "a\nb\n");
    }

    #[test]
    fn scanner_should_find_marks_that_arrive_in_pieces() {
        let text = "x\x1b]7717;m;start\x07ab\x1b]0;title\x07\x1b]7717;m;0\x07";
        let pieces: Vec<_> = text.split_inclusive(|_: char| true).collect();
        let (status, output) = scan(&pieces);
        assert_eq!(status, Some(0));
        assert_eq!(output.stdout, "ab\x1b]0;title\x07");
    }

    #[test]
    fn scanner_should_ignore_marks_of_others() {
        let (status, _) = scan(&["\x1b]7717;m;start\x07\x1b]7717;other;0\x07"]);
        assert_eq!(status, None);
    }

    #[test]
    fn typed_line_should_have_nothing_to_expand() {
        let line = type_line("echo '!!' $HOME \t\n");
        let plain = |c: char| c.is_ascii_alphanumeric() || " +/=|-".contains(c);
        assert!(line.trim_end_matches('\r').chars().all(plain), "{line}");
    }

    #[test]
    fn quote_should_survive_quotes() {
        assert_eq!(quote("it's"), r"'it'\''s'");
    }
}
