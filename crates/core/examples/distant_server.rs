//! Measures transfers with a server that is far away.
//!
//! `cargo run --release -p muelle-core --example distant_server -- 200 1000`
//!
//! The first number is the time, in milliseconds, that data takes to go and come
//! back. The second one is the bandwidth, in megabytes per second. Names of tests
//! (large, medium, small) can follow, to run only those.

#![allow(clippy::unwrap_used, reason = "failing loudly is enough here")]

#[path = "../tests/common/mod.rs"]
mod common;

use std::{
    fs,
    net::SocketAddr,
    path::Path,
    time::{Duration, Instant},
};

use common::{KNOWN_USERNAME, Options, TestServer, remote_path};
use muelle_core::{
    Error,
    hosts::KnownHosts,
    profile::{AgentAccess, Auth, Profile},
    session::Session,
    settings::Settings,
    transfer::{Direction, Request, State, TransferQueue},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{
        TcpListener, TcpStream,
        tcp::{OwnedReadHalf, OwnedWriteHalf},
    },
    sync::mpsc,
};
use uuid::Uuid;

const LARGE_FILE: usize = 100_000_000;
const MEDIUM_FILES: usize = 24;
const MEDIUM_FILE: usize = 8_000_000;
const SMALL_FILES: usize = 300;
const SMALL_FILE: usize = 10_000;
const FILES_PER_FOLDER: usize = 15;

#[tokio::main]
async fn main() {
    let mut numbers = std::env::args()
        .skip(1)
        .filter_map(|text| text.parse().ok());
    let only: Vec<String> = std::env::args().skip(3).collect();
    let round_trip = Duration::from_millis(numbers.next().unwrap_or(200));
    let bandwidth = numbers.next().unwrap_or(1000) * 1_000_000;
    let server = TestServer::start(Options::default()).await;
    let address = distant(server.address, round_trip / 2, bandwidth).await;

    let directory = tempfile::tempdir().unwrap();
    let [local, remote, back] = ["local", "remote", "back"].map(|name| directory.path().join(name));
    for folder in [&local, &remote, &back] {
        fs::create_dir(folder).unwrap();
    }
    fs::write(local.join("large"), vec![7; LARGE_FILE]).unwrap();
    fs::create_dir(local.join("medium")).unwrap();
    for index in 0..MEDIUM_FILES {
        let path = local.join("medium").join(index.to_string());
        fs::write(path, vec![7; MEDIUM_FILE]).unwrap();
    }
    for index in 0..SMALL_FILES {
        let folder = local.join(format!("small/{}", index / FILES_PER_FOLDER));
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(index.to_string()), vec![7; SMALL_FILE]).unwrap();
    }

    let mut settings = Settings::defaults().unwrap();
    settings.connection.known_hosts_path =
        directory.path().join("known_hosts").display().to_string();
    let session = connect(address, &settings).await;
    let files = session.files().await.unwrap();
    let queue = TransferQueue::new(settings.transfers.parallel_jobs, |_| {});

    for name in ["large", "medium", "small"] {
        if !only.is_empty() && !only.iter().any(|wanted| wanted == name) {
            continue;
        }
        for direction in [Direction::Upload, Direction::Download] {
            let (source, destination) = match direction {
                Direction::Upload => (local.join(name).display().to_string(), remote_path(&remote)),
                Direction::Download => {
                    (remote_path(&remote.join(name)), back.display().to_string())
                }
            };
            let request = Request {
                direction,
                source,
                destination,
                overwrite: false,
            };
            let start = Instant::now();
            let id = queue
                .add(
                    Uuid::nil(),
                    files.transfer.clone(),
                    request,
                    settings.transfers.clone(),
                )
                .unwrap();
            let end = queue.finished(id).await.unwrap();
            let seconds = start.elapsed().as_secs_f64();
            assert_eq!(end.state, State::Completed, "{:?}", end.error);
            let speed = f64::from(u32::try_from(end.bytes_total).unwrap()) / seconds / 1e6;
            println!(
                "{name} {direction:?}: {seconds:.1} s, {speed:.1} MB/s, {} files",
                end.files_total
            );
        }
        assert!(same(&local.join(name), &back.join(name)), "{name} differs");
    }
}

async fn connect(address: SocketAddr, settings: &Settings) -> Session {
    let profile = Profile {
        id: Uuid::new_v4(),
        name: "distant".into(),
        group: String::new(),
        host: address.ip().to_string(),
        port: address.port(),
        username: KNOWN_USERNAME.into(),
        auth: Auth::None,
        local_directory: None,
        remote_directory: None,
        agent_access: AgentAccess::Off,
        agent_commands: Vec::new(),
        agent_follows_terminal: false,
    };
    let connect = || Session::connect(profile.clone(), None, settings.clone());
    if let Err(Error::HostKeyUnknown(key)) = connect().await {
        KnownHosts::new(&settings.connection.known_hosts_path)
            .trust(&key)
            .unwrap();
    }
    connect().await.unwrap()
}

fn same(one: &Path, other: &Path) -> bool {
    if one.is_file() {
        return fs::read(one).unwrap() == fs::read(other).unwrap();
    }
    fs::read_dir(one).unwrap().all(|item| {
        let name = item.unwrap().file_name();
        same(&one.join(&name), &other.join(&name))
    })
}

/// Listens on another address, and delivers everything later in both ways.
async fn distant(server: SocketAddr, delay: Duration, bandwidth: u64) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((client, _)) = listener.accept().await {
            let server = TcpStream::connect(server).await.unwrap();
            client.set_nodelay(true).unwrap();
            server.set_nodelay(true).unwrap();
            let (client_reader, client_writer) = client.into_split();
            let (server_reader, server_writer) = server.into_split();
            tokio::spawn(relay(client_reader, server_writer, delay, bandwidth));
            tokio::spawn(relay(server_reader, client_writer, delay, bandwidth));
        }
    });
    address
}

async fn relay(mut from: OwnedReadHalf, mut to: OwnedWriteHalf, delay: Duration, bandwidth: u64) {
    let (sender, mut travelling) = mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
    tokio::spawn(async move {
        let mut buffer = vec![0; 65_536];
        let mut free = Instant::now();
        while let Ok(count @ 1..) = from.read(&mut buffer).await {
            let time = Duration::from_nanos(count as u64 * 1_000_000_000 / bandwidth);
            free = free.max(Instant::now()) + time;
            if sender
                .send((free + delay, buffer[..count].to_vec()))
                .is_err()
            {
                break;
            }
        }
    });
    while let Some((arrival, data)) = travelling.recv().await {
        tokio::time::sleep_until(arrival.into()).await;
        if to.write_all(&data).await.is_err() {
            break;
        }
    }
}
