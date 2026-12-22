//! Verification of server keys against an OpenSSH `known_hosts` file.

use std::path::{Path, PathBuf};

use russh::keys::{Algorithm, HashAlg, PublicKey, known_hosts};
use serde::{Deserialize, Serialize};

use crate::{Error, Result, paths};

const REVOKED_MARKER: &str = "@revoked";

/// A key presented by a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HostKey {
    /// Host the key belongs to.
    pub host: String,
    /// Port the key belongs to.
    pub port: u16,
    /// Name of the key algorithm.
    pub algorithm: String,
    /// SHA-256 fingerprint, as printed by `ssh-keygen -l`.
    pub fingerprint: String,
    /// The key itself, in OpenSSH format.
    pub public_key: String,
}

impl HostKey {
    fn new(host: &str, port: u16, key: &PublicKey) -> Result<Self> {
        Ok(Self {
            host: host.to_owned(),
            port,
            algorithm: key.algorithm().to_string(),
            fingerprint: key.fingerprint(HashAlg::Sha256).to_string(),
            public_key: key.to_openssh().map_err(|e| Error::Ssh(e.to_string()))?,
        })
    }
}

/// The servers the user trusts.
#[derive(Debug, Clone)]
pub struct KnownHosts {
    path: PathBuf,
}

impl KnownHosts {
    /// Uses the given file, which does not need to exist.
    #[must_use]
    pub fn new(path: &str) -> Self {
        Self {
            path: paths::expand_home(path),
        }
    }

    /// Accepts the key only if it is recorded for this host.
    pub(crate) fn verify(&self, host: &str, port: u16, key: &PublicKey) -> Result<()> {
        let presented = Box::new(HostKey::new(host, port, key)?);
        if self.is_revoked(key)? {
            return Err(Error::HostKeyRevoked(presented));
        }
        let recorded = self.recorded(host, port)?;
        if recorded.iter().any(|k| k.key_data() == key.key_data()) {
            Ok(())
        } else if recorded.is_empty() {
            Err(Error::HostKeyUnknown(presented))
        } else {
            // This includes a known host suddenly offering another key type.
            // Reporting that as "unknown" would let an attacker avoid the warning.
            Err(Error::HostKeyChanged(presented))
        }
    }

    /// Records a key the user has explicitly accepted.
    ///
    /// Refuses to add a second key to a host that already has one, so accepting
    /// a prompt can never silence a changed key.
    pub fn trust(&self, accepted: &HostKey) -> Result<()> {
        let key = PublicKey::from_openssh(&accepted.public_key)
            .map_err(|error| Error::InvalidInput(error.to_string()))?;
        match self.verify(&accepted.host, accepted.port, &key) {
            Err(Error::HostKeyUnknown(_)) => {
                known_hosts::learn_known_hosts_path(&accepted.host, accepted.port, &key, &self.path)
                    .map_err(|error| Error::Io(error.to_string()))
            }
            result => result,
        }
    }

    /// Puts the algorithms already recorded for a host first, so that the
    /// server offers the key we are able to check.
    pub(crate) fn prefer_recorded(
        &self,
        host: &str,
        port: u16,
        mut algorithms: Vec<Algorithm>,
    ) -> Result<Vec<Algorithm>> {
        let recorded = self.recorded(host, port)?;
        algorithms.sort_by_key(|algorithm| {
            let is_rsa = algorithm.clone().is_rsa();
            !recorded.iter().any(|key| {
                let known = key.algorithm();
                known == *algorithm || (known.is_rsa() && is_rsa)
            })
        });
        Ok(algorithms)
    }

    fn recorded(&self, host: &str, port: u16) -> Result<Vec<PublicKey>> {
        self.check_readable()?;
        let keys = known_hosts::known_host_keys_path(host, port, &self.path)
            .map_err(|error| Error::Io(format!("{}: {error}", self.path.display())))?;
        Ok(keys.into_iter().map(|(_, key)| key).collect())
    }

