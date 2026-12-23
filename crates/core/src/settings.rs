//! User settings.
//!
//! Every default lives in `config/defaults.json`. The user's file only needs to
//! contain what differs: it is merged on top of the defaults.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Error, Result, storage};

const DEFAULTS: &str = include_str!("../config/defaults.json");

/// All user settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Settings {
    /// Language and general behavior.
    pub general: General,
    /// Look and arrangement of the window.
    pub appearance: Appearance,
    /// Terminal emulator.
    pub terminal: Terminal,
    /// SSH connections.
    pub connection: Connection,
    /// Transfer queue.
    pub transfers: Transfers,
    /// Remote files opened in a local editor.
    pub editing: Editing,
    /// New versions of the application.
    pub updates: Updates,
    /// Access for AI agents.
    pub agent: Agent,
}

/// New versions of the application.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Updates {
    /// Look for a new version when the application starts.
    pub check_automatically: bool,
}

/// Language and general behavior.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct General {
    /// `auto` or the name of a locale file.
    pub language: String,
    /// Ask before deleting files.
    pub confirm_delete: bool,
    /// List hidden files.
    pub show_hidden: bool,
}

/// Look and arrangement of the window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    /// Name of the color theme.
    pub theme: String,
    /// Which panes are visible: `terminal`, `both` or `files`.
    pub view: String,
    /// `stacked` puts the terminal above the files, `side` next to them.
    pub layout: String,
    /// Share of the window used by the terminal, between 0 and 1.
    pub split_ratio: f64,
    /// Panels of a new connection, as they were last left. Without it, the
    /// three values above decide.
    pub arrangement: Option<Arrangement>,
}

/// How the panels of a connection share the window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Arrangement {
    /// Parts next to each other.
    Split {
        /// `row` or `column`.
        direction: String,
        /// Share of each part.
        sizes: Vec<f64>,
        /// The parts, in order.
        parts: Vec<Arrangement>,
    },
    /// Panels in the same place, of which one is visible.
    Group {
        /// `terminal`, `local` or `remote`.
        panels: Vec<String>,
    },
}

/// Terminal emulator.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Terminal {
    /// Value of `TERM` on the server.
    pub term_type: String,
    /// CSS font family.
    pub font_family: String,
    /// Font size in pixels.
    pub font_size: f64,
    /// Line height relative to the font size.
    pub line_height: f64,
    /// Lines kept in the scrollback buffer.
    pub scrollback: u32,
    /// Whether the cursor blinks.
    pub cursor_blink: bool,
    /// Output bytes that may be waiting to be drawn before reading pauses.
    pub flow_control_bytes: u32,
}

/// SSH connections.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Connection {
    /// Port suggested for new connections.
    pub default_port: u16,
    /// Seconds to wait for a connection to be ready.
    pub connect_timeout_secs: u64,
    /// Seconds of silence before a keepalive is sent. Zero disables it.
    pub keepalive_interval_secs: u64,
    /// Unanswered keepalives before the connection is considered lost.
    pub keepalive_max: usize,
    /// SSH channel window. Larger windows are faster on distant servers.
    pub window_bytes: u32,
    /// File holding trusted server keys, in OpenSSH format.
    pub known_hosts_path: String,
    /// Socket or named pipe of the SSH agent, if not the system default.
    pub agent_path: Option<String>,
}

/// Transfer queue.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transfers {
    /// Queue items running at the same time.
    pub parallel_jobs: usize,
    /// SFTP channels that share the work. Each one can only have so much data on
    /// its way, so several are faster on distant servers.
    pub channels: usize,
    /// Files of a folder transferred at the same time by each channel.
    pub files_per_channel: usize,
    /// SFTP requests sent without waiting for an answer, per file.
    pub requests_in_flight: usize,
    /// Size of each SFTP request.
    pub request_bytes: u32,
    /// Seconds to wait for each SFTP answer.
    pub request_timeout_secs: u64,
    /// Size of the copy buffer.
    pub buffer_bytes: usize,
    /// Milliseconds between progress updates.
    pub progress_interval_ms: u64,
    /// Suffix of files that are still being transferred.
    pub partial_suffix: String,
    /// Keep the modification time of the source.
    pub preserve_times: bool,
}

