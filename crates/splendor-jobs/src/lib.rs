//! Bounded Asynchronous CPU-Worker Job Scheduler (`Section 10`, `docs/ARCHITECTURE.md` §7).
//!
//! Executes heavy geometry, QA, rendering, and export operations on `tokio::task::spawn_blocking`
//! bounded by a concurrency semaphore, wall-clock timeout, and cooperative cancellation flags.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::Utc;
use rustc_hash::FxHashMap;
use splendor_core::{new_id, ErrorCode, SplendorError};
use splendor_security::ResourceLimits;
use splendor_storage::{JobRecord, JobState, SplendorStore};
use tokio::sync::Semaphore;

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
    store: Arc<SplendorStore>,
    limits: ResourceLimits,
    semaphore: Arc<Semaphore>,
    cancel_flags: Mutex<FxHashMap<String, CancellationFlag>>,
}

impl JobScheduler {
    pub fn new(store: Arc<SplendorStore>, limits: ResourceLimits) -> Self {
        let max_parallel = limits.max_parallel_jobs.max(1);
        Self {
            store,
            limits,
            semaphore: Arc::new(Semaphore::new(max_parallel)),
            cancel_flags: Mutex::new(FxHashMap::default()),
        }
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
        let runtime = tokio::runtime::Handle::try_current().map_err(|_| {
            SplendorError::invalid_argument("Job submission requires an active Tokio runtime")
        })?;
        let job_id = new_id("job");
        let now = Utc::now();
        let initial = JobRecord {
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
        };
        self.store.upsert_job(&initial)?;

        let flag = CancellationFlag::new();
        self.cancel_flags
            .lock()
            .unwrap()
            .insert(job_id.clone(), flag.clone());

        let sem = Arc::clone(&self.semaphore);
        let store = Arc::clone(&self.store);
        let timeout_ms = timeout_override_ms
            .unwrap_or(self.limits.max_job_timeout_ms)
            .min(self.limits.max_job_timeout_ms)
            .max(50);
        let job_id_clone = job_id.clone();
        let mut job_state = initial.clone();

        runtime.spawn(async move {
            let permit = match sem.acquire_owned().await {
                Ok(p) => p,
                Err(_) => return,
            };

            if flag.is_cancelled() {
                job_state.state = JobState::Cancelled;
                job_state.stage = "cancelled_before_start".to_string();
                job_state.updated_at = Utc::now();
                let _ = store.upsert_job(&job_state);
                drop(permit);
                return;
            }

            job_state.state = JobState::Running;
            job_state.progress_percent = 10.0;
            job_state.stage = "executing_worker".to_string();
            job_state.updated_at = Utc::now();
            let _ = store.upsert_job(&job_state);

            let started = Instant::now();
            let worker_flag = flag.clone();
            let join_handle = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                worker(worker_flag)
            });

            match tokio::time::timeout(Duration::from_millis(timeout_ms), join_handle).await {
                Err(_) => {
                    flag.request_cancel();
                    job_state.state = JobState::TimedOut;
                    job_state.stage = "timed_out".to_string();
                    job_state.execution_time_ms = started.elapsed().as_millis() as u64;
                    job_state.updated_at = Utc::now();
                    job_state.error = Some(SplendorError::new(
                        ErrorCode::JobTimeout,
                        format!("Job '{job_id_clone}' exceeded timeout of {timeout_ms} ms."),
                    ));
                    let _ = store.upsert_job(&job_state);
                }
                Ok(Err(join_err)) => {
                    job_state.state = JobState::Failed;
                    job_state.stage = "worker_panicked".to_string();
                    job_state.execution_time_ms = started.elapsed().as_millis() as u64;
                    job_state.updated_at = Utc::now();
                    job_state.error = Some(SplendorError::internal(format!(
                        "Worker panicked: {join_err}"
                    )));
                    let _ = store.upsert_job(&job_state);
                }
                Ok(Ok(outcome)) => {
                    job_state.execution_time_ms = started.elapsed().as_millis() as u64;
                    job_state.updated_at = Utc::now();
                    if flag.is_cancelled() {
                        job_state.state = JobState::Cancelled;
                        job_state.stage = "cancelled".to_string();
                        job_state.error = Some(SplendorError::new(
                            ErrorCode::JobCancelled,
                            format!("Job '{job_id_clone}' was cancelled."),
                        ));
                    } else {
                        match outcome {
                            Ok(val) => {
                                job_state.state = JobState::Succeeded;
                                job_state.progress_percent = 100.0;
                                job_state.stage = "completed".to_string();
                                job_state.output = Some(val);
                            }
                            Err(err) => {
                                job_state.state = JobState::Failed;
                                job_state.stage = "failed".to_string();
                                job_state.error = Some(err);
                            }
                        }
                    }
                    let _ = store.upsert_job(&job_state);
                }
            }
        });

        Ok(initial)
    }

    pub fn request_cancel(&self, job_id: &str) -> Result<JobRecord, SplendorError> {
        let mut job = self.store.get_job(job_id)?;
        if matches!(
            job.state,
            JobState::Succeeded | JobState::Failed | JobState::Cancelled | JobState::TimedOut
        ) {
            return Ok(job);
        }
        if let Some(flag) = self.cancel_flags.lock().unwrap().get(job_id) {
            flag.request_cancel();
        }
        job.state = if job.state == JobState::Queued {
            JobState::Cancelled
        } else {
            JobState::CancelRequested
        };
        job.stage = "cancel_requested".to_string();
        job.updated_at = Utc::now();
        self.store.upsert_job(&job)?;
        Ok(job)
    }
}
