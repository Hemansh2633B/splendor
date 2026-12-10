use splendor_jobs::JobScheduler;
use splendor_storage::{JobState, SplendorStore};
use std::{sync::Arc, time::Duration};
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
