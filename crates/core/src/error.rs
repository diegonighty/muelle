//! The error type shared by the whole crate.

use serde::{Serialize, Serializer, ser::SerializeStruct};

use crate::hosts::HostKey;

/// Result alias using [`Error`].
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// Which secret the user has to provide to continue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SecretKind {
    /// The password of the remote account.
    Password,
    /// The passphrase protecting a private key file.
    Passphrase,
}

/// Everything that can go wrong.
///
/// Each variant has a stable [`code`](Error::code) so that user interfaces can
/// translate it instead of showing the English message.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    /// The TCP connection could not be established.
    #[error("could not reach the server: {0}")]
    Unreachable(String),
    /// The server did not answer in time.
    #[error("the operation timed out")]
    Timeout,
    /// The server is not in `known_hosts` yet.
    #[error("the server key {} is not trusted yet", .0.fingerprint)]
    HostKeyUnknown(Box<HostKey>),
    /// The server presented a key other than the recorded one.
    #[error("the server key changed to {}", .0.fingerprint)]
    HostKeyChanged(Box<HostKey>),
    /// The server key is marked `@revoked` in `known_hosts`.
    #[error("the server key {} was revoked", .0.fingerprint)]
    HostKeyRevoked(Box<HostKey>),
    /// A password or passphrase is needed.
    #[error("a secret is required")]
    SecretRequired(SecretKind),
    /// The password or passphrase is wrong.
    #[error("the secret is not correct")]
    SecretRejected(SecretKind),
    /// The server rejected the credentials.
    #[error("the server rejected the credentials")]
    AuthRejected,
    /// The private key file could not be used.
    #[error("could not read the private key: {0}")]
    PrivateKey(String),
    /// The SSH agent could not be used.
    #[error("could not use the SSH agent: {0}")]
    Agent(String),
    /// The connection was lost or closed.
    #[error("the connection was closed")]
    Disconnected,
    /// Any other SSH protocol failure.
    #[error("SSH error: {0}")]
    Ssh(String),
    /// Any other SFTP failure.
    #[error("SFTP error: {0}")]
    Sftp(String),
    /// A file or directory does not exist.
    #[error("not found: {0}")]
    NotFound(String),
    /// Access to a file or directory was denied.
    #[error("permission denied: {0}")]
    PermissionDenied(String),
    /// A file or directory already exists.
    #[error("already exists: {0}")]
    AlreadyExists(String),
    /// A local input/output failure.
    #[error("I/O error: {0}")]
    Io(String),
    /// A file name that is unsafe or impossible on the destination.
    #[error("unsafe or invalid file name: {0}")]
    InvalidName(String),
    /// A value supplied by the caller is not acceptable.
    #[error("invalid value: {0}")]
    InvalidInput(String),
    /// The operating system credential store failed.
    #[error("credential store error: {0}")]
    SecretStore(String),
    /// A file is larger than what the settings allow to edit.
    #[error("too large to edit: {0}")]
    TooLarge(String),
    /// None of the known text editors is installed.
    #[error("no text editor was found")]
    NoEditor,
    /// A new version could not be found, verified or installed.
    #[error("could not update: {0}")]
    Update(String),
    /// The terminal is running a program, or its user changed.
    #[error("the terminal is busy, or its user changed")]
    TerminalBusy,
    /// The server does not say who is using the terminal.
    #[error("could not find out who is using the terminal")]
    TerminalUnknown,
    /// The operation was cancelled.
    #[error("cancelled")]
    Cancelled,
}

impl Error {
    /// A stable identifier for this kind of error.
    #[must_use]
    pub fn code(&self) -> &'static str {
        match self {
            Self::Unreachable(_) => "unreachable",
            Self::Timeout => "timeout",
            Self::HostKeyUnknown(_) => "hostKeyUnknown",
            Self::HostKeyChanged(_) => "hostKeyChanged",
            Self::HostKeyRevoked(_) => "hostKeyRevoked",
            Self::SecretRequired(_) => "secretRequired",
            Self::SecretRejected(_) => "secretRejected",
            Self::AuthRejected => "authRejected",
            Self::PrivateKey(_) => "privateKey",
            Self::Agent(_) => "agent",
            Self::Disconnected => "disconnected",
            Self::Ssh(_) => "ssh",
            Self::Sftp(_) => "sftp",
            Self::NotFound(_) => "notFound",
            Self::PermissionDenied(_) => "permissionDenied",
            Self::AlreadyExists(_) => "alreadyExists",
            Self::Io(_) => "io",
            Self::InvalidName(_) => "invalidName",
            Self::InvalidInput(_) => "invalidInput",
            Self::SecretStore(_) => "secretStore",
            Self::TooLarge(_) => "tooLarge",
            Self::NoEditor => "noEditor",
            Self::Update(_) => "update",
            Self::TerminalBusy => "terminalBusy",
            Self::TerminalUnknown => "terminalUnknown",
            Self::Cancelled => "cancelled",
        }
    }

    /// Converts a local I/O error, keeping the path it refers to.
    #[must_use]
    pub fn from_io(error: &std::io::Error, path: &std::path::Path) -> Self {
        use std::io::ErrorKind;
        let shown = path.display().to_string();
        match error.kind() {
            ErrorKind::NotFound => Self::NotFound(shown),
            ErrorKind::PermissionDenied => Self::PermissionDenied(shown),
            ErrorKind::AlreadyExists => Self::AlreadyExists(shown),
            _ => Self::Io(format!("{shown}: {error}")),
        }
    }

    /// Converts an SFTP error, keeping the path it refers to.
    #[must_use]
    pub fn from_sftp(error: russh_sftp::client::error::Error, path: &str) -> Self {
        use russh_sftp::{client::error::Error as Sftp, protocol::StatusCode};
        match error {
            Sftp::Status(status) => match status.status_code {
                StatusCode::NoSuchFile => Self::NotFound(path.to_owned()),
                StatusCode::PermissionDenied => Self::PermissionDenied(path.to_owned()),
                StatusCode::NoConnection | StatusCode::ConnectionLost => Self::Disconnected,
                _ => Self::Sftp(format!("{path}: {}", status.error_message)),
            },
            Sftp::Timeout => Self::Timeout,
            other => Self::Sftp(format!("{path}: {other}")),
        }
    }
}

impl From<russh::Error> for Error {
    fn from(error: russh::Error) -> Self {
        match error {
            russh::Error::ConnectionTimeout
            | russh::Error::KeepaliveTimeout
            | russh::Error::InactivityTimeout => Self::Timeout,
            russh::Error::Disconnect | russh::Error::HUP | russh::Error::SendError => {
                Self::Disconnected
            }
            russh::Error::IO(error) => Self::Unreachable(error.to_string()),
            other => Self::Ssh(other.to_string()),
        }
    }
}

impl Serialize for Error {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut state = serializer.serialize_struct("Error", 4)?;
        state.serialize_field("code", self.code())?;
        state.serialize_field("message", &self.to_string())?;
        state.serialize_field(
            "hostKey",
            &match self {
                Self::HostKeyUnknown(key)
                | Self::HostKeyChanged(key)
                | Self::HostKeyRevoked(key) => Some(key),
                _ => None,
            },
        )?;
        state.serialize_field(
            "secret",
            &match self {
                Self::SecretRequired(kind) | Self::SecretRejected(kind) => Some(kind),
                _ => None,
            },
        )?;
        state.end()
    }
}
