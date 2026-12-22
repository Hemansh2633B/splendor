use splendor_core::{ErrorCode, SplendorError};
use splendor_jobs::{CancellationFlag, JobScheduler};
use splendor_storage::{JobState, SplendorStore};
use std::{sync::Arc, time::Duration};

type Output = Result<serde_json::Value, SplendorError>;
#[tokio::test]
async fn success_failure_timeout_and_cancellation() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(SplendorStore::open(dir.path()).unwrap());
    let limits = splendor_security::ResourceLimits {
        max_parallel_jobs: 1,
        ..Default::default()
    };
    let scheduler = JobScheduler::new(store.clone(), limits);
    let success = scheduler
        .submit("test", "scene", None, "v1", None, |_| {
            Ok(serde_json::json!({"ok":true}))
        })
        .unwrap();
    let failure = scheduler
        .submit("test", "scene", None, "v1", None, |_| {
            Err(splendor_core::SplendorError::invalid_argument(
                "expected failure",
            ))
        })
        .unwrap();
    let timeout = scheduler
        .submit("test", "scene", None, "v1", Some(50), |flag| {
            while !flag.is_cancelled() {
                std::thread::sleep(Duration::from_millis(5))
            }
            Ok(serde_json::Value::Null)
        })
        .unwrap();
    let cancelled = scheduler
        .submit("test", "scene", None, "v1", None, |_| {
            Ok(serde_json::Value::Null)
        })
        .unwrap();
    scheduler.request_cancel(&cancelled.job_id).unwrap();
    for _ in 0..100 {
        if store.get_job(&timeout.job_id).unwrap().state == JobState::TimedOut {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        store.get_job(&success.job_id).unwrap().state,
        JobState::Succeeded
    );
    assert_eq!(
        store.get_job(&failure.job_id).unwrap().state,
        JobState::Failed
    );
    assert_eq!(
        store.get_job(&timeout.job_id).unwrap().state,
        JobState::TimedOut
    );
    assert_eq!(
        store.get_job(&cancelled.job_id).unwrap().state,
        JobState::Cancelled
    );
}

fn scheduler(store: &Arc<SplendorStore>, parallel: usize, queued: usize) -> JobScheduler {
    JobScheduler::new(
        store.clone(),
        splendor_security::ResourceLimits {
            max_parallel_jobs: parallel,
            max_queued_jobs: queued,
            ..Default::default()
        },
    )
}

fn busy_for(milliseconds: u64) -> impl FnOnce(CancellationFlag) -> Output {
    move |flag| {
        for _ in 0..milliseconds / 5 {
            if flag.is_cancelled() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(serde_json::json!({"done": true}))
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn cancel_from_another_process_stops_the_worker_and_is_final() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(SplendorStore::open(dir.path()).unwrap());
    let owner = scheduler(&store, 1, 1);
    // A second process sharing the data directory.
    let other = scheduler(&Arc::new(SplendorStore::open(dir.path()).unwrap()), 1, 1);
    let job = owner
        .submit("test", "scene", None, "v1", None, busy_for(20_000))
        .unwrap();
    for _ in 0..200 {
        if store.get_job(&job.job_id).unwrap().state == JobState::Running {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(
        other.request_cancel(&job.job_id).unwrap().state,
        JobState::CancelRequested
    );
    tokio::time::timeout(Duration::from_secs(10), owner.wait_idle())
        .await
        .expect("owner noticed the cancel request");
    let finished = other.get(&job.job_id).unwrap();
    assert_eq!(finished.state, JobState::Cancelled);
    assert!(finished.output.is_none());
    assert_eq!(
        other.request_cancel(&job.job_id).unwrap().state,
        JobState::Cancelled
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_queue_is_bounded_and_queued_jobs_time_out() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(SplendorStore::open(dir.path()).unwrap());
    let scheduler = scheduler(&store, 1, 1);
    let running = scheduler
        .submit("test", "scene", None, "v1", None, busy_for(1_000))
        .unwrap();
    // Jobs start in no particular order: queue the next one once this one holds the slot.
    for _ in 0..500 {
        if store.get_job(&running.job_id).unwrap().state == JobState::Running {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let waiting = scheduler
        .submit("test", "scene", None, "v1", Some(200), busy_for(10))
        .unwrap();
    let refused = scheduler
        .submit("test", "scene", None, "v1", None, busy_for(10))
        .unwrap_err();
    assert_eq!(refused.code, ErrorCode::ResourceLimitExceeded);
    assert_eq!(store.list_jobs(None).unwrap().len(), 2);
    scheduler.wait_idle().await;
    assert_eq!(
        scheduler.get(&running.job_id).unwrap().state,
        JobState::Succeeded
    );
    let waited = scheduler.get(&waiting.job_id).unwrap();
    assert_eq!(waited.state, JobState::TimedOut);
    assert_eq!(waited.stage, "timed_out_in_queue");
}

#[tokio::test]
async fn jobs_whose_owner_disappeared_are_reported_failed() {
    let dir = tempfile::tempdir().unwrap();
    let store = Arc::new(SplendorStore::open(dir.path()).unwrap());
    let scheduler = scheduler(&store, 1, 1);
    let prepared = scheduler.prepare("test", "scene", None, "v1").unwrap();
    let mut record = prepared.record.clone();
    drop(prepared);
    record.state = JobState::Queued;
    record.updated_at = chrono::Utc::now() - chrono::Duration::minutes(5);
    store.upsert_job(&record).unwrap();
    let job = scheduler.get(&record.job_id).unwrap();
    assert_eq!(job.state, JobState::Failed);
    assert_eq!(job.stage, "abandoned");
    assert_eq!(
        scheduler.list(Some("scene")).unwrap()[0].state,
        JobState::Failed
    );
}
