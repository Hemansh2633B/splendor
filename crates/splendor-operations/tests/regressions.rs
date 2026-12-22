//! Regression tests for the defects in `docs/audits/MASTER_ENGINEERING_AUDIT.md`.
//! Each test drives the public `Engine::invoke` API exactly as CLI, HTTP and MCP do.
use serde_json::{json, Value};
use splendor_operations::Engine;
use std::sync::{mpsc, Arc, Barrier};
use std::time::{Duration, Instant};

fn open() -> (tempfile::TempDir, Engine) {
    let dir = tempfile::tempdir().expect("tempdir");
    let engine = Engine::open(dir.path()).expect("open");
    (dir, engine)
}

fn call(engine: &Engine, tool: &str, args: Value) -> Value {
    serde_json::to_value(engine.invoke(tool, args)).expect("serializable response")
}

fn ok(engine: &Engine, tool: &str, args: Value) -> Value {
    let response = call(engine, tool, args);
    assert_eq!(response["status"], "ok", "{tool}: {response}");
    response
}

fn error_code(response: &Value) -> &str {
    response["error"]["code"].as_str().unwrap_or("<ok>")
}

fn head(engine: &Engine, scene: &str) -> String {
    engine.scene(scene, "main").expect("scene").version_id
}

fn entity_count(engine: &Engine, scene: &str) -> usize {
    engine.scene(scene, "main").expect("scene").entities.len()
}

fn box_args(scene: &str, version: &str, entity: &str) -> Value {
    json!({"scene_id": scene, "expected_scene_version": version, "entity_id": entity,
           "spec": {"primitive": "box", "size": [10, 10, 10]}})
}

#[test]
fn d01_geometry_that_cannot_be_reloaded_is_never_committed() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    for spec in [
        json!({"primitive": "sphere", "radius": 1e200, "segments": 16}),
        json!({"primitive": "box", "size": [1e308, 1e308, 1e308]}),
    ] {
        let response = call(
            &engine,
            "geometry.primitive.create",
            json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"),
                   "entity_id": "huge", "spec": spec}),
        );
        assert_eq!(response["status"], "error", "{response}");
        assert!(
            matches!(
                error_code(&response),
                "INVALID_ARGUMENT" | "INVALID_GEOMETRY"
            ),
            "{response}"
        );
    }
    ok(
        &engine,
        "geometry.primitive.create",
        box_args("s", &head(&engine, "s"), "a"),
    );
    ok(&engine, "qa.run", json!({"scene_id": "s"}));
    ok(
        &engine,
        "export.create",
        json!({"scene_id": "s", "format": "glb"}),
    );
}

#[test]
fn d01_transforms_cannot_overflow_world_coordinates() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    ok(
        &engine,
        "geometry.primitive.create",
        box_args("s", &head(&engine, "s"), "a"),
    );
    for transform in [
        json!({"translation": [1.7e308, 0.0, 0.0]}),
        json!({"scale": [1e300, 1.0, 1.0]}),
    ] {
        let response = call(
            &engine,
            "geometry.transform",
            json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"),
                   "entity_id": "a", "transform": transform}),
        );
        assert_eq!(error_code(&response), "INVALID_ARGUMENT", "{response}");
    }
}

#[test]
fn d02_retry_with_same_request_id_returns_the_original_response() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    let mut args = box_args("s", &head(&engine, "s"), "a");
    args["request_id"] = json!("retry-000001");
    let first = ok(&engine, "geometry.primitive.create", args.clone());
    let second = ok(&engine, "geometry.primitive.create", args.clone());
    assert_eq!(first, second);
    assert_eq!(entity_count(&engine, "s"), 1);
    // Same key, different payload is still refused.
    args["entity_id"] = json!("b");
    let reused = call(&engine, "geometry.primitive.create", args);
    assert_eq!(error_code(&reused), "IDEMPOTENCY_KEY_REUSED", "{reused}");
}

