//! Browsing and transferring against the OpenSSH SFTP server.

#![allow(clippy::unwrap_used, reason = "failing loudly is the point of a test")]

mod common;

use std::{
    cell::Cell,
    fs,
    io::SeekFrom,
    path::{Path, PathBuf},
    time::Duration,
};

use common::{Options, PASSWORD, TestServer, USERNAME, remote_path};
use muelle_core::{
    Error,
    hosts::KnownHosts,
    profile::{AgentAccess, Auth, Profile},
    secret::Secret,
    session::{Files, Session},
    settings::Settings,
    transfer::{Direction, Request, Snapshot, State, TransferQueue},
};
use tokio::{
    io::{AsyncReadExt, AsyncSeekExt},
    sync::mpsc,
    time::timeout,
};
use uuid::Uuid;

const PATIENCE: Duration = Duration::from_secs(30);
/// Slow enough to stop a transfer halfway, however fast the computer is.
const SLOW: Option<Duration> = Some(Duration::from_millis(10));

struct Fixture {
    local: PathBuf,
    remote: PathBuf,
    files: Files,
    settings: Settings,
    queue: TransferQueue,
    changes: mpsc::UnboundedReceiver<Snapshot>,
    _session: Session,
    _directory: tempfile::TempDir,
}

impl Fixture {
    async fn new(delay: Option<Duration>) -> Self {
        Self::with(delay, |_| {}).await
    }

    async fn with(delay: Option<Duration>, change: impl FnOnce(&mut Settings)) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let [local, remote] = ["local", "remote"].map(|name| directory.path().join(name));
        fs::create_dir(&local).unwrap();
        fs::create_dir(&remote).unwrap();

        let server = TestServer::start(Options {
            delay,
            ..Options::default()
        })
        .await;
        let mut settings = Settings::defaults().unwrap();
        settings.transfers.progress_interval_ms = 50;
        change(&mut settings);
        settings.connection.known_hosts_path =
            directory.path().join("known_hosts").display().to_string();
        let profile = Profile {
            id: Uuid::new_v4(),
            name: "test".into(),
            group: String::new(),
            host: server.address.ip().to_string(),
            port: server.address.port(),
            username: USERNAME.into(),
            auth: Auth::Password,
            local_directory: None,
            remote_directory: None,
            agent_access: AgentAccess::Off,
            agent_commands: Vec::new(),
            agent_follows_terminal: false,
        };
        let connect = || {
            let secret = Secret::new(PASSWORD.to_owned());
            Session::connect(profile.clone(), Some(secret), settings.clone())
        };
        if let Err(Error::HostKeyUnknown(key)) = connect().await {
            KnownHosts::new(&settings.connection.known_hosts_path)
                .trust(&key)
                .unwrap();
        }
        let session = connect().await.unwrap();
        let (sender, changes) = mpsc::unbounded_channel();
        Self {
            local,
            remote,
            files: session.files().await.unwrap(),
            queue: TransferQueue::new(settings.transfers.parallel_jobs, move |snapshot| {
                let _ = sender.send(snapshot);
            }),
            settings,
            changes,
            _session: session,
            _directory: directory,
        }
    }

    fn add(&self, direction: Direction, name: &str, overwrite: bool) -> Uuid {
        let (source, destination) = match direction {
            Direction::Upload => (
                self.local.join(name).display().to_string(),
                remote_path(&self.remote),
            ),
            Direction::Download => (
                remote_path(&self.remote.join(name)),
                self.local.display().to_string(),
            ),
        };
        let request = Request {
            direction,
            source,
            destination,
            overwrite,
        };
        self.queue
            .add(
                Uuid::nil(),
                self.files.transfer.clone(),
                request,
                self.settings.transfers.clone(),
            )
            .unwrap()
    }

    async fn wait(&mut self, accept: impl Fn(&Snapshot) -> bool) -> Snapshot {
        timeout(PATIENCE, async {
            loop {
                let change = self.changes.recv().await.unwrap();
                if accept(&change) {
                    return change;
                }
            }
        })
        .await
        .unwrap()
    }

    async fn wait_end(&mut self) -> Snapshot {
        self.wait(|change| matches!(change.state, State::Completed | State::Failed))
            .await
    }
}

