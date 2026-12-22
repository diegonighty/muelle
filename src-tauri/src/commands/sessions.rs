//! Connections and their terminals.

use muelle_core::{
    Result,
    hosts::{HostKey, KnownHosts},
    secret::Secret,
    session::Session,
    terminal::{Event, Size},
};
use serde::Serialize;
use tauri::{
    State,
    ipc::{Channel, InvokeResponseBody},
};
use uuid::Uuid;

use crate::state::{AppState, blocking, lock};

/// Sent after the last output of a terminal. Output itself travels as raw bytes.
#[derive(Serialize)]
struct Closed {
    status: Option<u32>,
}

/// Connects to a saved server and returns the identifier of the session.
///
/// Without an explicit secret, the one in the credential store is used.
#[tauri::command]
pub async fn connect(
    state: State<'_, AppState>,
    profile_id: Uuid,
    secret: Option<String>,
    remember: bool,
) -> Result<Uuid> {
    let profile = state.profiles.get(profile_id)?;
    let typed = secret.map(Secret::new);
    let used = match &typed {
        Some(secret) => Some(secret.clone()),
        None => state.saved_secret(&profile).await?,
    };
    let session = Session::connect(profile.clone(), used, state.settings()).await?;
    if let Some(secret) = typed.filter(|_| remember) {
        let secrets = state.secrets.clone();
        if let Err(error) = blocking(move || secrets.set(profile_id, &secret)).await {
            // The session works. Being asked again next time is not a failure.
            tracing::warn!(%error, "could not remember a secret");
        }
    }
    Ok(state.add_session(profile, session))
}

/// Records a server key after the user accepted its fingerprint.
#[tauri::command(async)]
pub fn trust_host(state: State<'_, AppState>, host_key: HostKey) -> Result<()> {
    KnownHosts::new(&state.settings().connection.known_hosts_path).trust(&host_key)
}

#[tauri::command]
pub async fn disconnect(state: State<'_, AppState>, session: Uuid) -> Result<()> {
    if let Some(connected) = state.remove_session(session) {
        lock(&connected.terminal).take();
        connected.session.close().await;
    }
    Ok(())
}

#[tauri::command]
pub async fn open_terminal(
    state: State<'_, AppState>,
    session: Uuid,
    columns: u32,
    rows: u32,
    on_event: Channel<InvokeResponseBody>,
) -> Result<()> {
    let connected = state.session(session)?;
    let terminal = connected
        .session
        .open_terminal(Size { columns, rows }, move |event| {
            let body = match event {
                Event::Output(bytes) => InvokeResponseBody::Raw(bytes),
                Event::Closed { status } => InvokeResponseBody::Json(
                    serde_json::to_string(&Closed { status }).unwrap_or_default(),
                ),
            };
            if let Err(error) = on_event.send(body) {
                tracing::warn!(%error, "could not deliver terminal output");
            }
        })
        .await?;
    lock(&connected.terminal).replace(terminal);
    Ok(())
}

#[tauri::command]
pub fn write_terminal(state: State<'_, AppState>, session: Uuid, data: String) -> Result<()> {
    state
        .session(session)?
        .with_terminal(|terminal| terminal.write(data.into_bytes()))
}

#[tauri::command]
pub fn resize_terminal(
    state: State<'_, AppState>,
    session: Uuid,
    columns: u32,
    rows: u32,
) -> Result<()> {
    state
        .session(session)?
        .with_terminal(|terminal| terminal.resize(Size { columns, rows }))
}

#[tauri::command]
pub fn acknowledge_terminal(state: State<'_, AppState>, session: Uuid, bytes: usize) -> Result<()> {
    state.session(session)?.with_terminal(|terminal| {
        terminal.acknowledge(bytes);
        Ok(())
    })
}