/// Remote files opened in a local editor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Editing {
    /// Program to use. If there is none, one of the system.
    pub editor: Option<String>,
    /// Editors to look for, in order.
    pub system_editors: SystemEditors,
    /// Milliseconds between checks for saved changes.
    pub watch_interval_ms: u64,
    /// Largest file that can be opened.
    pub max_file_bytes: u64,
}

/// Text editors of each system, as a program followed by its arguments.
///
/// They are always text editors, and never the program associated with the
/// file: that one could run a file instead of showing it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SystemEditors {
    /// Editors for Windows.
    pub windows: Vec<Vec<String>>,
    /// Editors for macOS.
    pub macos: Vec<Vec<String>>,
    /// Editors for Linux and everything else.
    pub linux: Vec<Vec<String>>,
}

/// Access for AI agents, over the Model Context Protocol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Agent {
    /// Accept agents at all. Each server has to allow them too.
    pub enabled: bool,
    /// Seconds to wait for the user before taking silence as a no.
    pub approval_timeout_secs: u64,
    /// Seconds a command may run, unless the agent asks for another limit.
    pub command_timeout_secs: u64,
    /// Longest limit an agent may ask for, in seconds.
    pub max_command_timeout_secs: u64,
    /// Bytes of output returned to the agent, for each stream.
    pub max_output_bytes: usize,
}

impl Transfers {
    /// Bytes a channel sends without waiting for an answer.
    #[must_use]
    pub fn window(&self) -> u64 {
        u64::from(self.request_bytes).saturating_mul(self.requests_in_flight as u64)
    }
}

impl Settings {
    /// Returns the built-in defaults.
    pub fn defaults() -> Result<Self> {
        Self::from_overrides(&Value::Null)
    }

    fn from_overrides(overrides: &Value) -> Result<Self> {
        let invalid = |error: serde_json::Error| Error::InvalidInput(error.to_string());
        let mut merged: Value = serde_json::from_str(DEFAULTS).map_err(invalid)?;
        merge(&mut merged, overrides);
        let settings: Self = serde_json::from_value(merged).map_err(invalid)?;
        settings.validate()?;
        Ok(settings)
    }