/// Bytes that reveal any piece that is lost, repeated or out of place.
fn sample(size: usize) -> Vec<u8> {
    (0u64..)
        .flat_map(|n| n.wrapping_mul(0x9E37_79B9_7F4A_7C15).to_le_bytes())
        .take(size)
        .collect()
}

fn names(directory: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(directory)
        .unwrap()
        .map(|item| item.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[tokio::test(flavor = "multi_thread")]
async fn upload_should_copy_the_contents_exactly() {
    let mut fixture = Fixture::new(None).await;
    let contents = sample(9_000_001);
    fs::write(fixture.local.join("data.bin"), &contents).unwrap();
    fixture.add(Direction::Upload, "data.bin", false);
    let end = fixture.wait_end().await;
    assert_eq!(end.state, State::Completed, "{:?}", end.error);
    assert!(fs::read(fixture.remote.join("data.bin")).unwrap() == contents);
    assert_eq!(names(&fixture.remote), ["data.bin"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn download_should_copy_the_contents_exactly() {
    let mut fixture = Fixture::new(None).await;
    let contents = sample(9_000_001);
    fs::write(fixture.remote.join("data.bin"), &contents).unwrap();
    fixture.add(Direction::Download, "data.bin", false);
    let end = fixture.wait_end().await;
    assert_eq!(end.state, State::Completed, "{:?}", end.error);
    assert!(fs::read(fixture.local.join("data.bin")).unwrap() == contents);
    assert_eq!(names(&fixture.local), ["data.bin"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn folder_should_survive_a_round_trip() {
    let mut fixture = Fixture::new(None).await;
    let site = fixture.local.join("site");
    fs::create_dir_all(site.join("assets/empty")).unwrap();
    fs::write(site.join("empty.txt"), "").unwrap();
    for index in 0..40 {
        let name = format!("assets/ñandú {index}.txt");
        fs::write(site.join(name), format!("file {index}")).unwrap();
    }
    fixture.add(Direction::Upload, "site", false);
    let end = fixture.wait_end().await;
    assert_eq!(end.state, State::Completed, "{:?}", end.error);
    assert_eq!((end.files_done, end.files_total), (41, 41));

    fs::rename(&site, fixture.local.join("original")).unwrap();
    fixture.add(Direction::Download, "site", false);
    let end = fixture.wait_end().await;
    assert_eq!(end.state, State::Completed, "{:?}", end.error);
    assert_eq!(names(&site.join("assets")).len(), 41);
    assert_eq!(
        fs::read_to_string(site.join("assets/ñandú 7.txt")).unwrap(),
        "file 7"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn existing_file_should_only_be_replaced_when_allowed() {
    let mut fixture = Fixture::new(None).await;
    fs::write(fixture.local.join("a.txt"), "new").unwrap();
    fs::write(fixture.remote.join("a.txt"), "old").unwrap();
    let id = fixture.add(Direction::Upload, "a.txt", false);
    let end = fixture.wait_end().await;
    assert_eq!(end.error.unwrap().code(), "alreadyExists");
    assert_eq!(
        fs::read_to_string(fixture.remote.join("a.txt")).unwrap(),
        "old"
    );

    let remote = fixture.files.transfer.clone();
    fixture.queue.resume(id, Uuid::nil(), remote, true).unwrap();
    let end = fixture.wait_end().await;
    assert_eq!(end.state, State::Completed, "{:?}", end.error);
    assert_eq!(
        fs::read_to_string(fixture.remote.join("a.txt")).unwrap(),
        "new"
    );
}

async fn pause_and_resume(direction: Direction) {
    // What may be on its way has to be sent again, so keep it small.
    let mut fixture = Fixture::with(SLOW, |settings| {
        settings.transfers.channels = 4;
        settings.transfers.requests_in_flight = 4;
        settings.transfers.buffer_bytes = 65_536;
    })
    .await;
    let contents = sample(12_000_000);
    let (from, to) = match direction {
        Direction::Upload => (fixture.local.clone(), fixture.remote.clone()),
        Direction::Download => (fixture.remote.clone(), fixture.local.clone()),
    };
    fs::write(from.join("big.bin"), &contents).unwrap();
    let id = fixture.add(direction, "big.bin", false);
    fixture.wait(|change| change.bytes_done > 6_000_000).await;
    fixture.queue.pause(id).unwrap();
    let paused = fixture.wait(|change| change.state == State::Paused).await;
    assert!(paused.bytes_done < paused.bytes_total);
    assert!(!to.join("big.bin").exists());

    let remote = fixture.files.transfer.clone();
    fixture
        .queue
        .resume(id, Uuid::nil(), remote, false)
        .unwrap();
    // The first changes still show how far it was before.
    let restart = Cell::new(u64::MAX);
    let end = fixture
        .wait(|change| {
            if change.state == State::Running && change.bytes_done > 0 {
                restart.set(restart.get().min(change.bytes_done));
            }
            matches!(change.state, State::Completed | State::Failed)
        })
        .await;
    assert!(restart.get() > 1_000_000, "it started over");
    assert_eq!(end.state, State::Completed, "{:?}", end.error);
    assert_eq!(end.bytes_done, end.bytes_total);
    assert!(fs::read(to.join("big.bin")).unwrap() == contents);
}

#[tokio::test(flavor = "multi_thread")]
async fn paused_upload_should_continue_where_it_was() {
    pause_and_resume(Direction::Upload).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn paused_download_should_continue_where_it_was() {
    pause_and_resume(Direction::Download).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_should_leave_nothing_behind() {
    let mut fixture = Fixture::new(SLOW).await;
    fs::write(fixture.local.join("big.bin"), sample(12_000_000)).unwrap();
    let id = fixture.add(Direction::Upload, "big.bin", false);
    fixture.wait(|change| change.bytes_done > 1_000_000).await;
    fixture.queue.cancel(id).unwrap();
    timeout(PATIENCE, async {
        while !names(&fixture.remote).is_empty() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_directory_should_support_everyday_operations() {
    let fixture = Fixture::new(None).await;
    let directory = remote_path(&fixture.remote);
    let browse = &fixture.files.browse;
    fs::create_dir_all(fixture.remote.join("old/nested")).unwrap();
    fs::write(fixture.remote.join("old/nested/file"), "x").unwrap();

    browse.create_directory(&directory, "new").await.unwrap();
    browse.rename(&directory, "old", "older").await.unwrap();
    let listing = browse.list(&directory).await.unwrap();
    let listed: Vec<_> = listing.entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(listed, ["new", "older"]);

    let targets = ["new".to_owned(), "older".to_owned()];
    browse.delete(&directory, &targets).await.unwrap();
    assert_eq!(names(&fixture.remote), Vec::<String>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn remote_names_with_separators_should_be_rejected() {
    let fixture = Fixture::new(None).await;
    let directory = remote_path(&fixture.remote);
    let result = fixture
        .files
        .browse
        .delete(&directory, &["../local".to_owned()])
        .await;
    assert_eq!(result.unwrap_err().code(), "invalidName");
}

#[tokio::test]
async fn export_should_list_directories_before_their_contents() {
    let fixture = Fixture::new(None).await;
    fs::create_dir_all(fixture.remote.join("site/css")).unwrap();
    fs::write(fixture.remote.join("site/css/main.css"), "body {}").unwrap();

    let sources = [remote_path(&fixture.remote.join("site"))];
    let exported = fixture.files.transfer.export(&sources).await.unwrap();

    let paths: Vec<_> = exported.iter().map(|item| item.path.clone()).collect();
    let site = Path::new("site");
    assert_eq!(
        paths,
        [
            site.to_owned(),
            site.join("css"),
            site.join("css").join("main.css")
        ]
    );
}

#[tokio::test]
async fn exported_file_should_be_readable_from_the_middle() {
    let fixture = Fixture::new(None).await;
    fs::write(fixture.remote.join("notes.txt"), "0123456789").unwrap();

    let path = remote_path(&fixture.remote.join("notes.txt"));
    let mut file = fixture.files.transfer.read(&path).await.unwrap();
    file.seek(SeekFrom::Start(4)).await.unwrap();
    let mut rest = String::new();
    file.read_to_string(&mut rest).await.unwrap();

    assert_eq!(rest, "456789");
}

#[tokio::test]
async fn fingerprint_should_be_missing_for_a_deleted_file() {
    let fixture = Fixture::new(None).await;
    let path = remote_path(&fixture.remote.join("gone.txt"));
    assert_eq!(fixture.files.browse.fingerprint(&path).await.unwrap(), None);
}
