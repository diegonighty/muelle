//! Connecting, trusting servers and using a shell.

#![allow(clippy::unwrap_used, reason = "failing loudly is the point of a test")]

mod common;

use std::{path::Path, sync::atomic::Ordering, time::Duration};

use common::{
    FLOOD, FLOOD_BYTES, KNOWN_USERNAME, Options, PASSWORD, TestServer, USERNAME, random_key,
};
use muelle_core::{
    Error,
    exec::Limits,
    hosts::KnownHosts,
    profile::{AgentAccess, Auth, Profile},
    secret::Secret,
    session::Session,
    settings::Settings,
    terminal::{Event, Size, Terminal},
};
use russh::keys::ssh_key::LineEnding;
use tokio::{sync::mpsc, time::timeout};
use uuid::Uuid;

const PATIENCE: Duration = Duration::from_secs(10);
const SIZE: Size = Size {
    columns: 80,
    rows: 24,
};

struct Fixture {
    directory: tempfile::TempDir,
    server: TestServer,
    settings: Settings,
}

impl Fixture {
    async fn new(options: Options) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let mut settings = Settings::defaults().unwrap();
        settings.connection.known_hosts_path =
            directory.path().join("known_hosts").display().to_string();
        Self {
            directory,
            server: TestServer::start(options).await,
            settings,
        }
    }

    async fn connect(&self, auth: Auth, secret: Option<&str>) -> Result<Session, Error> {
        self.connect_as(USERNAME, auth, secret).await
    }

    async fn connect_as(
        &self,
        username: &str,
        auth: Auth,
        secret: Option<&str>,
    ) -> Result<Session, Error> {
        let profile = Profile {
            id: Uuid::new_v4(),
            name: "test".into(),
            group: String::new(),
            host: self.server.address.ip().to_string(),
            port: self.server.address.port(),
            username: username.into(),
            auth,
            local_directory: None,
            remote_directory: None,
            agent_access: AgentAccess::Off,
            agent_commands: Vec::new(),
            agent_follows_terminal: false,
        };
        let secret = secret.map(|secret| Secret::new(secret.to_owned()));
        Session::connect(profile, secret, self.settings.clone()).await
    }

    async fn trust_server(&self) {
        let result = self.connect(Auth::Password, Some(PASSWORD)).await;
        let Err(Error::HostKeyUnknown(key)) = result else {
            panic!("expected an unknown host key");
        };
        KnownHosts::new(&self.settings.connection.known_hosts_path)
            .trust(&key)
            .unwrap();
    }

    fn write_key(&self, name: &str, contents: &str) -> Auth {
        let path = self.directory.path().join(name);
        std::fs::write(&path, contents).unwrap();
        Auth::Key {
            path: path.display().to_string(),
        }
    }
}

async fn open_terminal(session: &Session) -> (Terminal, mpsc::UnboundedReceiver<Event>) {
    let (sender, events) = mpsc::unbounded_channel();
    let terminal = session
        .open_terminal(SIZE, move |event| {
            let _ = sender.send(event);
        })
        .await
        .unwrap();
    (terminal, events)
}

