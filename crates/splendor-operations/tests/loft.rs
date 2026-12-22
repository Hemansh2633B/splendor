//! `geometry.loft` through the public `Engine::invoke` API.
use serde_json::{json, Value};
use splendor_operations::Engine;

fn call(engine: &Engine, tool: &str, args: Value) -> Value {
    serde_json::to_value(engine.invoke(tool, args)).expect("serializable response")
}

fn ok(engine: &Engine, tool: &str, args: Value) -> Value {
    let response = call(engine, tool, args);
    assert_eq!(response["status"], "ok", "{tool}: {response}");
    response
}

fn head(engine: &Engine) -> String {
    engine.scene("s", "main").expect("scene").version_id
}

/// Eight-point ring of a rounded section in the YZ plane at `x`.
fn ring(x: f64, half_width: f64, height: f64) -> Vec<[f64; 3]> {
    let (w, h) = (half_width, height);
    [
        (0.0, 0.0),
        (w, 0.0),
        (w, 0.6 * h),
        (0.7 * w, h),
        (0.0, h),
        (-0.7 * w, h),
        (-w, 0.6 * h),
        (-w, 0.0),
    ]
    .iter()
    .map(|&(y, z)| [x, y, z])
    .collect()
}

#[test]
fn a_loft_is_a_solid_that_booleans_and_exports_accept() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(dir.path()).unwrap();
    ok(&engine, "scene.create", json!({"id": "s"}));
    let sections = json!([
        ring(0.0, 300.0, 200.0),
        ring(500.0, 400.0, 350.0),
        ring(1000.0, 250.0, 150.0)
    ]);
    ok(
        &engine,
        "geometry.loft",
        json!({"scene_id": "s", "expected_scene_version": head(&engine), "entity_id": "hull",
               "sections": sections, "subdivisions": [8, 4], "sharp_points": [1, 7]}),
    );
    // The rings stay out of the scene document, which every later version copies.
    let doc = engine.scene("s", "main").expect("scene");
    let recorded = &doc.entities["hull"].feature_history[0].parameters["sections"];
    assert_eq!(
        recorded["sha256"].as_str().map(str::len),
        Some(64),
        "{recorded}"
    );
    let inspect = ok(
        &engine,
        "geometry.inspect",
        json!({"scene_id": "s", "entity_id": "hull"}),
    );
    assert_eq!(inspect["data"]["is_watertight"], true, "{inspect}");
    assert!(inspect["data"]["volume"].as_f64().unwrap() > 1.0e8);

    ok(
        &engine,
        "geometry.primitive.create",
        json!({"scene_id": "s", "expected_scene_version": head(&engine), "entity_id": "arch",
               "spec": {"primitive": "box", "size": [300, 1000, 200]}}),
    );
    ok(
        &engine,
        "geometry.transform",
        json!({"scene_id": "s", "expected_scene_version": head(&engine), "entity_id": "arch",
               "transform": {"translation": [500, 0, 0], "rotation": [0, 0, 0, 1], "scale": [1, 1, 1]}}),
    );
    ok(
        &engine,
        "geometry.boolean",
        json!({"scene_id": "s", "expected_scene_version": head(&engine),
               "lhs": "hull", "rhs": "arch", "operation": "difference"}),
    );
    ok(
        &engine,
        "export.create",
        json!({"scene_id": "s", "format": "glb"}),
    );
}

#[test]
fn a_refused_loft_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(dir.path()).unwrap();
    ok(&engine, "scene.create", json!({"id": "s"}));
    let before = head(&engine);
    for (sections, code) in [
        (
            json!([
                ring(0.0, 100.0, 100.0),
                &ring(100.0, 100.0, 100.0)[..5].to_vec()
            ]),
            "INVALID_ARGUMENT",
        ),
        // Every ring at the same place encloses nothing.
        (
            json!([ring(0.0, 100.0, 100.0), ring(0.0, 100.0, 100.0)]),
            "TOPOLOGY_INVALID",
        ),
    ] {
        let response = call(
            &engine,
            "geometry.loft",
            json!({"scene_id": "s", "expected_scene_version": before, "sections": sections}),
        );
        assert_eq!(response["error"]["code"], code, "{response}");
    }
    assert_eq!(head(&engine), before);
}
