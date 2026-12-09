#[allow(dead_code)]
#[path = "../examples/enclosure.rs"]
mod recipe;
use serde_json::json;
use splendor_operations::Engine;
#[test]
fn mechanical_enclosure_review_revision_and_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let engine = Engine::open(dir.path()).unwrap();
    let before = recipe::build(&engine);
    assert_eq!(before["manifest_version"], "1.0.0");
    assert_eq!(before["units"]["length"], "mm");
    assert_eq!(before["parts"].as_array().unwrap().len(), 6);
    for format in ["step", "iges", "3mf", "fbx", "usda"] {
        let exported = engine.invoke(
            "export.create",
            json!({"scene_id":"mechanical_enclosure","format":format}),
        );
        assert!(exported.error.is_none(), "{format}: {:?}", exported.error);
        let meta = exported.data.unwrap();
        assert_eq!(meta["verified"], true, "{format}");
        let verified = engine.invoke("export.verify", json!({"export_id":meta["export_id"]}));
        assert_eq!(verified.data.unwrap()["valid"], true, "{format}");
        assert!(!meta["conversion_limitations"]
            .as_array()
            .unwrap()
            .is_empty());
    }
    let version = before["scene_version"].as_str().unwrap();
    let asset = before["asset_id"].as_str().unwrap();
    let glb = engine.store.read_bundle_file(asset, "model.glb").unwrap();
    let verification = splendor_export::verify_exported_bytes(
        "enclosure",
        splendor_export::ExportFormat::Glb,
        &glb,
        &splendor_core::sha256_hex(&glb),
    );
    assert!(verification.valid);
    assert!(verification.parsed_triangle_count > 100);
    let annotation = json!({"annotation_id":"ann_lid_revision","asset_id":asset,"scene_version":version,"created_at":"2026-12-09T00:00:00Z","position":{"value":[0,0,33],"unit":"mm","frame":"world"},"entity_id":"removable_lid","text":"Raise the lid by 2 mm for review","status":"open"});
    let mut wrong_unit = annotation.clone();
    wrong_unit["annotation_id"] = json!("ann_wrong_unit");
    wrong_unit["position"]["unit"] = json!("m");
    assert!(engine
        .invoke("viewer.annotation.create", json!({"annotation":wrong_unit}))
        .error
        .is_some());
    let mut wrong_version = annotation.clone();
    wrong_version["scene_version"] = json!("scene_v99999");
    assert!(engine
        .invoke(
            "viewer.annotation.create",
            json!({"annotation":wrong_version})
        )
        .error
        .is_some());
    let r = engine.invoke("viewer.annotation.create", json!({"annotation":annotation}));
    assert!(r.error.is_none(), "{:?}", r.error);
    let listed = engine.invoke("viewer.annotation.list", json!({"asset_id":asset}));
    assert_eq!(listed.data.unwrap().as_array().unwrap().len(), 1);
    let args = json!({"request_id":"revision_lid_001","scene_id":"mechanical_enclosure","expected_scene_version":version,"operation_id":"operation_lid_001","entity_id":"removable_lid","transform":{"translation":[0,0,33.5],"rotation":[0,0,0,1],"scale":[1,1,1]}});
    let revised = engine.invoke("geometry.transform", args.clone());
    assert!(revised.error.is_none());
    let repeated = engine.invoke("geometry.transform", args.clone());
    assert_eq!(
        revised.resulting_scene_version,
        repeated.resulting_scene_version
    );
    let mut stale = args.clone();
    stale["request_id"] = json!("stale_revision_001");
    assert!(engine.invoke("geometry.transform", stale).error.is_some());
    let mut reused = args;
    reused["entity_id"] = json!("enclosure_base");
    assert!(engine.invoke("geometry.transform", reused).error.is_some());
    let diff = engine.invoke(
        "scene.diff",
        json!({"scene_id":"mechanical_enclosure","from_version":version}),
    );
    assert!(diff.error.is_none());
    assert_ne!(
        engine
            .scene("mechanical_enclosure", "main")
            .unwrap()
            .version_id,
        version
    );
    assert_eq!(
        engine
            .store
            .load_scene_version("mechanical_enclosure", version)
            .unwrap()
            .entities["removable_lid"]
            .local_transform
            .translation[2],
        31.5
    );
    drop(engine);
    let reopened = Engine::open(dir.path()).unwrap();
    assert_eq!(
        reopened
            .scene("mechanical_enclosure", "main")
            .unwrap()
            .entities["removable_lid"]
            .local_transform
            .translation[2],
        33.5
    );
}
