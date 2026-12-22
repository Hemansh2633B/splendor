//! Bounded Asynchronous CPU-Worker Job Scheduler (`Section 10`, `docs/ARCHITECTURE.md` §7).
//!
//! Heavy work runs on `tokio::task::spawn_blocking`, bounded by a concurrency semaphore, a
//! queue limit, wall-clock timeouts and cooperative cancellation flags.
//!
//! Job records live in the shared store, so any process can observe and cancel them. Every
//! transition is an atomic read-modify-write that never overwrites a terminal state. The owning
//! process heartbeats its unfinished jobs; a job whose heartbeat stopped is reported as `FAILED`
//! instead of staying `QUEUED` or `RUNNING` forever.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use chrono::Utc;
use rustc_hash::FxHashMap;
use splendor_core::{new_id, ErrorCode, SplendorError};
use splendor_security::ResourceLimits;
use splendor_storage::{JobRecord, JobState, SplendorStore};
use tokio::runtime::Handle;
use tokio::sync::{Notify, Semaphore};
use tokio::time::{Interval, MissedTickBehavior};

/// How often the owning process refreshes `updated_at` and looks for cancel requests.
const HEARTBEAT: Duration = Duration::from_secs(2);
/// An unfinished job not refreshed for this long has lost its owner.
const ABANDONED_AFTER_SECS: i64 = 60;

/// Cooperative cancellation token passed to heavy worker closures.
#[derive(Clone, Default)]
pub struct CancellationFlag(Arc<AtomicBool>);

impl CancellationFlag {
    pub fn new() -> Self {
        Self(Arc::new(AtomicBool::new(false)))
    }

    pub fn request_cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

pub struct JobScheduler {
    shared: Arc<Shared>,
    limits: ResourceLimits,
    semaphore: Arc<Semaphore>,
}

struct Shared {
    store: Arc<SplendorStore>,
    /// Jobs reserved or running in this process.
    active: Mutex<FxHashMap<String, CancellationFlag>>,
    idle: Notify,
}

/// A job with reserved queue capacity that has not started. Persist [`PreparedJob::record`]
/// (typically in the same transaction as the request that asked for it), then pass the value to
/// [`JobScheduler::start`]. Dropping it releases the reservation.
pub struct PreparedJob {
    pub record: JobRecord,
    reservation: Reservation,
    flag: CancellationFlag,
    runtime: Handle,
}

struct Reservation {
    shared: Arc<Shared>,
    job_id: String,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.shared.active().remove(&self.job_id);
        self.shared.idle.notify_waiters();
    }
}

impl JobScheduler {
    pub fn new(store: Arc<SplendorStore>, limits: ResourceLimits) -> Self {
        let max_parallel = limits.max_parallel_jobs.max(1);
        Self {
            shared: Arc::new(Shared {
                store,
                active: Mutex::new(FxHashMap::default()),
                idle: Notify::new(),
            }),
            limits,
            semaphore: Arc::new(Semaphore::new(max_parallel)),
        }
    }

    /// Reserve capacity for a new `QUEUED` job.
    pub fn prepare(
        &self,
        job_type: impl Into<String>,
        scene_id: impl Into<String>,
        branch_id: Option<String>,
        input_scene_version: impl Into<String>,
    ) -> Result<PreparedJob, SplendorError> {
        let runtime = Handle::try_current().map_err(|_| {
            SplendorError::invalid_argument("Job submission requires an active Tokio runtime")
        })?;
        let job_id = new_id("job");
        let now = Utc::now();
        let flag = CancellationFlag::new();
        {
            let mut active = self.shared.active();
            let capacity = self.limits.max_parallel_jobs.max(1) + self.limits.max_queued_jobs;
            if active.len() >= capacity {
                return Err(SplendorError::new(
                    ErrorCode::ResourceLimitExceeded,
                    format!(
                        "Job queue is full ({} unfinished jobs); retry when some have finished.",
                        active.len()
                    ),
                ));
            }
            active.insert(job_id.clone(), flag.clone());
        }
        Ok(PreparedJob {
            record: JobRecord {
                job_id: job_id.clone(),
                job_type: job_type.into(),
                scene_id: scene_id.into(),
                branch_id,
                input_scene_version: input_scene_version.into(),
                state: JobState::Queued,
                progress_percent: 0.0,
                stage: "queued".to_string(),
                created_at: now,
                updated_at: now,
                execution_time_ms: 0,
                output: None,
                error: None,
            },
            reservation: Reservation {
                shared: Arc::clone(&self.shared),
                job_id,
            },
            flag,
            runtime,
        })
    }

