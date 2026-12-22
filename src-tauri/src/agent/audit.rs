//! A record of everything agents asked for.

use std::{
    fs::OpenOptions,
    io::{self, Write},
    path::PathBuf,
    time::SystemTime,
};

use serde::Serialize;
use uuid::Uuid;

use super::protocol::{Permission, Request};

/// What happened to a request.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Event {
    /// It started, for this reason.
    Started(Permission),
    /// The user said no, or did not answer.
    Denied,
    /// It finished.
    Completed,
    /// It failed.
    Failed,
    /// The agent gave up before it finished.
    Cancelled,
}

#[derive(Serialize)]
struct Line<'a> {
    time: String,
    id: Uuid,
    event: Event,
    request: &'a Request,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<&'a str>,
}

/// Appends one JSON document per line to a file.
#[derive(Clone)]
pub struct Audit {
    path: PathBuf,
}

impl Audit {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn record(
        &self,
        id: Uuid,
        event: Event,
        request: &Request,
        detail: Option<&str>,
    ) -> io::Result<()> {
        let mut line = serde_json::to_vec(&Line {
            time: humantime::format_rfc3339_seconds(SystemTime::now()).to_string(),
            id,
            event,
            request,
            detail,
        })?;
        line.push(b'\n');
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        // Commands may contain sensitive data.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&self.path)?.write_all(&line)
    }
}
