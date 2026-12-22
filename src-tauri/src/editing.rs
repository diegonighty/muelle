//! Remote files that are open in a local editor.
//!
//! A private copy is watched for as long as the application runs, and every
//! saved change is uploaded through the transfer queue. Changes that could not
//! be uploaded are never deleted.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use muelle_core::{
    Error, Result,
    fingerprint::Fingerprint,
    paths,
    profile::Profile,
    remote::RemoteFs,
    settings::Editing,
    transfer::{Direction, Request, State},
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tempfile::TempDir;
use tokio::{sync::oneshot, time::MissedTickBehavior};
use uuid::Uuid;

use crate::state::{AppState, lock};

const FOLDER_PREFIX: &str = "muelle-";
const NOTICE_EVENT: &str = "edit-notice";

/// Something about an edit the user has to know.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Notice<'a> {
    id: Uuid,
    name: &'a str,
    server: &'a str,
    kind: NoticeKind,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
enum NoticeKind {
    /// The file also changed on the server. Expects an answer.
    Conflict,
    /// There is no connection to upload the change.
    Waiting,
}

/// Exact state of the local copy. Editors may save twice in the same second.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Stamp {
    size: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    /// `None` while the file does not exist: many editors replace it.
    fn of(path: &Path) -> Option<Self> {
        let metadata = path.metadata().ok()?;
        Some(Self {
            size: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

/// Finds out when a file was saved.
#[derive(Debug)]
struct Tracker {
    /// Last state that was dealt with.
    handled: Option<Stamp>,
    /// A newer state, seen once.
    candidate: Option<Stamp>,
}

impl Tracker {
    fn new(current: Option<Stamp>) -> Self {
        Self {
            handled: current,
            candidate: None,
        }
    }

    /// Returns a new state once it is seen twice in a row, so that a file that
    /// is still being written is not uploaded.
    fn observe(&mut self, current: Option<Stamp>) -> Option<Stamp> {
        let changed = current.filter(|_| current != self.handled);
        let settled = changed.filter(|_| changed == self.candidate);
        self.candidate = changed;
        settled
    }
}

struct Edit {
    id: Uuid,
    profile: Profile,
    /// Path on the server.
    remote: String,
    name: String,
    /// The copy, in a folder of its own.
    local: PathBuf,
    folder: Mutex<Option<TempDir>>,
    progress: Mutex<Progress>,
}

struct Progress {
    /// Version on the server that the copy comes from.
    base: Option<Fingerprint>,
    /// Version that will be there if the queue retries a failed upload.
    attempted: Option<Fingerprint>,
    /// State of the copy that is also on the server.
    uploaded: Option<Stamp>,
}

impl Edit {
    fn is_clean(&self) -> bool {
        Stamp::of(&self.local) == lock(&self.progress).uploaded
    }

    fn notify(&self, app: &AppHandle, kind: NoticeKind) {
        let notice = Notice {
            id: self.id,
            name: &self.name,
            server: &self.profile.name,
            kind,
        };
        if let Err(error) = app.emit(NOTICE_EVENT, notice) {
            tracing::warn!(%error, "could not report on an edit");
        }
    }
}

/// Every open edit.
#[derive(Default)]
pub struct Edits {
    open: Mutex<HashMap<Uuid, Arc<Edit>>>,
    questions: Mutex<HashMap<Uuid, oneshot::Sender<bool>>>,
}

impl Edits {
    /// Downloads a file, opens it in the editor and starts watching it.
    pub async fn open(
        &self,
        app: &AppHandle,
        state: &AppState,
        session: Uuid,
        remote: String,
    ) -> Result<()> {
        let settings = state.settings();
        let connected = state.session(session)?;
        let files = connected.session.files().await?;
        let base = files.browse.fingerprint(&remote).await?;
        let size = base.map(|version| version.size);
        if size.ok_or_else(|| Error::NotFound(remote.clone()))? > settings.editing.max_file_bytes {
            return Err(Error::TooLarge(remote));
        }

        if let Some(edit) = self.find(&connected.profile, &remote) {
            // Never throw away changes, nor show an old version as current.
            if !edit.is_clean() || lock(&edit.progress).base == base {
                return launch(&settings.editing, &edit.local);
            }
            lock(&self.open).remove(&edit.id);
        }

        let name = paths::remote_name(&remote)
            .ok_or_else(|| Error::InvalidName(remote.clone()))?
            .to_owned();
        let folder = tempfile::Builder::new()
            .prefix(FOLDER_PREFIX)
            .tempdir()
            .map_err(|error| Error::Io(error.to_string()))?;
        let local = paths::join_local(folder.path(), &name)?;
        let request = Request {
            direction: Direction::Download,
            source: remote.clone(),
            destination: folder.path().display().to_string(),
            overwrite: false,
        };
        copy(state, session, files.transfer, request).await?;

        let edit = Arc::new(Edit {
            id: Uuid::new_v4(),
            profile: connected.profile.clone(),
            remote,
            name,
            progress: Mutex::new(Progress {
                base,
                attempted: None,
                uploaded: Stamp::of(&local),
            }),
            local,
            folder: Mutex::new(Some(folder)),
        });
        lock(&self.open).insert(edit.id, Arc::clone(&edit));
        let launched = launch(&settings.editing, &edit.local);
        if launched.is_ok() {
            let interval = Duration::from_millis(settings.editing.watch_interval_ms);
            tauri::async_runtime::spawn(watch(app.clone(), edit, interval));
        } else {
            lock(&self.open).remove(&edit.id);
        }
        launched
    }

    /// Delivers the answer to a conflict.
    pub fn answer(&self, id: Uuid, replace: bool) {
        if let Some(question) = lock(&self.questions).remove(&id) {
            // The edit may have ended meanwhile.
            let _ = question.send(replace);
        }
    }

    /// Deletes the copies, except the ones with changes that are nowhere else.
    pub fn finish(&self) {
        for (_, edit) in lock(&self.open).drain() {
            let folder = lock(&edit.folder).take();
            if !edit.is_clean()
                && let Some(folder) = folder
            {
                let kept = folder.keep();
                tracing::warn!(folder = %kept.display(), "kept changes that were not uploaded");
            }
        }
    }

    fn find(&self, profile: &Profile, remote: &str) -> Option<Arc<Edit>> {
        lock(&self.open)
            .values()
            .find(|edit| edit.remote == remote && edit.profile.same_account(profile))
            .cloned()
    }

    fn is_open(&self, id: Uuid) -> bool {
        lock(&self.open).contains_key(&id)
    }

    async fn ask(&self, app: &AppHandle, edit: &Edit) -> bool {
        let (sender, answer) = oneshot::channel();
        lock(&self.questions).insert(edit.id, sender);
        edit.notify(app, NoticeKind::Conflict);
        answer.await.unwrap_or(false)
    }
}

async fn copy(state: &AppState, session: Uuid, remote: RemoteFs, request: Request) -> Result<()> {
    let settings = state.settings().transfers;
    let id = state.transfers.add(session, remote, request, settings)?;
    let end = state.transfers.finished(id).await?;
    match (end.state, end.error) {
        (State::Completed, _) => Ok(()),
        (_, Some(error)) => Err(error),
        _ => Err(Error::Cancelled),
    }
}

/// Uploads every saved change until the edit is replaced or the application ends.
async fn watch(app: AppHandle, edit: Arc<Edit>, interval: Duration) {
    let state = app.state::<AppState>();
    let mut tracker = Tracker::new(lock(&edit.progress).uploaded);
    let mut warned = None;
    let mut ticks = tokio::time::interval(interval);
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        if !state.editing.is_open(edit.id) {
            return;
        }
        let Some(saved) = tracker.observe(Stamp::of(&edit.local)) else {
            continue;
        };
        match upload(&app, &state, &edit, saved).await {
            Ok(()) => tracker.handled = Some(saved),
            // Try again when there is a connection, but say it only once.
            Err(Error::Disconnected) => {
                if warned.replace(saved) != Some(saved) {
                    edit.notify(&app, NoticeKind::Waiting);
                }
            }
            // The queue shows the error and can try again.
            Err(error) => {
                tracing::debug!(%error, "an edited file was not uploaded");
                tracker.handled = Some(saved);
            }
        }
    }
}

async fn upload(app: &AppHandle, state: &AppState, edit: &Edit, saved: Stamp) -> Result<()> {
    let connected = state.session_of(&edit.profile).ok_or(Error::Disconnected)?;
    let files = connected.session.files().await?;
    let current = files.browse.fingerprint(&edit.remote).await?;
    let is_known = {
        let progress = lock(&edit.progress);
        current == progress.base || (current.is_some() && current == progress.attempted)
    };
    if !is_known && !state.editing.ask(app, edit).await {
        return Err(Error::Cancelled);
    }
    let sent = edit
        .local
        .metadata()
        .ok()
        .map(|m| Fingerprint::of_local(&m));
    let request = Request {
        direction: Direction::Upload,
        source: edit.local.display().to_string(),
        destination: paths::remote_parent(&edit.remote)
            .ok_or_else(|| Error::InvalidName(edit.remote.clone()))?,
        overwrite: true,
    };
    let result = copy(state, connected.id, files.transfer, request).await;
    if result.is_err() {
        lock(&edit.progress).attempted = sent;
        return result;
    }
    let base = files.browse.fingerprint(&edit.remote).await?;
    *lock(&edit.progress) = Progress {
        base,
        attempted: None,
        uploaded: Some(saved),
    };
    Ok(())
}

/// Starts the editor chosen by the user, or the first one of the system.
pub fn launch(settings: &Editing, file: &Path) -> Result<()> {
    if let Some(editor) = &settings.editor {
        return start(&command_for(editor), file)
            .map_err(|error| Error::from_io(&error, editor.as_ref()));
    }
    let editors = if cfg!(windows) {
        &settings.system_editors.windows
    } else if cfg!(target_os = "macos") {
        &settings.system_editors.macos
    } else {
        &settings.system_editors.linux
    };
    editors
        .iter()
        .find_map(|editor| match start(editor, file) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            result => Some(result.map_err(|error| Error::Io(error.to_string()))),
        })
        .unwrap_or(Err(Error::NoEditor))
}

/// Applications of macOS are folders, which only `open` can start.
fn command_for(editor: &str) -> Vec<String> {
    let is_bundle = Path::new(editor)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("app"));
    if cfg!(target_os = "macos") && is_bundle {
        vec!["open".into(), "-a".into(), editor.into()]
    } else {
        vec![editor.into()]
    }
}

