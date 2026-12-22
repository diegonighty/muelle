//! A queue of resumable uploads and downloads.
//!
//! Files are written next to their destination under a temporary name and moved
//! into place once complete, so an interrupted transfer never leaves a truncated
//! file behind.

mod copy;
pub(crate) mod plan;
mod stripes;

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

use futures::{StreamExt, TryStreamExt, stream};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, Semaphore};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use self::{plan::Plan, stripes::Stripes};
use crate::{Error, Result, fingerprint::Fingerprint, remote::RemoteFs, settings::Transfers};

/// Weight of the newest sample in the displayed speed.
const SPEED_SMOOTHING: f64 = 0.3;

/// Which way the data goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Direction {
    /// From this computer to the server.
    Upload,
    /// From the server to this computer.
    Download,
}

/// What to transfer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    /// Which way the data goes.
    pub direction: Direction,
    /// Path of the file or directory to copy.
    pub source: String,
    /// Directory that will contain the copy.
    pub destination: String,
    /// Whether existing files may be replaced and existing folders merged.
    #[serde(default)]
    pub overwrite: bool,
}

/// Where a transfer is in its life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    /// Waiting for a free slot.
    Queued,
    /// Copying.
    Running,
    /// Stopped by the user. Can be resumed.
    Paused,
    /// Finished successfully.
    Completed,
    /// Stopped by an error. Can be resumed.
    Failed,
    /// Abandoned by the user.
    Cancelled,
}

/// The visible status of a transfer.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    /// Unique identifier.
    pub id: Uuid,
    /// Session it belongs to.
    pub session: Uuid,
    /// What was asked for.
    #[serde(flatten)]
    pub request: Request,
    /// Name of the file or directory.
    pub name: String,
    /// Where it is in its life.
    pub state: State,
    /// Bytes already copied.
    pub bytes_done: u64,
    /// Bytes in total, once known.
    pub bytes_total: u64,
    /// Files already copied.
    pub files_done: usize,
    /// Files in total, once known.
    pub files_total: usize,
    /// Links to directories and special files that were left out.
    pub skipped: usize,
    /// Current speed.
    pub bytes_per_second: f64,
    /// Why it failed.
    pub error: Option<Error>,
}

/// Runs transfers, a few at a time.
#[derive(Clone)]
pub struct TransferQueue {
    inner: Arc<Inner>,
}

struct Inner {
    slots: Semaphore,
    jobs: Mutex<Vec<Arc<Job>>>,
    on_change: Box<dyn Fn(Snapshot) + Send + Sync>,
}

struct Job {
    id: Uuid,
    name: String,
    settings: Transfers,
    bytes: AtomicU64,
    files: AtomicUsize,
    status: Mutex<Status>,
    changed: Notify,
    /// Held for as long as the job is running.
    work: tokio::sync::Mutex<Work>,
}

struct Status {
    session: Uuid,
    remote: RemoteFs,
    request: Request,
    state: State,
    error: Option<Error>,
    bytes_total: u64,
    files_total: usize,
    skipped: usize,
    speed: f64,
    sample: (Instant, u64),
    stop: CancellationToken,
}

#[derive(Default)]
struct Work {
    plan: Option<Arc<Plan>>,
    /// Whether the destination directories were created by this job.
    prepared: bool,
    /// Sizes of the finished files, by position in the plan.
    finished: Mutex<HashMap<usize, u64>>,
    /// Unfinished temporary files created by this job.
    partials: Mutex<HashMap<String, Partial>>,
}