    /// Run a prepared job whose record is already persisted. `timeout_override_ms` bounds both
    /// the wait for a worker slot and the execution, and cannot exceed the configured maximum.
    pub fn start<F>(&self, job: PreparedJob, timeout_override_ms: Option<u64>, worker: F)
    where
        F: FnOnce(CancellationFlag) -> Result<serde_json::Value, SplendorError> + Send + 'static,
    {
        let timeout = Duration::from_millis(
            timeout_override_ms
                .unwrap_or(self.limits.max_job_timeout_ms)
                .min(self.limits.max_job_timeout_ms)
                .max(50),
        );
        let PreparedJob {
            reservation,
            flag,
            runtime,
            ..
        } = job;
        let semaphore = Arc::clone(&self.semaphore);
        runtime.spawn(drive(reservation, flag, semaphore, timeout, worker));
    }

    /// Submit an asynchronous CPU-bound job (`QUEUED -> RUNNING -> SUCCEEDED / FAILED / CANCELLED / TIMED_OUT`).
    pub fn submit<F>(
        &self,
        job_type: impl Into<String>,
        scene_id: impl Into<String>,
        branch_id: Option<String>,
        input_scene_version: impl Into<String>,
        timeout_override_ms: Option<u64>,
        worker: F,
    ) -> Result<JobRecord, SplendorError>
    where
        F: FnOnce(CancellationFlag) -> Result<serde_json::Value, SplendorError> + Send + 'static,
    {
        let job = self.prepare(job_type, scene_id, branch_id, input_scene_version)?;
        let record = job.record.clone();
        self.shared.store.upsert_job(&record)?;
        self.start(job, timeout_override_ms, worker);
        Ok(record)
    }

    /// Wait until no job reserved or running in this process remains. One-shot processes call
    /// this before exiting so that the jobs they submitted complete.
    pub async fn wait_idle(&self) {
        loop {
            let notified = self.shared.idle.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if self.shared.active().is_empty() {
                return;
            }
            notified.await;
        }
    }

    /// The job record, with a job whose owning process disappeared resolved to `FAILED`.
    pub fn get(&self, job_id: &str) -> Result<JobRecord, SplendorError> {
        let job = self.shared.store.get_job(job_id)?;
        self.resolve_abandoned(job)
    }

    pub fn list(&self, scene_id: Option<&str>) -> Result<Vec<JobRecord>, SplendorError> {
        self.shared
            .store
            .list_jobs(scene_id)?
            .into_iter()
            .map(|job| self.resolve_abandoned(job))
            .collect()
    }

    /// Cancel a queued job, or ask the owner of a running job (in any process) to stop.
    /// Finished jobs are returned unchanged.
    pub fn request_cancel(&self, job_id: &str) -> Result<JobRecord, SplendorError> {
        let local = self.shared.active().get(job_id).cloned();
        let job = self.shared.store.update_job(job_id, |job| {
            if is_terminal(job.state) {
                return false;
            }
            if local.is_none() && is_abandoned(job) {
                mark_abandoned(job);
                return true;
            }
            if job.state == JobState::Queued {
                job.state = JobState::Cancelled;
                job.stage = "cancelled_before_start".to_string();
                job.updated_at = Utc::now();
            } else {
                // `updated_at` stays the owner's last heartbeat so abandonment stays visible.
                job.state = JobState::CancelRequested;
                job.stage = "cancel_requested".to_string();
            }
            true
        })?;
        if let Some(flag) = local {
            flag.request_cancel();
        }
        Ok(job)
    }

    fn resolve_abandoned(&self, job: JobRecord) -> Result<JobRecord, SplendorError> {
        if !is_abandoned(&job) || self.shared.active().contains_key(&job.job_id) {
            return Ok(job);
        }
        self.shared.store.update_job(&job.job_id, |job| {
            let abandoned = is_abandoned(job);
            if abandoned {
                mark_abandoned(job);
            }
            abandoned
        })
    }
}

impl Shared {
    fn active(&self) -> MutexGuard<'_, FxHashMap<String, CancellationFlag>> {
        // Map operations cannot leave it half-updated, so a poisoned lock is still consistent.
        self.active.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Refresh the job and report whether this process should keep working on it.
    fn heartbeat(&self, job_id: &str, flag: &CancellationFlag) -> bool {
        let job = self.store.update_job(job_id, |job| {
            let alive = !is_terminal(job.state);
            if alive {
                job.updated_at = Utc::now();
            }
            alive
        });
        match job {
            Ok(job) => {
                let stop = is_terminal(job.state) || job.state == JobState::CancelRequested;
                if stop {
                    flag.request_cancel();
                }
                !is_terminal(job.state)
            }
            // A transient storage failure does not stop the job; the next beat retries.
            Err(_) => true,
        }
    }

    /// Apply a final transition unless the job already reached a terminal state.
    fn finish(&self, job_id: &str, transition: impl FnOnce(&mut JobRecord)) {
        // If this write fails the heartbeat stops and the job is later reported as abandoned.
        let _ = self.store.update_job(job_id, |job| {
            if is_terminal(job.state) {
                return false;
            }
            transition(job);
            job.updated_at = Utc::now();
            true
        });
    }
}

