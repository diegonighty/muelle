//! Establishing authenticated SSH connections.

use std::{borrow::Cow, sync::Arc, time::Duration};

use russh::{
    Preferred, SshId,
    client::{self, AuthResult, Handle, KeyboardInteractiveAuthResponse},
    keys::{
        self, Algorithm, HashAlg, PrivateKey, PrivateKeyWithHashAlg, PublicKeyOrCertificate,
        agent::{AgentIdentity, client::AgentClient},
    },
};
use zeroize::Zeroizing;

use crate::{
    Error, Result,
    error::SecretKind,
    hosts::KnownHosts,
    paths,
    profile::{Auth, Profile},
    secret::Secret,
    settings::Connection as ConnectionSettings,
};

/// Default endpoint of the OpenSSH agent on Windows.
#[cfg(windows)]
const WINDOWS_AGENT_PIPE: &str = r"\\.\pipe\openssh-ssh-agent";

const CLIENT_ID: &str = concat!("SSH-2.0-Muelle_", env!("CARGO_PKG_VERSION"));

/// Extra rounds a server may ask for in keyboard-interactive authentication.
const MAX_INTERACTIVE_ROUNDS: usize = 4;

pub(crate) type Connection = Handle<Verifier>;

/// Checks the server key during the handshake, before any credential is sent.
pub(crate) struct Verifier {
    host: String,
    port: u16,
    known_hosts: KnownHosts,
}

impl client::Handler for Verifier {
    type Error = Error;

    #[expect(clippy::unused_async_trait_impl, reason = "required by the trait")]
    async fn check_server_key(&mut self, presented: &PublicKeyOrCertificate) -> Result<bool> {
        match presented {
            PublicKeyOrCertificate::PublicKey { key, .. } => {
                self.known_hosts.verify(&self.host, self.port, key)?;
                Ok(true)
            }
            // Host certificates are never requested, so one is a protocol violation.
            PublicKeyOrCertificate::Certificate(_) => Ok(false),
        }
    }
}

/// Connects, verifies the server and authenticates.
pub(crate) async fn connect(
    profile: &Profile,
    secret: Option<&Secret>,
    settings: &ConnectionSettings,
) -> Result<Connection> {
    profile.validate()?;
    let known_hosts = KnownHosts::new(&settings.known_hosts_path);
    let config = Arc::new(client_config(profile, settings, &known_hosts)?);
    let verifier = Verifier {
        host: profile.host.clone(),
        port: profile.port,
        known_hosts,
    };
    let establish = async {
        let address = (profile.host.as_str(), profile.port);
        let mut connection = client::connect(config, address, verifier).await?;
        // Loaded after the server is verified, so that nobody is asked for a
        // password before seeing a fingerprint.
        let credentials = Credentials::load(profile, secret, settings).await?;
        credentials
            .authenticate(&mut connection, &profile.username)
            .await?;
        Ok(connection)
    };
    tokio::time::timeout(
        Duration::from_secs(settings.connect_timeout_secs),
        establish,
    )
    .await
    .map_err(|_| Error::Timeout)?
}

fn client_config(
    profile: &Profile,
    settings: &ConnectionSettings,
    known_hosts: &KnownHosts,
) -> Result<client::Config> {
    // `ssh-rsa` without a hash means SHA-1 signatures, which are forgeable.
    let algorithms = Preferred::DEFAULT
        .key
        .iter()
        .filter(|algorithm| !matches!(algorithm, Algorithm::Rsa { hash: None }))
        .cloned()
        .collect();
    let keepalive = settings.keepalive_interval_secs;
    Ok(client::Config {
        client_id: SshId::Standard(Cow::Borrowed(CLIENT_ID)),
        window_size: settings.window_bytes,
        keepalive_interval: (keepalive > 0).then(|| Duration::from_secs(keepalive)),
        keepalive_max: settings.keepalive_max,
        nodelay: true,
        preferred: Preferred {
            key: Cow::Owned(known_hosts.prefer_recorded(
                &profile.host,
                profile.port,
                algorithms,
            )?),
            ..Preferred::DEFAULT
        },
        ..client::Config::default()
    })
}