#[test]
fn d02_scene_creation_and_exports_are_idempotent() {
    let (_dir, engine) = open();
    let create = json!({"id": "s", "request_id": "create-000001"});
    assert_eq!(
        ok(&engine, "scene.create", create.clone()),
        ok(&engine, "scene.create", create)
    );
    ok(
        &engine,
        "geometry.primitive.create",
        box_args("s", &head(&engine, "s"), "a"),
    );
    let export = json!({"scene_id": "s", "format": "stl", "request_id": "export-000001"});
    let first = ok(&engine, "export.create", export.clone());
    let second = ok(&engine, "export.create", export);
    assert_eq!(first["data"]["export_id"], second["data"]["export_id"]);
}

#[test]
fn d03_wrong_typed_envelope_fields_are_rejected_without_side_effects() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    let version = head(&engine, "s");
    for (field, value) in [
        ("dry_run", json!("true")),
        ("branch_id", json!(7)),
        ("request_id", json!(12345678)),
        ("agent_id", json!(["a"])),
        ("timeout_ms", json!("500")),
        ("seed", json!(-1)),
    ] {
        let mut args = box_args("s", &version, "a");
        args[field] = value;
        let response = call(&engine, "geometry.primitive.create", args);
        assert_eq!(
            error_code(&response),
            "INVALID_ARGUMENT",
            "{field}: {response}"
        );
    }
    assert_eq!(head(&engine, "s"), version);
    assert_eq!(entity_count(&engine, "s"), 0);
}

#[test]
fn d04_parallel_engines_on_one_data_directory_do_not_fail_with_busy() {
    let dir = tempfile::tempdir().expect("tempdir");
    let setup = Engine::open(dir.path()).expect("open");
    for t in 0..4 {
        ok(&setup, "scene.create", json!({ "id": format!("s{t}") }));
    }
    std::thread::scope(|s| {
        for t in 0..4 {
            let path = dir.path();
            s.spawn(move || {
                // A separate engine means a separate SQLite connection, like another process.
                let engine = Engine::open(path).expect("open");
                let scene = format!("s{t}");
                for n in 0..12 {
                    let version = head(&engine, &scene);
                    ok(
                        &engine,
                        "geometry.primitive.create",
                        box_args(&scene, &version, &format!("e{n}")),
                    );
                }
            });
        }
    });
    for t in 0..4 {
        assert_eq!(entity_count(&setup, &format!("s{t}")), 12);
    }
}

#[test]
fn d06_dry_runs_preview_and_unknown_tools_are_named() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    ok(
        &engine,
        "geometry.primitive.create",
        box_args("s", &head(&engine, "s"), "a"),
    );
    for (tool, args) in [
        (
            "export.create",
            json!({"scene_id": "s", "format": "glb", "dry_run": true}),
        ),
        (
            "viewer.bundle.create",
            json!({"scene_id": "s", "dry_run": true}),
        ),
        ("qa.submit", json!({"scene_id": "s", "dry_run": true})),
    ] {
        let response = ok(&engine, tool, args);
        assert_eq!(response["data"]["dry_run"], true, "{tool}: {response}");
    }
    assert_eq!(
        ok(&engine, "viewer.bundle.list", json!({}))["data"],
        json!([])
    );
    assert_eq!(ok(&engine, "jobs.list", json!({}))["data"], json!([]));
    let unknown = call(&engine, "scene.frobnicate", json!({}));
    assert_eq!(error_code(&unknown), "UNSUPPORTED_CAPABILITY", "{unknown}");
}

#[test]
fn d07_published_request_envelope_is_accepted() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    // The shape required by schemas/tool-request.schema.json.
    let response = ok(
        &engine,
        "geometry.primitive.create",
        json!({
            "protocol_version": "1.0",
            "request_id": "envelope-000001",
            "scene_id": "s",
            "branch_id": "main",
            "expected_scene_version": head(&engine, "s"),
            "operation": {"operation_id": "op-envelope-1", "seed": 7},
            "parameters": {"entity_id": "a", "spec": {"primitive": "cube", "size": 2}}
        }),
    );
    assert_eq!(response["created_entities"], json!(["a"]));
}