    fn is_revoked(&self, key: &PublicKey) -> Result<bool> {
        let Some(text) = read_optional(&self.path)? else {
            return Ok(false);
        };
        Ok(text
            .lines()
            .filter_map(|line| line.trim().strip_prefix(REVOKED_MARKER))
            .filter_map(|line| line.trim_start().split_once(char::is_whitespace))
            .filter_map(|(_, key)| PublicKey::from_openssh(key.trim()).ok())
            .any(|revoked| revoked.key_data() == key.key_data()))
    }

    /// An unreadable file must not look like an empty one.
    fn check_readable(&self) -> Result<()> {
        read_optional(&self.path).map(drop)
    }
}

fn read_optional(path: &Path) -> Result<Option<String>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(String::from_utf8_lossy(&bytes).into_owned())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(Error::from_io(&error, path)),
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used)]
    use super::*;

    const FIRST: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJdD7y3aLq454yWBdwLWbieU1ebz9/cu7/QEXn9OIeZJ";
    const SECOND: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIA6rWI3G1sz07DnfFlrouTcysQlj2P+jpNSOEWD9OJ3X";
    const HASHED: &str = "|1|O33ESRMWPVkMYIwJ1Uw+n877jTo=|nuuC5vEqXlEZ/8BXQR7m619W6Ak= ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAILIG2T/B0l0gaqj3puu510tu9N1OkQ4znY3LYuEm5zCF";

    fn store(contents: &str) -> (tempfile::TempDir, KnownHosts) {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("known_hosts");
        std::fs::write(&path, contents).unwrap();
        let hosts = KnownHosts::new(path.to_str().unwrap());
        (directory, hosts)
    }

    fn key(text: &str) -> PublicKey {
        PublicKey::from_openssh(text).unwrap()
    }

    #[test]
    fn verify_should_accept_a_recorded_key() {
        let (_directory, hosts) = store(&format!("example.com {FIRST}\n"));
        assert!(hosts.verify("example.com", 22, &key(FIRST)).is_ok());
    }

    #[test]
    fn verify_should_accept_windows_line_endings() {
        let (_directory, hosts) = store(&format!("example.com {FIRST}\r\n"));
        assert!(hosts.verify("example.com", 22, &key(FIRST)).is_ok());
    }

    #[test]
    fn verify_should_report_an_unknown_host() {
        let (_directory, hosts) = store("");
        let error = hosts.verify("example.com", 22, &key(FIRST)).unwrap_err();
        assert_eq!(error.code(), "hostKeyUnknown");
    }

    #[test]
    fn verify_should_report_a_changed_key() {
        let (_directory, hosts) = store(&format!("example.com {FIRST}\n"));
        let error = hosts.verify("example.com", 22, &key(SECOND)).unwrap_err();
        assert_eq!(error.code(), "hostKeyChanged");
    }

    #[test]
    fn verify_should_report_a_revoked_key() {
        let (_directory, hosts) = store(&format!("example.com {FIRST}\n@revoked * {FIRST}\n"));
        let error = hosts.verify("example.com", 22, &key(FIRST)).unwrap_err();
        assert_eq!(error.code(), "hostKeyRevoked");
    }

    #[test]
    fn verify_should_understand_hashed_hosts() {
        let (_directory, hosts) = store(&format!("{HASHED}\n"));
        let error = hosts.verify("example.com", 22, &key(FIRST)).unwrap_err();
        assert_eq!(error.code(), "hostKeyChanged");
    }

    #[test]
    fn trust_should_make_the_key_known() {
        let (_directory, hosts) = store("");
        let accepted = HostKey::new("example.com", 2222, &key(FIRST)).unwrap();
        hosts.trust(&accepted).unwrap();
        assert!(hosts.verify("example.com", 2222, &key(FIRST)).is_ok());
    }

    #[test]
    fn trust_should_not_override_a_recorded_key() {
        let (_directory, hosts) = store(&format!("example.com {FIRST}\n"));
        let accepted = HostKey::new("example.com", 22, &key(SECOND)).unwrap();
        assert!(hosts.trust(&accepted).is_err());
    }
}
