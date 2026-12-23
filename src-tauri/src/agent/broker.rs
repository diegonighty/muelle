//! The application side: decides what agents may do, and does it.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

use muelle_core::{
    Error,
    exec::Limits,
    profile::{AgentAccess, Profile},
    session::Session,
    terminal::{
        Typist,
        account::{Account, Occupant},
    },
    transfer::{Direction, State},
};
use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Emitter, Manager, UserAttentionType};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    sync::oneshot,
    task::{JoinHandle, JoinSet},
};
use uuid::Uuid;

use super::{
    audit::{Audit, Event},
    channel::{Listener, Stream},
    protocol::{Copy, MAX_REQUEST_BYTES, Permission, Reply, Request, RunCommand},
};
use crate::state::{AppState, Connected, lock};

const AUDIT_FILE: &str = "agent.log";
const REQUEST_EVENT: &str = "agent-request";
const REQUEST_ENDED_EVENT: &str = "agent-request-ended";
const DENIED: &str = "The user did not allow it. Do not try to get the same result another way: \
                      ask the user what to do instead.";

type Outcome = Result<Value, String>;

/// Shown to the user, who decides.
#[derive(Clone, Serialize)]
struct Question<'a> {
    id: Uuid,
    profile: Uuid,
    server: &'a str,
    request: &'a Request,
    /// Who it would run as, if not the user of the connection.
    account: Option<&'a str>,
}

/// A terminal of the user where someone else, such as root, is in charge.
struct Elevated {
    connected: Arc<Connected>,
    typist: Typist,
    account: Account,
}

/// Questions that are waiting for an answer.
type Pending = Arc<Mutex<HashMap<Uuid, oneshot::Sender<bool>>>>;

pub struct Broker {
    directory: PathBuf,
    pending: Pending,
    listening: Mutex<Option<JoinHandle<()>>>,
}

impl Broker {
    pub fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            pending: Pending::default(),
            listening: Mutex::default(),
        }
    }

    pub fn audit_path(&self) -> PathBuf {
        self.directory.join(AUDIT_FILE)
    }

    /// Starts or stops accepting agents. Stopping cancels what they are doing.
    pub fn set_enabled(&self, app: &AppHandle, enabled: bool) -> std::io::Result<()> {
        let mut listening = lock(&self.listening);
        if !enabled {
            if let Some(task) = listening.take() {
                task.abort();
            }
        } else if listening.is_none() {
            // Pipes and sockets have to be created inside the runtime.
            let _runtime = tauri::async_runtime::handle().inner().enter();
            let listener = Listener::bind(&self.directory)?;
            let agent = Agent {
                app: app.clone(),
                pending: Arc::clone(&self.pending),
                audit: Audit::new(self.audit_path()),
            };
            *listening = Some(tokio::spawn(accept(listener, agent)));
        }
        Ok(())
    }

    /// Passes on the decision of the user.
    pub fn answer(&self, id: Uuid, allow: bool) {
        if let Some(waiting) = lock(&self.pending).remove(&id) {
            // The agent may have given up in the meantime.
            let _ = waiting.send(allow);
        }
    }
}

async fn accept(mut listener: Listener, agent: Agent) {
    // Dropping the set, when this task is stopped, stops every request.
    let mut requests = JoinSet::new();
    loop {
        match listener.accept().await {
            Ok(stream) => {
                requests.spawn(agent.clone().serve(stream));
            }
            Err(error) => {
                tracing::error!(%error, "stopped accepting agents");
                break;
            }
        }
        while requests.try_join_next().is_some() {}
    }
}

#[derive(Clone)]
struct Agent {
    app: AppHandle,
    pending: Pending,
    audit: Audit,
}