#[test]
fn d09_concurrent_identical_retries_apply_exactly_once() {
    let (_dir, engine) = open();
    let engine = Arc::new(engine);
    ok(&engine, "scene.create", json!({"id": "s"}));
    let mut args = box_args("s", &head(&engine, "s"), "a");
    args["request_id"] = json!("race-0000001");
    let barrier = Barrier::new(8);
    let responses: Vec<Value> = std::thread::scope(|s| {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let (engine, args, barrier) = (&engine, args.clone(), &barrier);
                s.spawn(move || {
                    barrier.wait();
                    call(engine, "geometry.primitive.create", args)
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("thread"))
            .collect()
    });
    for response in &responses {
        assert_eq!(response, &responses[0]);
        assert_eq!(response["status"], "ok", "{response}");
    }
    assert_eq!(entity_count(&engine, "s"), 1);
}

#[test]
fn d09_concurrent_writers_to_one_branch_get_conflicts_not_lost_updates() {
    let (_dir, engine) = open();
    let engine = Arc::new(engine);
    ok(&engine, "scene.create", json!({"id": "s"}));
    let barrier = Barrier::new(6);
    std::thread::scope(|s| {
        for t in 0..6 {
            let (engine, barrier) = (&engine, &barrier);
            s.spawn(move || {
                barrier.wait();
                for n in 0..4 {
                    loop {
                        let version = head(engine, "s");
                        let response = call(
                            engine,
                            "geometry.primitive.create",
                            box_args("s", &version, &format!("t{t}_{n}")),
                        );
                        match error_code(&response) {
                            "<ok>" => break,
                            "SCENE_VERSION_CONFLICT" => continue,
                            _ => panic!("{response}"),
                        }
                    }
                }
            });
        }
    });
    assert_eq!(entity_count(&engine, "s"), 24);
    assert_eq!(
        engine
            .store
            .list_operations("s", None)
            .expect("operations")
            .len(),
        24
    );
}

#[test]
fn d10_jobs_list_filters_by_scene_and_dry_run_cancel_does_not_cancel() {
    let runtime = tokio::runtime::Runtime::new().expect("runtime");
    let (_dir, engine) = open();
    let _guard = runtime.enter();
    for scene in ["a", "b"] {
        ok(&engine, "scene.create", json!({ "id": scene }));
        ok(&engine, "qa.submit", json!({ "scene_id": scene }));
    }
    let listed = ok(&engine, "jobs.list", json!({"scene_id": "a"}));
    let jobs = listed["data"].as_array().expect("array");
    assert_eq!(jobs.len(), 1, "{listed}");
    assert_eq!(jobs[0]["scene_id"], "a");
    let job_id = jobs[0]["job_id"].as_str().expect("job id");
    let preview = ok(
        &engine,
        "jobs.cancel",
        json!({"job_id": job_id, "dry_run": true}),
    );
    assert_eq!(preview["data"]["dry_run"], true, "{preview}");
    let record = engine.store.get_job(job_id).expect("job");
    assert_ne!(format!("{:?}", record.state), "Cancelled");
}

#[test]
fn d14_unknown_and_misspelled_arguments_are_rejected() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    ok(
        &engine,
        "geometry.primitive.create",
        box_args("s", &head(&engine, "s"), "a"),
    );
    let version = head(&engine, "s");
    for (tool, args) in [
        (
            "geometry.transform",
            json!({"scene_id": "s", "expected_scene_version": version, "entity_id": "a",
                   "transform": {"translatoin": [5.0, 0.0, 0.0]}}),
        ),
        (
            "geometry.transform",
            json!({"scene_id": "s", "expected_scene_version": version, "entity_id": "a",
                   "transform": {"translation": [5.0, 0.0, 0.0]}, "tolerence_mm": 0.1}),
        ),
        (
            "geometry.primitive.create",
            json!({"scene_id": "s", "expected_scene_version": version,
                   "spec": {"primitive": "box", "size": [1, 1, 1], "segements": 64}}),
        ),
        ("scene.inspect", json!({"scene_id": "s", "verbose": true})),
    ] {
        let response = call(&engine, tool, args);
        assert_eq!(
            error_code(&response),
            "INVALID_ARGUMENT",
            "{tool}: {response}"
        );
    }
    assert_eq!(head(&engine, "s"), version);
}

