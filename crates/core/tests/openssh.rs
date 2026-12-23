//! Checks against a real OpenSSH server.
//!
//! They are ignored by default and need these variables:
//!
//! - `MUELLE_TEST_PORT`: port on 127.0.0.1
//! - `MUELLE_TEST_USER`: account to use
//! - `MUELLE_TEST_KEY`: private key accepted by the server, without a passphrase
//! - `MUELLE_TEST_KNOWN_HOSTS`: file with the key of the server
//!
//! The account has to be able to use `sudo` without a password.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "failing loudly is the point of a test"
)]

use std::{fs, time::Duration};

use muelle_core::{
    exec::{Limits, Output},
    paths,
    profile::{AgentAccess, Auth, Profile},
    session::Session,
    settings::Settings,
    terminal::{
        Event, Size, Terminal,
        account::{Account, Occupant},
    },
    transfer::{Direction, Request, State, TransferQueue},
};
use tokio::{
    sync::mpsc,
    time::{Instant, timeout},
};
use uuid::Uuid;

const PATIENCE: Duration = Duration::from_secs(60);
const LIMITS: Limits = Limits {
    timeout: PATIENCE,
    max_output_bytes: 65_536,
};

fn variable(name: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| panic!("{name} is not set"))
}

async fn connect() -> Session {
    let mut settings = Settings::defaults().unwrap();
    settings.connection.known_hosts_path = variable("MUELLE_TEST_KNOWN_HOSTS");
    let profile = Profile {
        id: Uuid::new_v4(),
        name: "openssh".to_owned(),
        group: String::new(),
        host: "127.0.0.1".to_owned(),
        port: variable("MUELLE_TEST_PORT").parse().unwrap(),
        username: variable("MUELLE_TEST_USER"),
        auth: Auth::Key {
            path: variable("MUELLE_TEST_KEY"),
        },
        local_directory: None,
        remote_directory: None,
        agent_access: AgentAccess::Off,
        agent_commands: Vec::new(),
        agent_follows_terminal: false,
    };
    Session::connect(profile, None, settings).await.unwrap()
}

async fn run(session: &Session, command: &str) -> Output {
    session.run(command, LIMITS).await.unwrap()
}

#[tokio::test]
#[ignore = "needs a real server"]
async fn terminal_should_have_the_requested_size() {
    let session = connect().await;
    let (sender, mut events) = mpsc::unbounded_channel();
    let size = Size {
        columns: 91,
        rows: 33,
    };
    let terminal = session
        .open_terminal(size, move |event| {
            let _ = sender.send(event);
        })
        .await
        .unwrap();
    terminal.write(b"stty size; exit 5\r".to_vec()).unwrap();

    let mut output = Vec::new();
    let status = loop {
        match timeout(PATIENCE, events.recv()).await.unwrap().unwrap() {
            Event::Output(data) => {
                terminal.acknowledge(data.len());
                output.extend(data);
            }
            Event::Closed { status } => break status,
        }
    };
    let output = String::from_utf8_lossy(&output);
    assert!(output.contains("33 91"), "{output}");
    assert_eq!(status, Some(5));
}