impl Agent {
    async fn serve(self, stream: Box<dyn Stream>) {
        let (reader, mut writer) = tokio::io::split(stream);
        let mut reader = BufReader::new(reader).take(MAX_REQUEST_BYTES);
        let mut line = String::new();
        if reader.read_line(&mut line).await.is_err() {
            return;
        }
        let reply = match serde_json::from_str(&line) {
            Ok(request) => {
                let mut rest = [0];
                tokio::select! {
                    outcome = self.handle(&request) => match outcome {
                        Ok(value) => Reply::Ok(value),
                        Err(message) => Reply::Error(message),
                    },
                    // Nothing else is ever sent, so this means it hung up.
                    _ = reader.read(&mut rest) => return,
                }
            }
            Err(error) => Reply::Error(format!("invalid request: {error}")),
        };
        if let Ok(mut bytes) = serde_json::to_vec(&reply) {
            bytes.push(b'\n');
            let _ = writer.write_all(&bytes).await;
            // Closing a pipe discards what was not read yet.
            let _ = writer.flush().await;
            let _ = reader.read(&mut [0]).await;
        }
    }

    async fn handle(&self, request: &Request) -> Outcome {
        let Some(name) = request.server() else {
            return self.list_servers();
        };
        check(request)?;
        let profile = self.find(name)?;
        let elevated = self.elevated(&profile, request).await?;
        let account = elevated.as_ref().map(|it| it.account.name.as_str());
        let id = Uuid::new_v4();
        let mut unfinished = Unfinished {
            agent: self,
            id,
            request,
            armed: true,
        };
        let permission = match request.granted_by(&profile) {
            Some(permission) => permission,
            None if self.ask(id, &profile, request, account).await => Permission::User,
            None => {
                unfinished.armed = false;
                self.record(id, Event::Denied, request, None)?;
                return Err(DENIED.to_owned());
            }
        };
        // Nothing runs unless it can be recorded.
        let detail = account.map(|name| format!("typed in the terminal, as {name}"));
        self.record(id, Event::Started(permission), request, detail.as_deref())?;
        let outcome = match (&elevated, request) {
            (Some(elevated), Request::RunCommand(command)) => {
                self.perform_typed(&profile, elevated, command).await
            }
            _ => self.perform(&profile, request).await,
        };
        unfinished.armed = false;
        match &outcome {
            Ok(_) => self.record(id, Event::Completed, request, None)?,
            Err(error) => self.record(id, Event::Failed, request, Some(error))?,
        }
        outcome
    }

