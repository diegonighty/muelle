//! What the application keeps while it runs.

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
};

use muelle_core::{
    Error, Result,
    profile::{Auth, Profile, ProfileStore},
    secret::{Secret, SecretStore},
    session::Session,
    settings::{Settings, SettingsStore},
    terminal::Terminal,
    transfer::TransferQueue,
};
use tauri::{AppHandle, Emitter};
use uuid::Uuid;

use crate::{agent::broker::Broker, commands::updates::Updates, editing::Edits};

/// Overrides the configuration directory, for portable setups and tests.
const CONFIG_DIRECTORY_VARIABLE: &str = "MUELLE_CONFIG_DIR";
const SETTINGS_FILE: &str = "settings.json";
const PROFILES_FILE: &str = "profiles.json";
const TRANSFER_EVENT: &str = "transfer";

/// A session and its shell.
pub struct Connected {
    pub id: Uuid,
    pub profile: Profile,
    pub session: Session,
    pub terminal: Mutex<Option<Terminal>>,
}

/// Finds the directory of settings and profiles.
pub fn config_directory(identifier: &str) -> std::io::Result<PathBuf> {
    std::env::var_os(CONFIG_DIRECTORY_VARIABLE)
        .map(PathBuf::from)
        .or_else(|| Some(dirs::config_dir()?.join(identifier)))
        .ok_or_else(|| std::io::Error::other("there is no configuration directory"))
}

/// Shared by every command.
pub struct AppState {
    pub profiles: ProfileStore,
    pub secrets: SecretStore,
    pub transfers: TransferQueue,
    pub agents: Broker,
    pub editing: Edits,
    pub updates: Updates,
    settings_store: SettingsStore,
    settings: Mutex<Settings>,
    sessions: Mutex<HashMap<Uuid, Arc<Connected>>>,
}

impl AppState {
    pub fn new(app: &AppHandle) -> Result<Self, Box<dyn std::error::Error>> {
        let directory = config_directory(&app.config().identifier)?;
        let settings_store = SettingsStore::new(directory.join(SETTINGS_FILE));
        let settings = settings_store.load()?;
        let emitter = app.clone();
        let transfers = TransferQueue::new(settings.transfers.parallel_jobs, move |snapshot| {
            if let Err(error) = emitter.emit(TRANSFER_EVENT, snapshot) {
                tracing::warn!(%error, "could not report a transfer");
            }
        });
        Ok(Self {
            profiles: ProfileStore::new(directory.join(PROFILES_FILE)),
            secrets: SecretStore::new(&app.config().identifier),
            transfers,
            agents: Broker::new(directory),
            editing: Edits::default(),
            updates: Updates::default(),
            settings_store,
            settings: Mutex::new(settings),
            sessions: Mutex::default(),
        })
    }

    pub fn settings(&self) -> Settings {
        lock(&self.settings).clone()
    }

    pub fn save_settings(&self, settings: Settings) -> Result<()> {
        self.settings_store.save(&settings)?;
        *lock(&self.settings) = settings;
        Ok(())
    }

    pub fn add_session(&self, profile: Profile, session: Session) -> Uuid {
        let connected = Connected::new(profile, session);
        let id = connected.id;
        lock(&self.sessions).insert(id, Arc::new(connected));
        id
    }

    /// Finds an open session with the server of a profile.
    pub fn session_of(&self, profile: &Profile) -> Option<Arc<Connected>> {
        self.sessions_of(profile).pop()
    }

    /// Finds the open sessions with the server of a profile.
    pub fn sessions_of(&self, profile: &Profile) -> Vec<Arc<Connected>> {
        lock(&self.sessions)
            .values()
            .filter(|connected| {
                connected.profile.id == profile.id && connected.profile.same_account(profile)
            })
            .cloned()
            .collect()
    }

    /// Reads the secret of a profile from the credential store.
    pub async fn saved_secret(&self, profile: &Profile) -> Result<Option<Secret>> {
        if matches!(profile.auth, Auth::Agent | Auth::None) {
            return Ok(None);
        }
        let secrets = self.secrets.clone();
        let id = profile.id;
        blocking(move || secrets.get(id)).await
    }

    pub fn session(&self, id: Uuid) -> Result<Arc<Connected>> {
        lock(&self.sessions)
            .get(&id)
            .cloned()
            .ok_or(Error::Disconnected)
    }

    pub fn remove_session(&self, id: Uuid) -> Option<Arc<Connected>> {
        lock(&self.sessions).remove(&id)
    }
}

impl Connected {
    pub fn new(profile: Profile, session: Session) -> Self {
        Self {
            id: Uuid::new_v4(),
            profile,
            session,
            terminal: Mutex::default(),
        }
    }

    pub fn with_terminal<T>(&self, action: impl FnOnce(&Terminal) -> Result<T>) -> Result<T> {
        lock(&self.terminal)
            .as_ref()
            .ok_or(Error::Disconnected)
            .and_then(action)
    }
}

pub fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // Nothing panics while holding these locks, and their data is always valid.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs something slow without holding up the asynchronous runtime.
pub async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| Error::Io(error.to_string()))?
}
