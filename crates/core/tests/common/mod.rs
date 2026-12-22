//! An SSH server for tests, backed by the real OpenSSH `sftp-server`.

#![allow(dead_code, reason = "each test binary uses a different part")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "failing loudly is the point of a test"
)]
#![allow(
    clippy::unused_async_trait_impl,
    reason = "the trait decides which functions are asynchronous"
)]

use std::{
    collections::HashMap,
    net::SocketAddr,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use russh::{
    Channel, ChannelId,
    keys::{Algorithm, PrivateKey, PublicKey},
    server::{Auth, ChannelOpenHandle, Config, Handler, Msg, Session, VerifiedPublicKey},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    process::{Child, Command},
    sync::mpsc,
    task::JoinHandle,
};

pub const USERNAME: &str = "tester";
pub const PASSWORD: &str = "correct horse";
/// Gets in without credentials, as behind a network that knows its users.
pub const KNOWN_USERNAME: &str = "known";
/// Runs a shell that prints its prompt, and reports its folder, to standard output.
const INTERACTIVE_SHELL: &str = r#"
export PS1='\[\e[32m\]tester@web-01\[\e[0m\]:\[\e[34m\]\w\[\e[0m\]$ '
export PROMPT_COMMAND='printf "\e]7;file://web-01%s\a" "$PWD"'
exec "$0" --norc --noediting -i 2>&1
"#;
/// Typed into the test shell, prints [`FLOOD_BYTES`] bytes.
pub const FLOOD: &[u8] = b"flood\r";
pub const FLOOD_BYTES: usize = 4 * 1024 * 1024;

const SHELLS: &[&str] = &["/bin/sh", r"C:\Program Files\Git\usr\bin\sh.exe"];

const SFTP_SERVERS: &[&str] = &[
    "/usr/lib/openssh/sftp-server",
    "/usr/lib/ssh/sftp-server",
    "/usr/libexec/openssh/sftp-server",
    "/usr/libexec/sftp-server",
    r"C:\Program Files\Git\usr\lib\ssh\sftp-server.exe",
];

#[derive(Clone, Default)]
pub struct Options {
    pub authorized_key: Option<PublicKey>,
    /// Pause after each SFTP chunk, to make transfers observable.
    pub delay: Option<Duration>,
    /// Program to run as the shell. The default one echoes its input.
    pub shell: Option<PathBuf>,
}

pub struct TestServer {
    pub address: SocketAddr,
    pub auth_attempts: Arc<AtomicUsize>,
}

pub fn random_key() -> PrivateKey {
    PrivateKey::random(&mut rand::rng(), Algorithm::Ed25519).unwrap()
}

impl TestServer {
    pub async fn start(options: Options) -> Self {
        Self::start_on("127.0.0.1:0", options).await
    }

    pub async fn start_on(address: &str, options: Options) -> Self {
        let listener = TcpListener::bind(address).await.unwrap();
        let address = listener.local_addr().unwrap();
        let config = Arc::new(Config {
            auth_rejection_time: Duration::from_millis(10),
            keys: vec![random_key()],
            nodelay: true,
            ..Config::default()
        });
        let auth_attempts = Arc::new(AtomicUsize::new(0));
        let attempts = Arc::clone(&auth_attempts);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let client = Client {
                    options: options.clone(),
                    attempts: Arc::clone(&attempts),
                    channels: HashMap::new(),
                    shells: HashMap::new(),
                    commands: HashMap::new(),
                };
                let config = Arc::clone(&config);
                tokio::spawn(async move {
                    if let Ok(session) = russh::server::run_stream(config, stream, client).await {
                        let _ = session.await;
                    }
                });
            }
        });
        Self {
            address,
            auth_attempts,
        }
    }
}

struct Client {
    options: Options,
    attempts: Arc<AtomicUsize>,
    channels: HashMap<ChannelId, Channel<Msg>>,
    shells: HashMap<ChannelId, mpsc::UnboundedSender<Vec<u8>>>,
    commands: HashMap<ChannelId, JoinHandle<()>>,
}

impl Handler for Client {
    type Error = russh::Error;