    fn state(&self) -> tauri::State<'_, AppState> {
        self.app.state()
    }

    fn record(
        &self,
        id: Uuid,
        event: Event,
        request: &Request,
        detail: Option<&str>,
    ) -> Result<(), String> {
        self.audit
            .record(id, event, request, detail)
            .map_err(|error| format!("Muelle could not write its log of agent activity: {error}"))
    }

    fn available(&self) -> Result<Vec<Profile>, String> {
        let mut profiles = self.state().profiles.list().map_err(|e| e.to_string())?;
        profiles.retain(|profile| profile.agent_access != AgentAccess::Off);
        Ok(profiles)
    }

    fn list_servers(&self) -> Outcome {
        let servers: Vec<_> = self
            .available()?
            .into_iter()
            .map(|profile| {
                json!({
                    "name": profile.name,
                    "group": profile.group,
                    "followsTerminal": profile.agent_follows_terminal,
                })
            })
            .collect();
        Ok(json!({ "servers": servers }))
    }

    fn find(&self, name: &str) -> Result<Profile, String> {
        let wanted = name.to_lowercase();
        let mut matches = self.available()?;
        matches.retain(|profile| profile.name.to_lowercase() == wanted);
        match matches.len() {
            0 => Err(format!(
                "No server named {name:?} is available to agents. The user can allow it by \
                 editing the connection in Muelle."
            )),
            1 => Ok(matches.remove(0)),
            _ => Err(format!(
                "Several servers are named {name:?}. The user has to rename them in Muelle."
            )),
        }
    }

    /// Asks the user, and takes silence as a no.
    async fn ask(
        &self,
        id: Uuid,
        profile: &Profile,
        request: &Request,
        account: Option<&str>,
    ) -> bool {
        let (answer, answered) = oneshot::channel();
        lock(&self.pending).insert(id, answer);
        let _question = OpenQuestion { agent: self, id };
        let question = Question {
            id,
            profile: profile.id,
            server: &profile.name,
            request,
            account,
        };
        if let Err(error) = self.app.emit(REQUEST_EVENT, question) {
            tracing::error!(%error, "could not ask the user");
            return false;
        }
        for window in self.app.webview_windows().values() {
            let _ = window.request_user_attention(Some(UserAttentionType::Critical));
        }
        let patience = self.state().settings().agent.approval_timeout_secs;
        tokio::time::timeout(Duration::from_secs(patience), answered)
            .await
            .is_ok_and(|answer| answer.unwrap_or(false))
    }

    /// Finds the terminal where a command has to be typed to run as whoever the
    /// user became there. Without one, commands run as the user of the connection.
    async fn elevated(
        &self,
        profile: &Profile,
        request: &Request,
    ) -> Result<Option<Elevated>, String> {
        if !profile.agent_follows_terminal || !matches!(request, Request::RunCommand(_)) {
            return Ok(None);
        }
        let mut busy = false;
        for connected in self.state().sessions_of(profile) {
            let Ok(typist) = connected.with_terminal(|terminal| Ok(terminal.typist())) else {
                continue;
            };
            match connected.session.occupant(&typist).await {
                Ok(Occupant::Other(account)) => {
                    return Ok(Some(Elevated {
                        connected,
                        typist,
                        account,
                    }));
                }
                Ok(Occupant::Busy) => busy = true,
                // A tab that lost its connection has no one in charge.
                Ok(Occupant::Login) | Err(Error::Disconnected) => {}
                Err(error) => return Err(explain_terminal(profile, &error)),
            }
        }
        if busy {
            return Err(explain_terminal(profile, &Error::TerminalBusy));
        }
        Ok(None)
    }

    async fn perform_typed(
        &self,
        profile: &Profile,
        elevated: &Elevated,
        request: &RunCommand,
    ) -> Outcome {
        let output = elevated
            .connected
            .session
            .run_typed(
                &elevated.typist,
                &elevated.account,
                &request.command,
                self.limits(request),
            )
            .await
            .map_err(|error| explain_terminal(profile, &error))?;
        let mut value = json!(output);
        value["user"] = json!(elevated.account.name);
        Ok(value)
    }

    fn limits(&self, request: &RunCommand) -> Limits {
        let settings = self.state().settings().agent;
        Limits {
            timeout: Duration::from_secs(
                request
                    .timeout_secs
                    .unwrap_or(settings.command_timeout_secs)
                    .min(settings.max_command_timeout_secs),
            ),
            max_output_bytes: settings.max_output_bytes,
        }
    }

    async fn perform(&self, profile: &Profile, request: &Request) -> Outcome {
        let connected = self
            .connect(profile)
            .await
            .map_err(|error| explain_connection(profile, &error))?;
        let result = match request {
            Request::ListServers => return self.list_servers(),
            Request::ListDirectory(request) => match connected.session.files().await {
                Ok(files) => files
                    .browse
                    .list(&request.path)
                    .await
                    .map(|list| json!(list)),
                Err(error) => Err(error),
            },
            Request::RunCommand(request) => connected
                .session
                .run(&request.command, self.limits(request))
                .await
                .map(|output| json!(output)),
            Request::Upload(copy) => self.copy(&connected, Direction::Upload, copy).await,
            Request::Download(copy) => self.copy(&connected, Direction::Download, copy).await,
        };
        result.map_err(|error| error.to_string())
    }

    /// Uses the session the user has open, or connects just for this request.
    async fn connect(&self, profile: &Profile) -> Result<Arc<Connected>, Error> {
        let state = self.state();
        if let Some(connected) = state.session_of(profile) {
            return Ok(connected);
        }
        let secret = state.saved_secret(profile).await?;
        let session = Session::connect(profile.clone(), secret, state.settings()).await?;
        Ok(Arc::new(Connected::new(profile.clone(), session)))
    }

    /// Goes through the queue, so that the user sees it and can stop it.
    async fn copy(
        &self,
        connected: &Connected,
        direction: Direction,
        copy: &Copy,
    ) -> Result<Value, Error> {
        let state = self.state();
        let files = connected.session.files().await?;
        let request = muelle_core::transfer::Request {
            direction,
            source: copy.source.clone(),
            destination: copy.destination.clone(),
            overwrite: copy.overwrite,
        };
        let settings = state.settings().transfers;
        let id = state
            .transfers
            .add(connected.id, files.transfer, request, settings)?;
        // Cancelling a transfer that already finished does nothing.
        let _abandoned = Transfer { agent: self, id };
        let snapshot = state.transfers.finished(id).await?;
        if let Some(error) = snapshot.error {
            return Err(error);
        }
        match snapshot.state {
            State::Completed => Ok(json!({
                "files": snapshot.files_done,
                "bytes": snapshot.bytes_done,
                "skippedLinks": snapshot.skipped,
            })),
            _ => Err(Error::Cancelled),
        }
    }
}