#[test]
fn d19_annotations_and_shared_materials_are_not_silently_overwritten() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    for entity in ["a", "b"] {
        ok(
            &engine,
            "geometry.primitive.create",
            box_args("s", &head(&engine, "s"), entity),
        );
    }
    let material = |color: f64| {
        json!({"id": "paint", "name": "Paint", "base_color": [color, 0.2, 0.2, 1.0],
               "metallic": 0.0, "roughness": 0.5})
    };
    for entity in ["a", "b"] {
        ok(
            &engine,
            "material.assign",
            json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"),
                   "entity_id": entity, "material": material(0.8)}),
        );
    }
    let changed = ok(
        &engine,
        "material.assign",
        json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"),
               "entity_id": "a", "material": material(0.1)}),
    );
    assert!(
        changed["warnings"][0]
            .as_str()
            .is_some_and(|w| w.contains("b")),
        "{changed}"
    );
    let bundle = ok(&engine, "viewer.bundle.create", json!({"scene_id": "s"}));
    let asset = bundle["data"]["asset_id"]
        .as_str()
        .expect("asset")
        .to_owned();
    let annotation = |text: &str| {
        json!({"annotation": {
            "annotation_id": "note-1", "asset_id": asset,
            "scene_version": bundle["data"]["scene_version"], "created_at": "2026-12-21T00:00:00Z",
            "position": {"value": [0.0, 0.0, 0.0], "frame": "world"},
            "text": text, "status": "open"}})
    };
    let invalid = json!({"id": "bad", "name": "Bad", "base_color": [0.5, 0.5, 0.5, 1.0],
        "metallic": 0.0, "roughness": 0.5, "emissive": [2.0, 0.0, 0.0],
        "alpha_mode": "SOLID", "density_kg_m3": -1.0});
    let refused = call(
        &engine,
        "material.assign",
        json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"),
               "entity_id": "a", "material": invalid}),
    );
    assert_eq!(error_code(&refused), "INVALID_ARGUMENT", "{refused}");
    let fields = refused["error"]["details"]["field_errors"]
        .as_array()
        .expect("field errors");
    assert_eq!(fields.len(), 3, "{refused}");
    ok(&engine, "viewer.annotation.create", annotation("first"));
    let again = call(&engine, "viewer.annotation.create", annotation("second"));
    assert_eq!(error_code(&again), "INVALID_ARGUMENT", "{again}");
    let listed = ok(
        &engine,
        "viewer.annotation.list",
        json!({ "asset_id": asset }),
    );
    assert_eq!(listed["data"][0]["text"], "first");
}

#[test]
fn d24_missing_scene_is_reported_as_scene_not_found() {
    let (_dir, engine) = open();
    let response = call(&engine, "scene.inspect", json!({"scene_id": "nope"}));
    assert_eq!(error_code(&response), "SCENE_NOT_FOUND", "{response}");
}

fn create_scene_with_box(engine: &Engine, scene: &str) {
    ok(engine, "scene.create", json!({ "id": scene }));
    ok(
        engine,
        "geometry.primitive.create",
        box_args(scene, &head(engine, scene), "a"),
    );
}

fn brep_box(engine: &Engine, scene: &str, entity: &str, size: [f64; 3]) {
    ok(
        engine,
        "geometry.brep.primitive.create",
        json!({"scene_id": scene, "expected_scene_version": head(engine, scene),
               "entity_id": entity, "spec": {"primitive": "box", "size": size}}),
    );
}