    /// Rejects values that would break the application.
    pub fn validate(&self) -> Result<()> {
        let suffix = &self.transfers.partial_suffix;
        let rules = [
            (
                (0.1..=0.9).contains(&self.appearance.split_ratio),
                "appearance.splitRatio",
            ),
            (
                (6.0..=72.0).contains(&self.terminal.font_size),
                "terminal.fontSize",
            ),
            (
                (0.8..=3.0).contains(&self.terminal.line_height),
                "terminal.lineHeight",
            ),
            (self.terminal.scrollback <= 1_000_000, "terminal.scrollback"),
            (
                self.terminal.flow_control_bytes >= 65_536,
                "terminal.flowControlBytes",
            ),
            (self.connection.default_port > 0, "connection.defaultPort"),
            (
                (1..=600).contains(&self.connection.connect_timeout_secs),
                "connection.connectTimeoutSecs",
            ),
            (
                self.connection.window_bytes >= 65_536,
                "connection.windowBytes",
            ),
            (
                (1..=16).contains(&self.transfers.parallel_jobs),
                "transfers.parallelJobs",
            ),
            (
                (1..=32).contains(&self.transfers.channels),
                "transfers.channels",
            ),
            (
                (1..=32).contains(&self.transfers.files_per_channel),
                "transfers.filesPerChannel",
            ),
            (
                (1..=512).contains(&self.transfers.requests_in_flight),
                "transfers.requestsInFlight",
            ),
            (
                (4_096..=261_120).contains(&self.transfers.request_bytes),
                "transfers.requestBytes",
            ),
            (
                (1..=600).contains(&self.transfers.request_timeout_secs),
                "transfers.requestTimeoutSecs",
            ),
            (
                (4_096..=16_777_216).contains(&self.transfers.buffer_bytes),
                "transfers.bufferBytes",
            ),
            (
                (50..=5_000).contains(&self.transfers.progress_interval_ms),
                "transfers.progressIntervalMs",
            ),
            (
                !suffix.is_empty() && !suffix.contains(['/', '\\', ':', '\0']),
                "transfers.partialSuffix",
            ),
            (
                (100..=60_000).contains(&self.editing.watch_interval_ms),
                "editing.watchIntervalMs",
            ),
            (
                self.editing
                    .editor
                    .as_ref()
                    .is_none_or(|editor| !editor.trim().is_empty()),
                "editing.editor",
            ),
            (
                (5..=3_600).contains(&self.agent.approval_timeout_secs),
                "agent.approvalTimeoutSecs",
            ),
            (
                (1..=86_400).contains(&self.agent.max_command_timeout_secs),
                "agent.maxCommandTimeoutSecs",
            ),
            (
                (1..=self.agent.max_command_timeout_secs)
                    .contains(&self.agent.command_timeout_secs),
                "agent.commandTimeoutSecs",
            ),
            (
                (1_024..=16_777_216).contains(&self.agent.max_output_bytes),
                "agent.maxOutputBytes",
            ),
        ];
        match rules.iter().find(|(valid, _)| !valid) {
            Some((_, name)) => Err(Error::InvalidInput((*name).to_owned())),
            None => Ok(()),
        }
    }
}

fn merge(base: &mut Value, overrides: &Value) {
    match (base, overrides) {
        (_, Value::Null) => {}
        (Value::Object(base), Value::Object(overrides)) => {
            for (key, value) in overrides {
                merge(base.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
        (base, value) => *base = value.clone(),
    }
}

/// Keeps [`Settings`] in a file.
#[derive(Debug, Clone)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    /// Uses the given file, which does not need to exist.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Loads the settings, falling back to the defaults for anything missing.
    pub fn load(&self) -> Result<Settings> {
        Settings::from_overrides(&storage::read(&self.path)?.unwrap_or(Value::Null))
    }

    /// Validates and saves the settings.
    pub fn save(&self, settings: &Settings) -> Result<()> {
        settings.validate()?;
        storage::write(&self.path, settings)
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used)]
    use serde_json::json;

    use super::*;

    #[test]
    fn defaults_should_be_valid() {
        assert!(Settings::defaults().is_ok());
    }

    #[test]
    fn overrides_should_only_replace_what_they_mention() {
        let settings =
            Settings::from_overrides(&json!({ "terminal": { "fontSize": 18 } })).unwrap();
        let mut expected = Settings::defaults().unwrap();
        expected.terminal.font_size = 18.0;
        assert_eq!(settings, expected);
    }

    #[test]
    fn validate_should_reject_partial_suffix_with_separators() {
        let mut settings = Settings::defaults().unwrap();
        settings.transfers.partial_suffix = "/../x".into();
        assert!(settings.validate().is_err());
    }

    #[test]
    fn store_should_return_what_was_saved() {
        let directory = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(directory.path().join("nested/settings.json"));
        let mut settings = Settings::defaults().unwrap();
        settings.general.language = "es".into();
        let group = |panel: &str| Arrangement::Group {
            panels: vec![panel.into()],
        };
        settings.appearance.arrangement = Some(Arrangement::Split {
            direction: "row".into(),
            sizes: vec![0.25, 0.75],
            parts: vec![group("remote"), group("terminal")],
        });
        store.save(&settings).unwrap();
        assert_eq!(store.load().unwrap(), settings);
    }
}