#[tokio::test]
async fn unknown_server_should_never_receive_credentials() {
    let fixture = Fixture::new(Options::default()).await;
    let result = fixture.connect(Auth::Password, Some(PASSWORD)).await;
    assert_eq!(result.err().unwrap().code(), "hostKeyUnknown");
    assert_eq!(fixture.server.auth_attempts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn trusted_server_should_accept_the_password() {
    let fixture = Fixture::new(Options::default()).await;
    fixture.trust_server().await;
    assert!(
        fixture
            .connect(Auth::Password, Some(PASSWORD))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn impostor_should_be_detected() {
    let mut fixture = Fixture::new(Options::default()).await;
    fixture.trust_server().await;
    let known_hosts = fixture.settings.connection.known_hosts_path.clone();
    let port = fixture.server.address.port().to_string();
    fixture.server = TestServer::start(Options::default()).await;
    // Pretend the new server took over the address of the old one.
    let recorded = std::fs::read_to_string(&known_hosts).unwrap();
    let new_port = fixture.server.address.port().to_string();
    std::fs::write(&known_hosts, recorded.replacen(&port, &new_port, 1)).unwrap();

    let result = fixture.connect(Auth::Password, Some(PASSWORD)).await;
    assert_eq!(result.err().unwrap().code(), "hostKeyChanged");
    assert_eq!(fixture.server.auth_attempts.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn wrong_password_should_be_rejected() {
    let fixture = Fixture::new(Options::default()).await;
    fixture.trust_server().await;
    let result = fixture.connect(Auth::Password, Some("nope")).await;
    assert_eq!(result.err().unwrap().code(), "secretRejected");
}

#[tokio::test]
async fn missing_password_should_be_requested() {
    let fixture = Fixture::new(Options::default()).await;
    fixture.trust_server().await;
    let result = fixture.connect(Auth::Password, None).await;
    assert_eq!(result.err().unwrap().code(), "secretRequired");
}

#[tokio::test]
async fn known_user_should_not_need_credentials() {
    let fixture = Fixture::new(Options::default()).await;
    fixture.trust_server().await;
    let result = fixture.connect_as(KNOWN_USERNAME, Auth::None, None).await;
    assert!(result.is_ok());
}

#[tokio::test]
async fn unknown_user_should_be_rejected_without_credentials() {
    let fixture = Fixture::new(Options::default()).await;
    fixture.trust_server().await;
    let result = fixture.connect(Auth::None, None).await;
    assert_eq!(result.err().unwrap().code(), "authRejected");
}

#[tokio::test]
async fn private_key_should_authenticate() {
    let key = random_key();
    let fixture = Fixture::new(Options {
        authorized_key: Some(key.public_key().clone()),
        ..Options::default()
    })
    .await;
    fixture.trust_server().await;
    let auth = fixture.write_key("id", &key.to_openssh(LineEnding::LF).unwrap());
    assert!(fixture.connect(auth, None).await.is_ok());
}

#[tokio::test]
async fn encrypted_key_should_ask_for_its_passphrase() {
    let key = random_key().encrypt(&mut rand::rng(), "secret").unwrap();
    let fixture = Fixture::new(Options::default()).await;
    fixture.trust_server().await;
    let auth = fixture.write_key("id", &key.to_openssh(LineEnding::LF).unwrap());
    let result = fixture.connect(auth, None).await;
    assert_eq!(result.err().unwrap().code(), "secretRequired");
}

#[tokio::test]
async fn missing_key_file_should_be_reported() {
    let fixture = Fixture::new(Options::default()).await;
    fixture.trust_server().await;
    let path = Path::new("/does/not/exist").display().to_string();
    let result = fixture.connect(Auth::Key { path }, None).await;
    assert_eq!(result.err().unwrap().code(), "notFound");
}

#[tokio::test]
async fn terminal_should_deliver_output_and_exit_status() {
    let fixture = Fixture::new(Options::default()).await;
    fixture.trust_server().await;
    let session = fixture
        .connect(Auth::Password, Some(PASSWORD))
        .await
        .unwrap();
    let (terminal, mut events) = open_terminal(&session).await;

    terminal.write(b"hello".to_vec()).unwrap();
    let event = timeout(PATIENCE, events.recv()).await.unwrap().unwrap();
    assert!(matches!(event, Event::Output(data) if data == b"hello"));

    terminal.write(b"exit\r".to_vec()).unwrap();
    let event = timeout(PATIENCE, events.recv()).await.unwrap().unwrap();
    assert!(matches!(event, Event::Closed { status: Some(7) }));
}

#[tokio::test]
async fn terminal_should_wait_until_output_is_drawn() {
    let mut fixture = Fixture::new(Options::default()).await;
    fixture.settings.terminal.flow_control_bytes = 65_536;
    fixture.trust_server().await;
    let session = fixture
        .connect(Auth::Password, Some(PASSWORD))
        .await
        .unwrap();
    let (terminal, mut events) = open_terminal(&session).await;
    terminal.write(FLOOD.to_vec()).unwrap();

    let mut waiting = 0;
    while let Ok(Some(Event::Output(data))) =
        timeout(Duration::from_millis(500), events.recv()).await
    {
        waiting += data.len();
    }
    assert!(
        waiting > 0 && waiting <= 65_536,
        "{waiting} bytes in flight"
    );

    terminal.acknowledge(waiting);
    let mut total = waiting;
    while total < FLOOD_BYTES {
        match timeout(PATIENCE, events.recv()).await.unwrap() {
            Some(Event::Output(data)) => {
                total += data.len();
                terminal.acknowledge(data.len());
            }
            other => panic!("unexpected {other:?}"),
        }
    }
    assert_eq!(total, FLOOD_BYTES);
}

async fn run(command: &str, limits: Limits) -> Result<muelle_core::exec::Output, Error> {
    let fixture = Fixture::new(Options::default()).await;
    fixture.trust_server().await;
    let session = fixture
        .connect(Auth::Password, Some(PASSWORD))
        .await
        .unwrap();
    session.run(command, limits).await
}

const LIMITS: Limits = Limits {
    timeout: PATIENCE,
    max_output_bytes: 1024,
};

#[tokio::test]
async fn command_should_return_both_streams_and_its_status() {
    let output = run("echo out; echo err >&2; exit 3", LIMITS).await.unwrap();
    assert_eq!(output.stdout, "out\n");
    assert_eq!(output.stderr, "err\n");
    assert_eq!(output.exit_status, Some(3));
}

#[tokio::test]
async fn command_output_should_be_limited() {
    let output = run("head -c 5000 /dev/zero | tr '\\0' x", LIMITS)
        .await
        .unwrap();
    assert!(output.truncated);
    assert_eq!(output.stdout.len(), LIMITS.max_output_bytes);
}

#[tokio::test]
async fn endless_command_should_time_out() {
    let limits = Limits {
        timeout: Duration::from_millis(300),
        ..LIMITS
    };
    let error = run("sleep 3", limits).await.err().unwrap();
    assert_eq!(error.code(), "timeout");
}
