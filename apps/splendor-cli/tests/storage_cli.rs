//! `splendor-cli storage` maintenance commands (`docs/audits/MASTER_ENGINEERING_AUDIT.md` D-12).
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;

fn run(data: &Path, args: &[&str]) -> (bool, Value) {
    let output = Command::new(env!("CARGO_BIN_EXE_splendor-cli"))
        .args(args)
        .env("SPLENDOR_DATA_DIR", data)
        .output()
        .unwrap();
    let report = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
    (output.status.success(), report)
}

#[test]
fn verify_backup_restore_and_gc() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    let data = path("data");
    let text = |p: &Path| p.to_str().unwrap().to_string();
    assert!(!run(&data, &["storage", "verify"]).0, "no data directory");
    assert!(!data.exists(), "verify must not create a store");

    assert!(run(&data, &["call", "scene.create", r#"{"id":"s"}"#]).0);
    let cube = json!({"scene_id":"s","expected_scene_version":"scene_v00001",
                      "spec":{"primitive":"cube","size":2}});
    assert!(
        run(
            &data,
            &["call", "geometry.primitive.create", &cube.to_string()]
        )
        .0
    );

    let (ok, report) = run(&data, &["storage", "verify"]);
    assert!(ok, "{report}");
    assert_eq!(report["geometry_resources"], 1);

    let backup = path("backup");
    let (ok, report) = run(&data, &["storage", "backup", &text(&backup)]);
    assert!(ok, "{report}");
    let restored = path("restored");
    let (ok, report) = run(
        &data,
        &["storage", "restore", &text(&backup), &text(&restored)],
    );
    assert!(ok, "{report}");
    let (ok, scene) = run(&restored, &["call", "scene.inspect", r#"{"scene_id":"s"}"#]);
    assert!(ok, "{scene}");
    assert_eq!(scene["resulting_scene_version"], "scene_v00002");

    std::fs::write(data.join("blobs/orphan.json"), b"{}").unwrap();
    let (ok, report) = run(&data, &["storage", "gc", "--min-age-seconds", "0"]);
    assert!(ok, "{report}");
    assert_eq!(report["dry_run"], true);
    assert!(data.join("blobs/orphan.json").exists());
    let (ok, report) = run(
        &data,
        &["storage", "gc", "--apply", "--min-age-seconds", "0"],
    );
    assert!(ok, "{report}");
    assert_eq!(report["removed"], json!(["blobs/orphan.json"]));

    for blob in std::fs::read_dir(data.join("blobs")).unwrap() {
        std::fs::remove_file(blob.unwrap().path()).unwrap();
    }
    let (ok, report) = run(&data, &["storage", "verify"]);
    assert!(!ok, "{report}");
    assert_eq!(report["ok"], false);
}