#[tokio::test]
#[ignore = "needs a real server"]
async fn timed_out_command_should_be_killed() {
    let session = connect().await;
    let limits = Limits {
        timeout: Duration::from_millis(500),
        ..LIMITS
    };
    let marker = "sleep 98.7654";
    assert!(session.run(marker, limits).await.is_err());
    tokio::time::sleep(Duration::from_millis(500)).await;
    // The brackets keep this command from finding itself.
    let left = run(&session, "pgrep -fc 'sleep 98[.]7654'").await;
    assert_eq!(left.stdout.trim(), "0");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs a real server"]
async fn files_should_survive_a_round_trip() {
    const MEGABYTES: u32 = 512;
    let session = connect().await;
    let files = session.files().await.unwrap();
    let local = tempfile::tempdir().unwrap();
    let remote = run(&session, "mktemp -d").await.stdout.trim().to_owned();
    let source = local.path().join("big file.bin");
    let contents: Vec<u8> = (0..=250)
        .cycle()
        .take(MEGABYTES as usize * 1_048_576)
        .collect();
    fs::write(&source, &contents).unwrap();

    let queue = TransferQueue::new(1, |_| {});
    let transfer = async |request: Request| {
        let started = Instant::now();
        let settings = Settings::defaults().unwrap().transfers;
        let id = queue
            .add(Uuid::new_v4(), files.transfer.clone(), request, settings)
            .unwrap();
        let end = timeout(PATIENCE, queue.finished(id))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(end.state, State::Completed, "{:?}", end.error);
        f64::from(MEGABYTES) / started.elapsed().as_secs_f64()
    };

    let upload = transfer(Request {
        direction: Direction::Upload,
        source: source.display().to_string(),
        destination: remote.clone(),
        overwrite: false,
    })
    .await;
    fs::remove_file(&source).unwrap();
    let download = transfer(Request {
        direction: Direction::Download,
        source: paths::join_remote(&remote, "big file.bin"),
        destination: local.path().display().to_string(),
        overwrite: false,
    })
    .await;
    run(&session, &format!("rm -r '{remote}'")).await;

    println!("upload {upload:.0} MB/s, download {download:.0} MB/s");
    assert!(fs::read(&source).unwrap() == contents, "contents differ");
}

/// Opens a terminal, types something in it and waits until its user changes.
async fn terminal_as_root(session: &Session, become_root: &str) -> (Terminal, Account) {
    let (sender, mut events) = mpsc::unbounded_channel();
    let size = Size {
        columns: 80,
        rows: 24,
    };
    let terminal = session
        .open_terminal(size, move |event| {
            let _ = sender.send(event);
        })
        .await
        .unwrap();
    // The credit of the terminal is enough for what these tests print.
    tokio::spawn(async move { while events.recv().await.is_some() {} });
    let typist = terminal.typist();
    assert_eq!(session.occupant(&typist).await.unwrap(), Occupant::Login);
    terminal
        .write(format!("{become_root}\r").into_bytes())
        .unwrap();
    let account = timeout(PATIENCE, async {
        loop {
            if let Occupant::Other(account) = session.occupant(&typist).await.unwrap() {
                break account;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(account.uid, 0);
    (terminal, account)
}

#[tokio::test]
#[ignore = "needs a real server"]
async fn typed_commands_should_run_as_the_user_of_the_terminal() {
    let session = connect().await;
    let login = run(&session, "id -u").await.stdout;
    for become_root in ["sudo su -", "sudo -i", "sudo su", "sudo -i sh"] {
        let (terminal, root) = terminal_as_root(&session, become_root).await;
        // Something half-written must not become part of the command.
        terminal.write(b"echo unfinished 'quote".to_vec()).unwrap();
        let typist = terminal.typist();
        let command = "id -u; pwd; echo \"it's\t!! é\" >&2\nprintf '%s' \"$HOME\"; exit 7";
        let (first, second) = tokio::join!(
            session.run_typed(&typist, &root, command, LIMITS),
            session.run_typed(&typist, &root, "seq 20000 | tail -n 1", LIMITS),
        );
        let first = first.unwrap();
        assert_eq!(first.stdout, "0\n/root\nit's\t!! é\n/root", "{become_root}");
        assert_eq!(first.exit_status, Some(7));
        assert_eq!(second.unwrap().stdout, "20000\n");
        // Without the terminal, nothing changes.
        assert_eq!(run(&session, "id -u").await.stdout, login);
    }
}

#[tokio::test]
#[ignore = "needs a real server"]
async fn typed_commands_should_stop_when_they_time_out() {
    let session = connect().await;
    let (terminal, root) = terminal_as_root(&session, "sudo su -").await;
    let typist = terminal.typist();
    let limits = Limits {
        timeout: Duration::from_millis(500),
        ..LIMITS
    };
    let slow = session.run_typed(&typist, &root, "sleep 98.1234", limits);
    assert_eq!(slow.await.unwrap_err().code(), "timeout");
    let next = session.run_typed(&typist, &root, "pgrep -fc 'sleep 98[.]1234'", LIMITS);
    assert_eq!(next.await.unwrap().stdout.trim(), "0");
}

#[tokio::test]
#[ignore = "needs a real server"]
async fn typed_commands_should_notice_the_keyboard_interrupt() {
    let session = connect().await;
    let (terminal, root) = terminal_as_root(&session, "sudo su -").await;
    let typist = terminal.typist();
    let (output, ()) = tokio::join!(
        session.run_typed(&typist, &root, "echo begun; sleep 50", LIMITS),
        async {
            tokio::time::sleep(Duration::from_secs(3)).await;
            terminal.write(b"\x03".to_vec()).unwrap();
        }
    );
    assert_eq!(output.unwrap().exit_status, Some(130));
}

#[tokio::test]
#[ignore = "needs a real server"]
async fn nothing_should_be_typed_in_other_programs_or_users() {
    let session = connect().await;
    let (terminal, root) = terminal_as_root(&session, "sudo su -").await;
    let typist = terminal.typist();
    terminal.write(b"cat > /tmp/typed\r".to_vec()).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(session.occupant(&typist).await.unwrap(), Occupant::Busy);
    let refused = session.run_typed(&typist, &root, "true", LIMITS).await;
    assert_eq!(refused.unwrap_err().code(), "terminalBusy");
    terminal.write(b"\x04".to_vec()).unwrap();
    let command = "wc -c < /tmp/typed; rm /tmp/typed";
    let typed = session.run_typed(&typist, &root, command, LIMITS).await;
    assert_eq!(typed.unwrap().stdout.trim(), "0");

    terminal.write(b"exit\r".to_vec()).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let refused = session.run_typed(&typist, &root, "true", LIMITS).await;
    assert_eq!(refused.unwrap_err().code(), "terminalBusy");
    assert_eq!(session.occupant(&typist).await.unwrap(), Occupant::Login);
}