#[test]
fn d10_abandoned_jobs_are_not_left_running() {
    let (_dir, engine) = open();
    let an_hour_ago = chrono::Utc::now() - chrono::Duration::hours(1);
    let job: splendor_storage::JobRecord = serde_json::from_value(json!({
        "job_id": "job_abandoned", "job_type": "qa", "scene_id": "s",
        "input_scene_version": "scene_v00001", "state": "RUNNING", "progress_percent": 10.0,
        "stage": "executing_worker", "created_at": an_hour_ago, "updated_at": an_hour_ago,
        "execution_time_ms": 0
    }))
    .expect("job record");
    engine.store.upsert_job(&job).expect("insert");
    let fetched = ok(&engine, "jobs.get", json!({"job_id": "job_abandoned"}));
    assert_eq!(fetched["data"]["state"], "FAILED", "{fetched}");
}

#[test]
fn d12_a_corrupt_geometry_blob_is_repaired_by_the_next_identical_write() {
    use splendor_kernel::{GeometryKernel, PrimitiveSpec};
    let (dir, engine) = open();
    let kernel = splendor_kernel_mesh::ManifoldMeshKernel::new();
    let cube = || {
        kernel
            .create_primitive(PrimitiveSpec::Cube { size: 3.0 })
            .expect("cube")
    };
    let first = cube();
    engine.store.store_geometry(&first).expect("store");
    let blob = dir
        .path()
        .join(format!("blobs/{}.json", first.content_hash));
    std::fs::write(&blob, b"{\"truncated\":").expect("corrupt");
    let second = cube();
    assert_eq!(first.content_hash, second.content_hash);
    engine.store.store_geometry(&second).expect("store again");
    engine
        .store
        .load_geometry(&second.resource_id)
        .expect("reload")
        .expect("present");
}

#[test]
fn d13_brep_mutations_are_logged_with_their_backend() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    brep_box(&engine, "s", "a", [10.0, 10.0, 10.0]);
    let operations = engine.store.list_operations("s", None).expect("operations");
    assert_eq!(operations[0].backend, "truck-brep");
}

#[test]
fn d15_oversized_requests_are_refused() {
    let (_dir, engine) = open();
    create_scene_with_box(&engine, "s");
    let response = call(
        &engine,
        "geometry.primitive.create",
        json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"),
               "spec": {"primitive": "cube", "size": 1},
               "tags": vec!["x".repeat(1024); 2048]}),
    );
    assert_eq!(
        error_code(&response),
        "RESOURCE_LIMIT_EXCEEDED",
        "{}",
        response["error"]["message"]
    );
}

#[test]
fn d15_meshing_past_the_triangle_budget_is_refused_not_fatal() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    let response = call(
        &engine,
        "geometry.brep.primitive.create",
        json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"), "entity_id": "huge",
               "spec": {"primitive": "cylinder", "radius": 9000, "height": 500}}),
    );
    assert_eq!(
        error_code(&response),
        "RESOURCE_LIMIT_EXCEEDED",
        "{}",
        response["error"]["message"]
    );
    assert_eq!(entity_count(&engine, "s"), 0);
}

#[test]
fn d30_revolved_surfaces_stay_near_the_chord_tolerance() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    let spec = json!({"primitive": "sphere", "radius": 400});
    ok(
        &engine,
        "geometry.brep.primitive.create",
        json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"), "entity_id": "ball", "spec": spec}),
    );
    let response = ok(
        &engine,
        "geometry.brep.tessellate",
        json!({"scene_id": "s", "entity_id": "ball"}),
    );
    let mesh = &response["data"]["mesh"];
    let points: Vec<[f64; 3]> = serde_json::from_value(mesh["positions"].clone()).unwrap();
    let triangles: Vec<[usize; 3]> = serde_json::from_value(mesh["indices"].clone()).unwrap();
    // How far the middle of the worst triangle lies inside the sphere. The kernel applies the
    // 0.05 mm tolerance to each surface direction, hence twice that here; it was 0.23 mm.
    let deviation = triangles
        .iter()
        .map(|triangle| {
            let middle =
                [0, 1, 2].map(|axis| triangle.iter().map(|&i| points[i][axis]).sum::<f64>() / 3.0);
            400.0 - middle.iter().map(|c| c * c).sum::<f64>().sqrt()
        })
        .fold(0.0, f64::max);
    assert!(deviation < 0.1, "{deviation} mm");
}