    async fn auth_none(&mut self, user: &str) -> Result<Auth, Self::Error> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        Ok(if user == KNOWN_USERNAME {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn auth_password(&mut self, user: &str, password: &str) -> Result<Auth, Self::Error> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        Ok(if user == USERNAME && password == PASSWORD {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn auth_publickey(
        &mut self,
        user: &str,
        key: VerifiedPublicKey<'_>,
    ) -> Result<Auth, Self::Error> {
        self.attempts.fetch_add(1, Ordering::SeqCst);
        let known = self.options.authorized_key.as_ref();
        let matches = known.is_some_and(|known| known.key_data() == key.public_key.key_data());
        Ok(if user == USERNAME && matches {
            Auth::Accept
        } else {
            Auth::reject()
        })
    }

    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: ChannelOpenHandle,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }

    async fn shell_request(
        &mut self,
        id: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        let (input, inputs) = mpsc::unbounded_channel();
        self.shells.insert(id, input);
        let handle = session.handle();
        match self.options.shell.clone() {
            Some(program) => tokio::spawn(run_program(program, id, handle, inputs)),
            None => tokio::spawn(run_echo(id, handle, inputs)),
        };
        Ok(())
    }

    async fn exec_request(
        &mut self,
        id: ChannelId,
        command: &[u8],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)?;
        let command = String::from_utf8_lossy(command).into_owned();
        let task = tokio::spawn(run_command(command, id, session.handle()));
        self.commands.insert(id, task);
        Ok(())
    }

    async fn channel_close(
        &mut self,
        id: ChannelId,
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(command) = self.commands.remove(&id) {
            command.abort();
        }
        Ok(())
    }

    async fn data(
        &mut self,
        id: ChannelId,
        data: &[u8],
        _session: &mut Session,
    ) -> Result<(), Self::Error> {
        if let Some(shell) = self.shells.get(&id) {
            let _ = shell.send(data.to_vec());
        }
        Ok(())
    }

    async fn subsystem_request(
        &mut self,
        id: ChannelId,
        name: &str,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        match self.channels.remove(&id) {
            Some(channel) if name == "sftp" => {
                session.channel_success(id)?;
                tokio::spawn(run_sftp(channel, self.options.delay));
            }
            _ => session.channel_failure(id)?,
        }
        Ok(())
    }
}

fn find(candidates: &[&'static str]) -> Option<&'static Path> {
    candidates
        .iter()
        .copied()
        .map(Path::new)
        .find(|path| path.exists())
}

fn prepare(program: &Path) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    // The MSYS runtime used by Git for Windows lives in usr/bin.
    if let Some(root) = program.ancestors().find(|path| path.ends_with("usr")) {
        let inherited = std::env::var("PATH").unwrap_or_default();
        let separator = if cfg!(windows) { ';' } else { ':' };
        let binaries = root.join("bin");
        command.env(
            "PATH",
            format!("{}{separator}{inherited}", binaries.display()),
        );
    }
    command
}

fn spawn(program: &Path, arguments: &[&str]) -> Child {
    Command::from(prepare(program))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true)
        .spawn()
        .unwrap()
}

async fn run_sftp(channel: Channel<Msg>, delay: Option<Duration>) {
    let program = find(SFTP_SERVERS).expect("the tests need the OpenSSH sftp-server");
    let mut child = spawn(program, &[]);
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let (mut reader, mut writer) = tokio::io::split(channel.into_stream());
    let upstream = async {
        let mut buffer = vec![0; 32 * 1024];
        while let Ok(count @ 1..) = reader.read(&mut buffer).await {
            if stdin.write_all(&buffer[..count]).await.is_err() {
                break;
            }
            if let Some(delay) = delay {
                tokio::time::sleep(delay).await;
            }
        }
    };
    let downstream = async {
        let mut buffer = vec![0; 32 * 1024];
        while let Ok(count @ 1..) = stdout.read(&mut buffer).await {
            if writer.write_all(&buffer[..count]).await.is_err() {
                break;
            }
            if let Some(delay) = delay {
                tokio::time::sleep(delay).await;
            }
        }
    };
    tokio::select! {
        () = upstream => {}
        () = downstream => {}
    }
}

async fn run_command(command: String, id: ChannelId, handle: russh::server::Handle) {
    let shell = find(SHELLS).expect("the tests need a POSIX shell");
    let output = Command::from(prepare(shell))
        .args(["-c", &command])
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output()
        .await
        .unwrap();
    let _ = handle.data(id, output.stdout).await;
    let _ = handle.extended_data(id, 1, output.stderr).await;
    let status = output.status.code().unwrap_or(-1).cast_unsigned();
    let _ = handle.exit_status_request(id, status).await;
    let _ = handle.close(id).await;
}

async fn run_echo(
    id: ChannelId,
    handle: russh::server::Handle,
    mut inputs: mpsc::UnboundedReceiver<Vec<u8>>,
) {
    while let Some(input) = inputs.recv().await {
        let output = match input.as_slice() {
            FLOOD => vec![b'x'; FLOOD_BYTES],
            b"exit\r" => {
                let _ = handle.exit_status_request(id, 7).await;
                let _ = handle.close(id).await;
                return;
            }
            _ => input,
        };
        if handle.data(id, output).await.is_err() {
            return;
        }
    }
}

/// Runs a shell without a pseudo-terminal, doing its line editing here.
async fn run_program(
    program: PathBuf,
    id: ChannelId,
    handle: russh::server::Handle,
    mut inputs: mpsc::UnboundedReceiver<Vec<u8>>,
) {
    let mut child = spawn(
        &program,
        &["-c", INTERACTIVE_SHELL, &program.display().to_string()],
    );
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let output = handle.clone();
    tokio::spawn(async move {
        let mut buffer = vec![0; 32 * 1024];
        while let Ok(count @ 1..) = stdout.read(&mut buffer).await {
            let text = String::from_utf8_lossy(&buffer[..count]).replace('\n', "\r\n");
            if output.data(id, text.into_bytes()).await.is_err() {
                break;
            }
        }
        let _ = output.close(id).await;
    });
    let mut line = Vec::new();
    while let Some(input) = inputs.recv().await {
        for byte in input {
            let echo: &[u8] = match byte {
                b'\r' => {
                    line.push(b'\n');
                    if stdin.write_all(&line).await.is_err() {
                        return;
                    }
                    line.clear();
                    b"\r\n"
                }
                0x7f if line.pop().is_some() => b"\x08 \x08",
                0x7f => b"",
                _ => {
                    line.push(byte);
                    &[byte]
                }
            };
            let _ = handle.data(id, echo.to_vec()).await;
        }
    }
}

/// Translates a local path to the one the SFTP server understands.
pub fn remote_path(path: &Path) -> String {
    let text = path.display().to_string();
    match text.split_once(':') {
        Some((drive, rest)) if cfg!(windows) => {
            format!("/{}{}", drive.to_lowercase(), rest.replace('\\', "/"))
        }
        _ => text,
    }
}