/// A temporary file that is not complete.
struct Partial {
    /// The source it was being copied from.
    source: Fingerprint,
    /// What has been uploaded. Downloads are written in order.
    stripes: Option<Arc<Stripes>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    // The data is plain values that are valid after any panic.
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl TransferQueue {
    /// Creates an empty queue. `on_change` is called for every visible change
    /// and must not block.
    #[must_use]
    pub fn new(parallel_jobs: usize, on_change: impl Fn(Snapshot) + Send + Sync + 'static) -> Self {
        Self {
            inner: Arc::new(Inner {
                slots: Semaphore::new(parallel_jobs),
                jobs: Mutex::default(),
                on_change: Box::new(on_change),
            }),
        }
    }

    /// Adds a transfer and starts it as soon as there is a free slot.
    pub fn add(
        &self,
        session: Uuid,
        remote: RemoteFs,
        request: Request,
        settings: Transfers,
    ) -> Result<Uuid> {
        let job = Arc::new(Job {
            id: Uuid::new_v4(),
            name: plan::source_name(&request)?,
            settings,
            bytes: AtomicU64::new(0),
            files: AtomicUsize::new(0),
            status: Mutex::new(Status {
                session,
                remote,
                request,
                state: State::Queued,
                error: None,
                bytes_total: 0,
                files_total: 0,
                skipped: 0,
                speed: 0.0,
                sample: (Instant::now(), 0),
                stop: CancellationToken::new(),
            }),
            changed: Notify::new(),
            work: tokio::sync::Mutex::default(),
        });
        lock(&self.inner.jobs).push(Arc::clone(&job));
        let id = job.id;
        self.start(job);
        Ok(id)
    }

    /// Returns every transfer, oldest first.
    #[must_use]
    pub fn list(&self) -> Vec<Snapshot> {
        lock(&self.inner.jobs)
            .iter()
            .map(|job| job.snapshot())
            .collect()
    }

    /// Waits until a transfer completes, fails or is cancelled.
    pub async fn finished(&self, id: Uuid) -> Result<Snapshot> {
        let job = self.find(id)?;
        loop {
            // Listen before looking, so that no change is missed.
            let mut changed = std::pin::pin!(job.changed.notified());
            changed.as_mut().enable();
            let snapshot = job.snapshot();
            if matches!(
                snapshot.state,
                State::Completed | State::Failed | State::Cancelled
            ) {
                return Ok(snapshot);
            }
            changed.await;
        }
    }

    /// Stops a transfer, keeping what was already copied.
    pub fn pause(&self, id: Uuid) -> Result<()> {
        let job = self.find(id)?;
        if job.stop_with(State::Paused, &[State::Queued, State::Running]) {
            self.notify(&job);
        }
        Ok(())
    }

    /// Continues a paused or failed transfer, possibly over a new session.
    pub fn resume(&self, id: Uuid, session: Uuid, remote: RemoteFs, overwrite: bool) -> Result<()> {
        let job = self.find(id)?;
        {
            let mut status = lock(&job.status);
            if !matches!(status.state, State::Paused | State::Failed) {
                return Ok(());
            }
            status.session = session;
            status.remote = remote;
            status.request.overwrite |= overwrite;
            status.state = State::Queued;
            status.error = None;
            status.stop = CancellationToken::new();
        }
        self.start(job);
        Ok(())
    }

    /// Abandons a transfer and deletes its temporary files.
    pub fn cancel(&self, id: Uuid) -> Result<()> {
        let job = self.find(id)?;
        let cancellable = [State::Queued, State::Running, State::Paused, State::Failed];
        if job.stop_with(State::Cancelled, &cancellable) {
            self.notify(&job);
            tokio::spawn(async move { job.discard_partials().await });
        }
        Ok(())
    }

    /// Forgets completed and cancelled transfers.
    pub fn clear_finished(&self) {
        lock(&self.inner.jobs)
            .retain(|job| !matches!(lock(&job.status).state, State::Completed | State::Cancelled));
    }

    fn find(&self, id: Uuid) -> Result<Arc<Job>> {
        lock(&self.inner.jobs)
            .iter()
            .find(|job| job.id == id)
            .cloned()
            .ok_or_else(|| Error::NotFound(id.to_string()))
    }

    fn notify(&self, job: &Job) {
        job.changed.notify_waiters();
        (self.inner.on_change)(job.snapshot());
    }

    fn start(&self, job: Arc<Job>) {
        self.notify(&job);
        let queue = self.clone();
        let stop = lock(&job.status).stop.clone();
        tokio::spawn(async move {
            tokio::select! {
                // The owner of the stop signal already updated the state.
                () = stop.cancelled() => {}
                () = queue.run(&job, &stop) => {}
            }
        });
    }

    async fn run(&self, job: &Job, stop: &CancellationToken) {
        let Ok(_slot) = self.inner.slots.acquire().await else {
            return;
        };
        let mut work = job.work.lock().await;
        if !job.begin(stop) {
            return;
        }
        self.notify(job);
        let result = tokio::select! {
            result = job.transfer(&mut work) => result,
            never = self.report_progress(job) => match never {},
        };
        job.finish(stop, result);
        self.notify(job);
    }

    async fn report_progress(&self, job: &Job) -> std::convert::Infallible {
        let mut ticks =
            tokio::time::interval(Duration::from_millis(job.settings.progress_interval_ms));
        loop {
            ticks.tick().await;
            job.measure_speed();
            self.notify(job);
        }
    }
}

impl Job {
    fn snapshot(&self) -> Snapshot {
        let status = lock(&self.status);
        Snapshot {
            id: self.id,
            session: status.session,
            request: status.request.clone(),
            name: self.name.clone(),
            state: status.state,
            bytes_done: self.bytes.load(Ordering::Relaxed),
            bytes_total: status.bytes_total,
            files_done: self.files.load(Ordering::Relaxed),
            files_total: status.files_total,
            skipped: status.skipped,
            bytes_per_second: if status.state == State::Running {
                status.speed
            } else {
                0.0
            },
            error: status.error.clone(),
        }
    }