#[test]
fn d29_brep_spheres_and_tori_can_be_meshed() {
    use std::f64::consts::PI;
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    for (entity, spec, exact) in [
        (
            "ball",
            json!({"primitive": "sphere", "radius": 100}),
            4.0 / 3.0 * PI * 100f64.powi(3),
        ),
        (
            "ring",
            json!({"primitive": "torus", "major_radius": 100, "minor_radius": 30}),
            2.0 * PI * PI * 100.0 * 30f64.powi(2),
        ),
    ] {
        ok(
            &engine,
            "geometry.brep.primitive.create",
            json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"),
                   "entity_id": entity, "spec": spec}),
        );
        let mass = ok(
            &engine,
            "geometry.brep.mass_properties",
            json!({"scene_id": "s", "entity_id": entity}),
        );
        let volume = mass["data"]["volume_mm3"].as_f64().unwrap();
        assert!((volume / exact - 1.0).abs() < 0.01, "{entity}: {volume}");
    }
    ok(&engine, "viewer.bundle.create", json!({"scene_id": "s"}));
}

#[test]
fn d17_boolean_on_a_parented_entity_applies_the_parent_once() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "tmp"}));
    for (entity, x) in [("a", 0), ("b", 5)] {
        ok(
            &engine,
            "geometry.primitive.create",
            box_args("tmp", &head(&engine, "tmp"), entity),
        );
        ok(
            &engine,
            "geometry.transform",
            json!({"scene_id": "tmp", "expected_scene_version": head(&engine, "tmp"),
                   "entity_id": entity, "transform": {"translation": [x, 0, 0]}}),
        );
    }
    // No tool can reparent yet, so build the hierarchy through the storage API.
    let mut doc = engine.scene("tmp", "main").expect("scene");
    let mut group = doc.entities["a"].clone();
    group.id = "group".into();
    group.geometry_refs.clear();
    group.local_bounds = None;
    group.local_transform = splendor_core::Transform3D::from_translation(100.0, 0.0, 0.0);
    doc.entities.insert("group".into(), group);
    for child in ["a", "b"] {
        doc.set_parent(child, Some("group".into())).expect("parent");
    }
    doc.scene_id = "s".into();
    doc.version_id = "scene_v00001".into();
    doc.parent_version_ids.clear();
    engine.store.create_scene(&doc).expect("create");
    ok(
        &engine,
        "geometry.boolean",
        json!({"scene_id": "s", "expected_scene_version": "scene_v00001",
               "lhs": "a", "rhs": "b", "operation": "union"}),
    );
    let merged = engine.scene("s", "main").expect("scene");
    let bounds = merged.world_bounds("a").expect("entity").expect("bounds");
    assert!((bounds.min[0] - 95.0).abs() < 1e-6, "{bounds:?}");
    assert!((bounds.max[0] - 110.0).abs() < 1e-6, "{bounds:?}");
}

#[test]
fn d18_review_manifests_label_brep_parts_as_brep() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    brep_box(&engine, "s", "a", [10.0, 10.0, 10.0]);
    let bundle = ok(&engine, "viewer.bundle.create", json!({"scene_id": "s"}));
    assert_eq!(bundle["data"]["parts"][0]["representation"], "brep");
}

#[test]
fn d21_reads_do_not_persist_idempotency_records() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    ok(
        &engine,
        "scene.inspect",
        json!({"scene_id": "s", "request_id": "read-0000001"}),
    );
    // A key that was never recorded accepts any payload hash.
    assert!(matches!(
        engine.store.check_idempotency("read-0000001", "x"),
        Ok(None)
    ));
}

