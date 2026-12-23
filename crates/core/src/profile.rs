//! Saved connections. Secrets are never part of a profile.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{Error, Result, storage};

/// How to authenticate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "camelCase")]
pub enum Auth {
    /// A private key file, optionally protected by a passphrase.
    Key {
        /// Path of the private key.
        path: String,
    },
    /// The password of the account.
    Password,
    /// The keys held by the SSH agent.
    Agent,
    /// Nothing: the network already knows who the user is, as in Cloudflare One
    /// or Tailscale SSH.
    None,
}

/// What AI agents may do on a server.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AgentAccess {
    /// Nothing. They do not even know that it exists.
    #[default]
    Off,
    /// Whatever the user allows, one request at a time.
    Ask,
    /// Low-risk commands on their own, and the rest as in [`Ask`](Self::Ask).
    LowRisk,
    /// Anything, without asking.
    Always,
}

/// A saved connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    /// Unique identifier.
    #[serde(default = "Uuid::new_v4")]
    pub id: Uuid,
    /// Name shown to the user.
    pub name: String,
    /// Group it is listed under. May be empty.
    #[serde(default)]
    pub group: String,
    /// Host name or address.
    pub host: String,
    /// TCP port.
    pub port: u16,
    /// Remote account.
    pub username: String,
    /// How to authenticate.
    pub auth: Auth,
    /// Local directory to open first.
    #[serde(default)]
    pub local_directory: Option<String>,
    /// Remote directory to open first.
    #[serde(default)]
    pub remote_directory: Option<String>,
    /// What AI agents may do on this server.
    #[serde(default)]
    pub agent_access: AgentAccess,
    /// Commands agents may run without asking, compared literally.
    #[serde(default)]
    pub agent_commands: Vec<String>,
    /// Let agents act as whoever is using the terminal the user has open, such as
    /// root after `su`.
    #[serde(default)]
    pub agent_follows_terminal: bool,
}

impl Profile {
    /// Whether both use the same credentials on the same server.
    #[must_use]
    pub fn same_account(&self, other: &Self) -> bool {
        (&self.host, self.port, &self.username, &self.auth)
            == (&other.host, other.port, &other.username, &other.auth)
    }

    /// Checks that the profile can be used to connect.
    pub fn validate(&self) -> Result<()> {
        // Whitespace in a host name would corrupt the known_hosts file.
        let bad_host = self.host.is_empty()
            || self
                .host
                .chars()
                .any(|c| c.is_whitespace() || c.is_control() || matches!(c, ',' | '*' | '?' | '|'));
        let problem = if self.name.trim().is_empty() {
            Some("name")
        } else if bad_host {
            Some("host")
        } else if self.port == 0 {
            Some("port")
        } else if self.username.is_empty() || self.username.chars().any(char::is_control) {
            Some("username")
        } else if matches!(&self.auth, Auth::Key { path } if path.trim().is_empty()) {
            Some("keyPath")
        } else {
            None
        };
        problem.map_or(Ok(()), |field| Err(Error::InvalidInput(field.to_owned())))
    }
}

/// Keeps profiles in a file.
#[derive(Debug, Clone)]
pub struct ProfileStore {
    path: PathBuf,
}

impl ProfileStore {
    /// Uses the given file, which does not need to exist.
    #[must_use]
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    /// Returns every profile.
    pub fn list(&self) -> Result<Vec<Profile>> {
        Ok(storage::read(&self.path)?.unwrap_or_default())
    }

    /// Returns one profile.
    pub fn get(&self, id: Uuid) -> Result<Profile> {
        self.list()?
            .into_iter()
            .find(|profile| profile.id == id)
            .ok_or_else(|| Error::NotFound(id.to_string()))
    }

    /// Adds a profile, or replaces the one with the same identifier.
    pub fn save(&self, profile: Profile) -> Result<()> {
        profile.validate()?;
        let mut profiles = self.list()?;
        match profiles.iter_mut().find(|saved| saved.id == profile.id) {
            Some(saved) => *saved = profile,
            None => profiles.push(profile),
        }
        storage::write(&self.path, &profiles)
    }

    /// Removes a profile. Removing an unknown one is not an error.
    pub fn remove(&self, id: Uuid) -> Result<()> {
        let mut profiles = self.list()?;
        profiles.retain(|profile| profile.id != id);
        storage::write(&self.path, &profiles)
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used)]
    use super::*;

    fn profile() -> Profile {
        Profile {
            id: Uuid::new_v4(),
            name: "web".into(),
            group: String::new(),
            host: "example.com".into(),
            port: 22,
            username: "deploy".into(),
            auth: Auth::Agent,
            local_directory: None,
            remote_directory: None,
            agent_access: AgentAccess::Off,
            agent_commands: Vec::new(),
            agent_follows_terminal: false,
        }
    }

    #[test]
    fn save_should_replace_a_profile_with_the_same_id() {
        let directory = tempfile::tempdir().unwrap();
        let store = ProfileStore::new(directory.path().join("profiles.json"));
        let mut saved = profile();
        store.save(saved.clone()).unwrap();
        saved.name = "renamed".into();
        store.save(saved.clone()).unwrap();
        assert_eq!(store.list().unwrap(), vec![saved]);
    }

    #[test]
    fn validate_should_reject_hosts_that_break_known_hosts() {
        for host in ["", "a b", "a\nb", "a,b", "*"] {
            let mut invalid = profile();
            invalid.host = host.into();
            assert!(invalid.validate().is_err(), "{host:?}");
        }
    }
}