fn start(editor: &[String], file: &Path) -> std::io::Result<()> {
    let (program, arguments) = editor.split_first().ok_or(std::io::ErrorKind::NotFound)?;
    let mut command = Command::new(program);
    command
        .args(arguments)
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// Editors that start from a script would show an empty console.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command.spawn()?;
    // Something has to collect its exit status.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(size: u64) -> Stamp {
        Stamp {
            size,
            modified: None,
        }
    }

    #[test]
    fn unchanged_file_should_not_count_as_saved() {
        let mut tracker = Tracker::new(Some(stamp(1)));
        tracker.observe(Some(stamp(1)));
        assert_eq!(tracker.observe(Some(stamp(1))), None);
    }

    #[test]
    fn change_should_count_once_it_settles() {
        let mut tracker = Tracker::new(Some(stamp(1)));
        let seen: Vec<_> = [0, 5, 9, 9]
            .map(|size| tracker.observe(Some(stamp(size))))
            .into();
        assert_eq!(seen, [None, None, None, Some(stamp(9))]);
    }

    #[test]
    fn missing_file_should_not_count_as_saved() {
        let mut tracker = Tracker::new(Some(stamp(1)));
        tracker.observe(None);
        assert_eq!(tracker.observe(None), None);
    }

    #[test]
    fn change_that_was_not_handled_should_be_reported_again() {
        let mut tracker = Tracker::new(Some(stamp(1)));
        tracker.observe(Some(stamp(2)));
        tracker.observe(Some(stamp(2)));
        assert_eq!(tracker.observe(Some(stamp(2))), Some(stamp(2)));
    }
}