enum Credentials<'a> {
    Key(Arc<PrivateKey>),
    Password(&'a Secret),
    Agent(Option<&'a str>),
    None,
}

impl<'a> Credentials<'a> {
    async fn load(
        profile: &Profile,
        secret: Option<&'a Secret>,
        settings: &'a ConnectionSettings,
    ) -> Result<Self> {
        match &profile.auth {
            Auth::Key { path } => load_key(path, secret).await.map(Self::Key),
            Auth::Password => secret
                .map(Self::Password)
                .ok_or(Error::SecretRequired(SecretKind::Password)),
            Auth::Agent => Ok(Self::Agent(settings.agent_path.as_deref())),
            Auth::None => Ok(Self::None),
        }
    }

    async fn authenticate(self, connection: &mut Connection, username: &str) -> Result<()> {
        let rejection = match &self {
            Self::Password(_) => Error::SecretRejected(SecretKind::Password),
            Self::Key(_) | Self::Agent(_) | Self::None => Error::AuthRejected,
        };
        let accepted = match self {
            Self::Key(key) => {
                let key = PrivateKeyWithHashAlg::new(key, rsa_hash(connection).await?);
                connection
                    .authenticate_publickey(username, key)
                    .await?
                    .success()
            }
            Self::Password(password) => {
                authenticate_password(connection, username, password).await?
            }
            Self::Agent(path) => authenticate_agent(connection, username, path).await?,
            Self::None => connection.authenticate_none(username).await?.success(),
        };
        if accepted { Ok(()) } else { Err(rejection) }
    }
}

async fn load_key(path: &str, passphrase: Option<&Secret>) -> Result<Arc<PrivateKey>> {
    let path = paths::expand_home(path);
    let passphrase = passphrase.cloned();
    // Deriving the key from a passphrase is slow on purpose.
    tokio::task::spawn_blocking(move || {
        let contents = std::fs::read_to_string(&path)
            .map(Zeroizing::new)
            .map_err(|error| Error::from_io(&error, &path))?;
        match keys::decode_secret_key(&contents, None) {
            Ok(key) => return Ok(Arc::new(key)),
            Err(keys::Error::KeyIsEncrypted) => {}
            Err(error) => return Err(Error::PrivateKey(error.to_string())),
        }
        let passphrase = passphrase.ok_or(Error::SecretRequired(SecretKind::Passphrase))?;
        keys::decode_secret_key(&contents, Some(&passphrase))
            .map(Arc::new)
            .map_err(|_| Error::SecretRejected(SecretKind::Passphrase))
    })
    .await
    .map_err(|error| Error::PrivateKey(error.to_string()))?
}

/// Picks the strongest RSA signature the server supports, never SHA-1.
async fn rsa_hash(connection: &Connection) -> Result<Option<HashAlg>> {
    let supported = connection.best_supported_rsa_hash().await?.flatten();
    Ok(supported.or(Some(HashAlg::Sha512)))
}

async fn authenticate_password(
    connection: &mut Connection,
    username: &str,
    password: &Secret,
) -> Result<bool> {
    let result = connection
        .authenticate_password(username, password.as_str())
        .await?;
    match result {
        AuthResult::Success => Ok(true),
        // Many servers only accept passwords through keyboard-interactive.
        AuthResult::Failure {
            remaining_methods, ..
        } if remaining_methods.contains(&russh::MethodKind::KeyboardInteractive) => {
            answer_with_password(connection, username, password).await
        }
        AuthResult::Failure { .. } => Ok(false),
    }
}

async fn answer_with_password(
    connection: &mut Connection,
    username: &str,
    password: &Secret,
) -> Result<bool> {
    let mut response = connection
        .authenticate_keyboard_interactive_start(username, None)
        .await?;
    let mut answered = false;
    for _ in 0..MAX_INTERACTIVE_ROUNDS {
        let prompts = match response {
            KeyboardInteractiveAuthResponse::Success => return Ok(true),
            KeyboardInteractiveAuthResponse::Failure { .. } => return Ok(false),
            KeyboardInteractiveAuthResponse::InfoRequest { prompts, .. } => prompts,
        };
        let answers = match prompts.as_slice() {
            [] => Vec::new(),
            // Only a single hidden question can be the password. Anything else,
            // such as a one-time code, must not receive it.
            [prompt] if !prompt.echo && !answered => {
                answered = true;
                vec![password.to_string()]
            }
            _ => return Ok(false),
        };
        response = connection
            .authenticate_keyboard_interactive_respond(answers)
            .await?;
    }
    Ok(false)
}

async fn authenticate_agent(
    connection: &mut Connection,
    username: &str,
    path: Option<&str>,
) -> Result<bool> {
    let unavailable = |error: keys::Error| Error::Agent(error.to_string());
    #[cfg(windows)]
    let mut agent = AgentClient::connect_named_pipe(path.unwrap_or(WINDOWS_AGENT_PIPE))
        .await
        .map_err(unavailable)?;
    #[cfg(unix)]
    let mut agent = match path {
        Some(path) => AgentClient::connect_uds(paths::expand_home(path)).await,
        None => AgentClient::connect_env().await,
    }
    .map_err(unavailable)?;

    let hash = rsa_hash(connection).await?;
    for identity in agent.request_identities().await.map_err(unavailable)? {
        let AgentIdentity::PublicKey { key, .. } = identity else {
            continue;
        };
        let hash = key.algorithm().is_rsa().then_some(hash).flatten();
        let result = connection
            .authenticate_publickey_with(username, key, hash, &mut agent)
            .await
            .map_err(|error| Error::Agent(error.to_string()))?;
        if result.success() {
            return Ok(true);
        }
    }
    Ok(false)
}
