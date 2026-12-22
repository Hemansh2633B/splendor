//! Storage-level regressions for `docs/audits/MASTER_ENGINEERING_AUDIT.md` D-12, D-20 and D-28.
use std::time::Duration;

use rusqlite::Connection;
use splendor_core::ErrorCode;
use splendor_kernel::{GeometryHandle, GeometryPayload, MeshData};
use splendor_scene::SceneDocument;
use splendor_storage::SplendorStore;

fn database(dir: &std::path::Path) -> Connection {
    Connection::open(dir.join("splendor.sqlite")).expect("sqlite")
}

#[test]
fn d20_corrupt_operation_parameters_are_reported_not_nulled() {
    let dir = tempfile::tempdir().expect("tempdir");
    let store = SplendorStore::open(dir.path()).expect("open");
    store
        .create_scene(&SceneDocument::new_empty(
            "s",
            "s",
            Default::default(),
            Default::default(),
        ))
        .expect("scene");
    database(dir.path())
        .execute(
            "INSERT INTO operations (operation_id, request_id, scene_id, branch_id, tool_name,
             expected_scene_version, resulting_scene_version, seed, agent_id, parameters_json,
             backend, backend_version, duration_ms, created_at)
             VALUES ('op-000001', 'req-000001', 's', 'main', 'x', 'a', 'b', NULL, NULL,
             '{not json', 'k', '1', 0, '2026-01-01T00:00:00Z')",
            [],
        )
        .expect("insert");
    assert_eq!(
        store.list_operations("s", None).unwrap_err().code,
        ErrorCode::StorageCorruption
    );
    database(dir.path())
        .execute(
            "INSERT INTO snapshots (snapshot_id, scene_id, version_id, label, created_at)
             VALUES ('snap-000001', 's', 'scene_v00001', 'x', 'yesterday')",
            [],
        )
        .expect("insert");
    assert_eq!(
        store.list_snapshots("s").unwrap_err().code,
        ErrorCode::StorageCorruption
    );
}

#[test]
fn d28_the_database_records_a_schema_version_and_refuses_newer_ones() {
    let dir = tempfile::tempdir().expect("tempdir");
    drop(SplendorStore::open(dir.path()).expect("open"));
    let version: i64 = database(dir.path())
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .expect("user_version");
    assert!(version > 0, "schema is unversioned");
    database(dir.path())
        .execute_batch(&format!("PRAGMA user_version = {}", version + 1))
        .expect("bump");
    assert!(SplendorStore::open(dir.path()).is_err());
}

fn triangle(resource_id: &str) -> GeometryHandle {
    let mesh = MeshData {
        positions: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        normals: vec![[0.0, 0.0, 1.0]; 3],
        uvs: vec![],
        indices: vec![[0, 1, 2]],
        face_groups: vec![0],
        conversion_lossy: false,
        source_representation: None,
    };
    GeometryHandle::new(
        resource_id,
        "test-backend",
        "1",
        GeometryPayload::Mesh {
            mesh,
            faces: vec![],
        },
    )
}

fn scene_with_geometry(dir: &std::path::Path) -> (SplendorStore, GeometryHandle) {
    let store = SplendorStore::open(dir).expect("open");
    store
        .create_scene(&SceneDocument::new_empty(
            "s",
            "s",
            Default::default(),
            Default::default(),
        ))
        .expect("scene");
    let handle = triangle("geom_triangle");
    store.store_geometry(&handle).expect("geometry");
    (store, handle)
}

fn blob(dir: &std::path::Path, handle: &GeometryHandle) -> std::path::PathBuf {
    dir.join("blobs")
        .join(format!("{}.json", handle.content_hash))
}

#[test]
fn d12_integrity_scan_reports_damage_and_an_identical_write_repairs_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (store, handle) = scene_with_geometry(dir.path());
    let report = store.verify_integrity().expect("verify");
    assert!(report.ok, "{:?}", report.problems);
    assert_eq!((report.scene_versions, report.geometry_resources), (1, 1));

    std::fs::write(blob(dir.path(), &handle), b"{truncated").expect("damage");
    let report = store.verify_integrity().expect("verify");
    assert!(!report.ok);
    assert!(report.problems[0].contains("geom_triangle"), "{report:?}");
    assert_eq!(
        store.load_geometry("geom_triangle").unwrap_err().code,
        ErrorCode::StorageCorruption
    );

    store.store_geometry(&handle).expect("rewrite");
    assert!(store.verify_integrity().expect("verify").ok);
}

#[test]
fn d12_gc_removes_only_unreferenced_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (store, handle) = scene_with_geometry(dir.path());
    let orphan_blob = dir.path().join("blobs/0000.json");
    let temporary = dir.path().join("renders/r.tmp.1.1");
    let orphan_export = dir.path().join("exports/exp_orphan");
    std::fs::write(&orphan_blob, b"{}").expect("orphan");
    std::fs::write(&temporary, b"partial").expect("temporary");
    std::fs::create_dir_all(&orphan_export).expect("dir");
    std::fs::write(orphan_export.join("model.stl"), b"solid").expect("file");

    let hour = Duration::from_secs(3600);
    assert!(store.gc(hour, false).expect("gc").removed.is_empty());
    let planned = store.gc(Duration::ZERO, true).expect("dry run");
    assert_eq!(planned.removed.len(), 3, "{planned:?}");
    assert!(orphan_blob.exists() && temporary.exists() && orphan_export.exists());

    let done = store.gc(Duration::ZERO, false).expect("gc");
    assert_eq!(done.removed.len(), 3);
    assert!(!orphan_blob.exists() && !temporary.exists() && !orphan_export.exists());
    assert!(blob(dir.path(), &handle).exists());
    assert!(store.verify_integrity().expect("verify").ok);
}

#[test]
fn d12_backup_restores_a_verified_copy_and_refuses_damaged_or_occupied_targets() {
    let dir = tempfile::tempdir().expect("tempdir");
    let (store, handle) = scene_with_geometry(&dir.path().join("data"));
    let backup = dir.path().join("backup");
    assert!(store.backup_to(&backup).expect("backup").ok);
    assert!(store.backup_to(&backup).is_err(), "occupied backup target");

    let restored = dir.path().join("restored");
    assert!(
        SplendorStore::restore(&backup, &restored)
            .expect("restore")
            .ok
    );
    let copy = SplendorStore::open(&restored).expect("open restored");
    assert_eq!(
        copy.get_branch("s", "main")
            .expect("branch")
            .head_version_id,
        "scene_v00001"
    );
    assert_eq!(
        copy.load_geometry("geom_triangle")
            .expect("load")
            .expect("present")
            .content_hash,
        handle.content_hash
    );
    assert!(SplendorStore::restore(&backup, &restored).is_err());

    std::fs::remove_file(blob(&backup, &handle)).expect("damage backup");
    let target = dir.path().join("never");
    assert!(SplendorStore::restore(&backup, &target).is_err());
    assert!(!target.join("splendor.sqlite").exists());
}