#[test]
fn d22_rotated_brep_entities_support_boolean_and_step_export() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    brep_box(&engine, "s", "a", [10.0, 10.0, 10.0]);
    brep_box(&engine, "s", "b", [10.0, 10.0, 20.0]);
    // A rotation whose matrix round trip yields a scale of 0.9999999999999999.
    let (sin, cos) = (4.0 * 0.031_415_9 / 2.0_f64).sin_cos();
    ok(
        &engine,
        "geometry.transform",
        json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"), "entity_id": "b",
               "transform": {"translation": [3, 2, 0], "rotation": [0, 0, sin, cos]}}),
    );
    ok(
        &engine,
        "geometry.brep.export.step",
        json!({"scene_id": "s", "entity_id": "b"}),
    );
    ok(
        &engine,
        "geometry.brep.boolean",
        json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"),
               "lhs": "a", "rhs": "b", "operation": "union"}),
    );
}

#[test]
fn d23_qa_does_not_pass_checks_it_cannot_perform_on_open_sheets() {
    let (_dir, engine) = open();
    create_scene_with_box(&engine, "s");
    ok(
        &engine,
        "geometry.primitive.create",
        json!({"scene_id": "s", "expected_scene_version": head(&engine, "s"),
               "entity_id": "sheet", "spec": {"primitive": "plane", "size": [20, 20]}}),
    );
    let report = ok(&engine, "qa.run", json!({"scene_id": "s"}));
    let findings = report["data"]["findings"].as_array().expect("findings");
    let status = |check: &str, entity: &str| {
        findings
            .iter()
            .filter(|f| {
                f["check_id"] == check
                    && f["entity_ids"]
                        .as_array()
                        .is_some_and(|ids| ids.iter().any(|id| id == entity))
            })
            .map(|f| f["status"].as_str().expect("status").to_owned())
            .collect::<Vec<_>>()
    };
    assert!(
        !status("mesh.normals_orientation", "sheet").contains(&"PASS".to_owned()),
        "{report}"
    );
    assert_eq!(
        status("spatial.unexpected_overlap", "sheet"),
        ["INCONCLUSIVE"],
        "{report}"
    );
}

#[test]
fn d25_scene_diff_reports_the_hidden_boolean_operand() {
    let (_dir, engine) = open();
    create_scene_with_box(&engine, "s");
    ok(
        &engine,
        "geometry.primitive.create",
        box_args("s", &head(&engine, "s"), "b"),
    );
    let before = head(&engine, "s");
    ok(
        &engine,
        "geometry.boolean",
        json!({"scene_id": "s", "expected_scene_version": before, "lhs": "a", "rhs": "b",
               "operation": "union"}),
    );
    let diff = ok(
        &engine,
        "scene.diff",
        json!({"scene_id": "s", "from_version": before}),
    );
    let hidden = diff["data"]["modified_entities"]
        .as_array()
        .expect("deltas")
        .iter()
        .find(|d| d["entity_id"] == "b");
    assert_eq!(
        hidden.map(|d| d["visibility_changed"].clone()),
        Some(json!(true)),
        "{diff}"
    );
}

#[test]
fn d26_a_reused_operation_id_is_an_argument_error() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    let mut args = box_args("s", &head(&engine, "s"), "a");
    args["operation_id"] = json!("op-shared-0001");
    ok(&engine, "geometry.primitive.create", args);
    let mut args = box_args("s", &head(&engine, "s"), "b");
    args["operation_id"] = json!("op-shared-0001");
    let response = call(&engine, "geometry.primitive.create", args);
    assert_eq!(error_code(&response), "INVALID_ARGUMENT", "{response}");
}

#[test]
fn d27_the_lineage_operation_guard_is_enforced() {
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    brep_box(&engine, "s", "a", [10.0, 10.0, 10.0]);
    let response = call(
        &engine,
        "geometry.brep.topology.lineage",
        json!({"scene_id": "s", "entity_id": "a", "expected_operation_id": "op-not-this-one"}),
    );
    assert_eq!(error_code(&response), "INVALID_ARGUMENT", "{response}");
}