    fn stop_with(&self, state: State, allowed: &[State]) -> bool {
        let mut status = lock(&self.status);
        let changes = allowed.contains(&status.state);
        if changes {
            status.state = state;
            status.stop.cancel();
        }
        changes
    }

    fn begin(&self, stop: &CancellationToken) -> bool {
        let mut status = lock(&self.status);
        if stop.is_cancelled() {
            return false;
        }
        status.state = State::Running;
        status.speed = 0.0;
        true
    }

    fn finish(&self, stop: &CancellationToken, result: Result<()>) {
        let mut status = lock(&self.status);
        if stop.is_cancelled() {
            return;
        }
        match result {
            Ok(()) => status.state = State::Completed,
            Err(error) => {
                status.state = State::Failed;
                status.error = Some(error);
            }
        }
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "a displayed speed does not need 52 bits of precision"
    )]
    fn measure_speed(&self) {
        let now = Instant::now();
        let bytes = self.bytes.load(Ordering::Relaxed);
        let mut status = lock(&self.status);
        let (then, before) = std::mem::replace(&mut status.sample, (now, bytes));
        let elapsed = now.duration_since(then).as_secs_f64();
        if elapsed > 0.0 {
            let current = bytes.saturating_sub(before) as f64 / elapsed;
            status.speed = if status.speed > 0.0 {
                SPEED_SMOOTHING.mul_add(current - status.speed, status.speed)
            } else {
                current
            };
        }
    }

    async fn transfer(&self, work: &mut Work) -> Result<()> {
        let (remote, request) = {
            let status = lock(&self.status);
            (status.remote.clone(), status.request.clone())
        };
        let plan = if let Some(plan) = &work.plan {
            Arc::clone(plan)
        } else {
            let plan = Arc::new(plan::build(&remote, &request, &self.name).await?);
            work.plan = Some(Arc::clone(&plan));
            plan
        };
        {
            let finished = lock(&work.finished);
            let done = finished.values().sum();
            self.files.store(finished.len(), Ordering::Relaxed);
            self.bytes.store(done, Ordering::Relaxed);
            let mut status = lock(&self.status);
            status.bytes_total = plan.bytes;
            status.files_total = plan.files.len();
            status.skipped = plan.skipped;
            status.sample = (Instant::now(), done);
        }
        // Opening more channels takes a while, so there has to be enough to do.
        let is_large = plan.bytes > self.settings.window() || plan.files.len() > 1;
        let channels = if is_large {
            remote.channels().await
        } else {
            vec![remote]
        };
        let mut copier = copy::Copier {
            large_files: Semaphore::new(channels.len()),
            channels,
            next_channel: AtomicUsize::new(0),
            total: plan.bytes,
            fresh: false,
            settings: &self.settings,
            direction: request.direction,
            overwrite: request.overwrite,
            progress: &self.bytes,
            partials: &work.partials,
        };
        if !work.prepared {
            copier.fresh = copier.create_directories(&plan.directories).await?;
            work.prepared = true;
        }
        let work = &*work;
        let at_once = copier.channels.len() * self.settings.files_per_channel;
        let pending = plan
            .files
            .iter()
            .enumerate()
            .filter(|(index, _)| !lock(&work.finished).contains_key(index))
            .map(Ok);
        stream::iter(pending)
            .into_stream()
            .try_for_each_concurrent(at_once, |(index, file)| {
                let copier = &copier;
                let finished = &work.finished;
                async move {
                    let size = copier.copy(file).await?;
                    lock(finished).insert(index, size);
                    self.files.fetch_add(1, Ordering::Relaxed);
                    Ok(())
                }
            })
            .await
    }

    async fn discard_partials(&self) {
        // Waits for the running copy to let go of its files.
        let work = self.work.lock().await;
        let partials: Vec<_> = lock(&work.partials).drain().map(|(path, _)| path).collect();
        let (remote, direction) = {
            let status = lock(&self.status);
            (status.remote.clone(), status.request.direction)
        };
        stream::iter(partials)
            .for_each(|path| {
                let remote = &remote;
                async move {
                    let removed = match direction {
                        Direction::Upload => remote.delete_file(path.clone()).await,
                        Direction::Download => tokio::fs::remove_file(&path)
                            .await
                            .map_err(|error| Error::from_io(&error, path.as_ref())),
                    };
                    if let Err(error) = removed {
                        tracing::warn!(%error, "could not delete a partial file");
                    }
                }
            })
            .await;
    }
}