fn check(request: &Request) -> Result<(), String> {
    let local = match request {
        Request::Upload(copy) => &copy.source,
        Request::Download(copy) => &copy.destination,
        _ => return Ok(()),
    };
    // A relative path would depend on where Muelle was started.
    if Path::new(local).is_absolute() {
        Ok(())
    } else {
        Err(format!("The local path must be absolute: {local}"))
    }
}

fn explain_connection(profile: &Profile, error: &Error) -> String {
    match error {
        Error::HostKeyUnknown(_) | Error::SecretRequired(_) | Error::SecretRejected(_) => format!(
            "Muelle needs the user to connect to {:?} first ({error}). Ask the user to open that \
             server in Muelle, then try again.",
            profile.name
        ),
        _ => format!("Could not connect to {:?}: {error}", profile.name),
    }
}

fn explain_terminal(profile: &Profile, error: &Error) -> String {
    match error {
        Error::TerminalBusy => format!(
            "The terminal of the user on {:?} is running a program, or its user changed. Ask the \
             user to leave it waiting for a command, then try again.",
            profile.name
        ),
        Error::TerminalUnknown => format!(
            "Muelle could not find out who is using the terminal on {:?}. The server needs the \
             ps program of procps. Without it, the user has to turn off acting as the user of \
             the terminal, by editing the connection in Muelle.",
            profile.name
        ),
        _ => error.to_string(),
    }
}

/// Withdraws a question once it is answered, expired or abandoned.
struct OpenQuestion<'a> {
    agent: &'a Agent,
    id: Uuid,
}

impl Drop for OpenQuestion<'_> {
    fn drop(&mut self) {
        lock(&self.agent.pending).remove(&self.id);
        let _ = self.agent.app.emit(REQUEST_ENDED_EVENT, self.id);
    }
}

/// Records requests that the agent abandons.
struct Unfinished<'a> {
    agent: &'a Agent,
    id: Uuid,
    request: &'a Request,
    armed: bool,
}

impl Drop for Unfinished<'_> {
    fn drop(&mut self) {
        if self.armed
            && let Err(error) = self
                .agent
                .record(self.id, Event::Cancelled, self.request, None)
        {
            tracing::error!(%error, "could not record a cancellation");
        }
    }
}

/// Cancels a transfer the agent no longer waits for.
struct Transfer<'a> {
    agent: &'a Agent,
    id: Uuid,
}

impl Drop for Transfer<'_> {
    fn drop(&mut self) {
        let _ = self.agent.state().transfers.cancel(self.id);
    }
}