/// Drive one job from `QUEUED` to a terminal state.
async fn drive<F>(
    reservation: Reservation,
    flag: CancellationFlag,
    semaphore: Arc<Semaphore>,
    timeout: Duration,
    worker: F,
) where
    F: FnOnce(CancellationFlag) -> Result<serde_json::Value, SplendorError> + Send + 'static,
{
    let shared = Arc::clone(&reservation.shared);
    let job_id = reservation.job_id.clone();
    let mut beat = tokio::time::interval(HEARTBEAT);
    beat.set_missed_tick_behavior(MissedTickBehavior::Delay);

    let permit = match acquire(&shared, &job_id, &flag, &mut beat, semaphore, timeout).await {
        Some(permit) => permit,
        None => return,
    };
    let started = shared.store.update_job(&job_id, |job| {
        if job.state != JobState::Queued {
            return false;
        }
        if flag.is_cancelled() {
            job.state = JobState::Cancelled;
            job.stage = "cancelled_before_start".to_string();
        } else {
            job.state = JobState::Running;
            job.progress_percent = 10.0;
            job.stage = "executing_worker".to_string();
        }
        job.updated_at = Utc::now();
        true
    });
    if !matches!(started, Ok(ref job) if job.state == JobState::Running) {
        return;
    }

    let clock = Instant::now();
    let worker_flag = flag.clone();
    let mut task = tokio::task::spawn_blocking(move || {
        // The permit follows the thread, so a timed-out worker still occupies its slot.
        let _permit = permit;
        worker(worker_flag)
    });
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(deadline);
    let outcome = loop {
        tokio::select! {
            outcome = &mut task => break Some(outcome),
            _ = beat.tick() => { shared.heartbeat(&job_id, &flag); }
            () = &mut deadline => break None,
        }
    };
    let elapsed = clock.elapsed().as_millis() as u64;
    shared.finish(&job_id, |job| {
        job.execution_time_ms = elapsed;
        let cancelled = job.state == JobState::CancelRequested || flag.is_cancelled();
        match outcome {
            None => {
                flag.request_cancel();
                job.state = JobState::TimedOut;
                job.stage = "timed_out".to_string();
                job.error = Some(SplendorError::new(
                    ErrorCode::JobTimeout,
                    format!(
                        "Job '{job_id}' exceeded its timeout of {} ms.",
                        timeout.as_millis()
                    ),
                ));
            }
            Some(_) if cancelled => {
                job.state = JobState::Cancelled;
                job.stage = "cancelled".to_string();
                job.error = Some(SplendorError::new(
                    ErrorCode::JobCancelled,
                    format!("Job '{job_id}' was cancelled."),
                ));
            }
            Some(Err(join_error)) => {
                job.state = JobState::Failed;
                job.stage = "worker_panicked".to_string();
                job.error = Some(SplendorError::internal(format!(
                    "Worker panicked: {join_error}"
                )));
            }
            Some(Ok(Ok(value))) => {
                job.state = JobState::Succeeded;
                job.progress_percent = 100.0;
                job.stage = "completed".to_string();
                job.output = Some(value);
            }
            Some(Ok(Err(error))) => {
                job.state = JobState::Failed;
                job.stage = "failed".to_string();
                job.error = Some(error);
            }
        }
    });
    drop(reservation);
}

/// Wait for a worker slot while heartbeating. Returns `None` once the job is finished
/// (cancelled or timed out while queued).
async fn acquire(
    shared: &Shared,
    job_id: &str,
    flag: &CancellationFlag,
    beat: &mut Interval,
    semaphore: Arc<Semaphore>,
    timeout: Duration,
) -> Option<tokio::sync::OwnedSemaphorePermit> {
    let permit = semaphore.acquire_owned();
    let deadline = tokio::time::sleep(timeout);
    tokio::pin!(permit, deadline);
    loop {
        tokio::select! {
            biased;
            permit = &mut permit => return permit.ok(),
            () = &mut deadline => break,
            _ = beat.tick() => {
                if !shared.heartbeat(job_id, flag) {
                    return None;
                }
            }
        }
    }
    shared.finish(job_id, |job| {
        job.state = JobState::TimedOut;
        job.stage = "timed_out_in_queue".to_string();
        job.error = Some(SplendorError::new(
            ErrorCode::JobTimeout,
            format!(
                "Job '{job_id}' waited {} ms without a free worker.",
                timeout.as_millis()
            ),
        ));
    });
    None
}

fn is_terminal(state: JobState) -> bool {
    matches!(
        state,
        JobState::Succeeded | JobState::Failed | JobState::Cancelled | JobState::TimedOut
    )
}

fn is_abandoned(job: &JobRecord) -> bool {
    !is_terminal(job.state) && (Utc::now() - job.updated_at).num_seconds() > ABANDONED_AFTER_SECS
}

fn mark_abandoned(job: &mut JobRecord) {
    let mut error = SplendorError::internal(format!(
        "The process running job '{}' exited before it finished.",
        job.job_id
    ));
    error.recovery_hint = Some("Submit the job again.".to_string());
    job.state = JobState::Failed;
    job.stage = "abandoned".to_string();
    job.error = Some(error);
    job.updated_at = Utc::now();
}