#[test]
fn d08_reads_do_not_wait_for_a_write_blocked_by_another_process() {
    let (dir, engine) = open();
    create_scene_with_box(&engine, "s");
    let version = head(&engine, "s");
    // Another process holds SQLite's write lock.
    let other = rusqlite::Connection::open(dir.path().join("splendor.sqlite")).expect("sqlite");
    other.execute_batch("BEGIN IMMEDIATE").expect("lock");
    std::thread::scope(|s| {
        // Release the lock on a timer, so that a blocked read fails instead of hanging.
        let (release, released) = mpsc::channel::<()>();
        s.spawn(move || {
            let _ = released.recv_timeout(Duration::from_secs(4));
            other.execute_batch("COMMIT").expect("unlock");
        });
        let writer = s.spawn(|| {
            ok(
                &engine,
                "geometry.primitive.create",
                box_args("s", &version, "b"),
            )
        });
        std::thread::sleep(Duration::from_millis(200));
        let started = Instant::now();
        ok(&engine, "scene.inspect", json!({"scene_id": "s"}));
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "read was blocked"
        );
        assert!(!writer.is_finished(), "the write should still be waiting");
        release.send(()).expect("release");
        writer.join().expect("writer");
    });
    assert_eq!(entity_count(&engine, "s"), 2);
}

#[test]
fn d11_a_panic_while_holding_a_lock_does_not_disable_the_engine() {
    let (_dir, engine) = open();
    let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        engine
            .store
            .write(|_| -> Result<(), splendor_core::SplendorError> { panic!("injected") })
    }));
    assert!(panicked.is_err());
    create_scene_with_box(&engine, "s");
    ok(&engine, "scene.inspect", json!({"scene_id": "s"}));
}

#[test]
fn d07_every_published_envelope_field_is_understood() {
    let schema: Value =
        serde_json::from_str(include_str!("../../../schemas/tool-request.schema.json"))
            .expect("schema");
    let (_dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    let request: serde_json::Map<String, Value> = schema["properties"]
        .as_object()
        .expect("properties")
        .keys()
        .map(|field| {
            let value = match field.as_str() {
                "protocol_version" => json!("1.0"),
                "request_id" => json!("envelope-000002"),
                "scene_id" => json!("s"),
                "branch_id" => json!("main"),
                "expected_scene_version" => json!(head(&engine, "s")),
                "agent_id" => json!("agent-7"),
                "dry_run" => json!(false),
                "timeout_ms" => json!(1000),
                "operation" => json!({"operation_id": "op-envelope-2", "seed": 1,
                    "schema_version": "1", "tool_name": "geometry.primitive.create"}),
                "parameters" => json!({"entity_id": "b",
                    "spec": {"primitive": "cube", "size": 2}}),
                other => panic!("no sample for schema field {other}"),
            };
            (field.clone(), value)
        })
        .collect();
    for field in schema["required"].as_array().expect("required") {
        assert!(request.contains_key(field.as_str().expect("name")));
    }
    let response = ok(&engine, "geometry.primitive.create", Value::Object(request));
    assert_eq!(response["created_entities"], json!(["b"]));
    let log = engine.store.list_operations("s", None).expect("operations");
    assert_eq!(log[0].agent_id.as_deref(), Some("agent-7"));
    assert_eq!(log[0].seed, Some(1));
}

#[test]
fn d16_each_geometry_is_loaded_once_per_operation_and_then_reused() {
    let (dir, engine) = open();
    ok(&engine, "scene.create", json!({"id": "s"}));
    for entity in ["a", "b", "c"] {
        let mut args = box_args("s", &head(&engine, "s"), entity);
        // Distinct sizes give distinct content, so the three resources do not share a blob.
        args["spec"]["size"] = json!([10, 10, 10 + entity.as_bytes()[0] as u32]);
        ok(&engine, "geometry.primitive.create", args);
    }
    drop(engine);
    let engine = Engine::open(dir.path()).expect("reopen");
    ok(&engine, "viewer.bundle.create", json!({"scene_id": "s"}));
    let cold = engine.geometry_cache_stats();
    assert_eq!((cold.misses, cold.hits), (3, 0), "one load per entity");
    ok(&engine, "qa.run", json!({"scene_id": "s"}));
    let warm = engine.geometry_cache_stats();
    assert_eq!((warm.misses, warm.hits), (3, 3), "served from memory");
    assert_eq!(warm.entries, 3);
}
