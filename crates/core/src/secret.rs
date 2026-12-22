//! Passwords and passphrases, kept in the operating system credential store.

use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{Error, Result};

/// A secret that is wiped from memory when dropped.
pub type Secret = Zeroizing<String>;

/// Stores one secret per profile in Windows Credential Manager, macOS Keychain
/// or the Secret Service on Linux.
#[derive(Debug, Clone)]
pub struct SecretStore {
    service: String,
}

impl SecretStore {
    /// Uses `service` to tell this application's entries apart.
    #[must_use]
    pub fn new(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, profile: Uuid) -> Result<keyring::Entry> {
        keyring::Entry::new(&self.service, &profile.to_string())
            .map_err(|error| Error::SecretStore(error.to_string()))
    }

    /// Returns the secret of a profile, if there is one.
    pub fn get(&self, profile: Uuid) -> Result<Option<Secret>> {
        match self.entry(profile)?.get_password() {
            Ok(secret) => Ok(Some(Zeroizing::new(secret))),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(Error::SecretStore(error.to_string())),
        }
    }

    /// Saves the secret of a profile.
    pub fn set(&self, profile: Uuid, secret: &Secret) -> Result<()> {
        self.entry(profile)?
            .set_password(secret)
            .map_err(|error| Error::SecretStore(error.to_string()))
    }

    /// Deletes the secret of a profile. A missing secret is not an error.
    pub fn remove(&self, profile: Uuid) -> Result<()> {
        match self.entry(profile)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(Error::SecretStore(error.to_string())),
        }
    }
}
