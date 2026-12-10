use serde_json::{json, Value};
use splendor_core::ErrorCode;
use splendor_operations::Engine;
fn invoke(e: &Engine, tool: &str, args: Value) -> Value {
    let r = e.invoke(tool, args);
    assert!(r.error.is_none(), "{tool}: {:?}", r.error);
    r.data.unwrap()
}
fn selector() -> Value {
    json!({"schema_version":1,"kind":"face","units":"mm","distance_tolerance_mm":0.01,"area_tolerance_mm2":0.01,"geometry_type":"plane","normal":{"direction":[0,0,1],"angular_tolerance_rad":0.001},"plane_offset_mm":{"min":15,"max":15},"require_unique":true})
}
#[test]
fn versioned_selection_resolve_reload_lineage_and_failed_guard_are_atomic() {
    let dir = tempfile::tempdir().unwrap();
    let e = Engine::open(dir.path()).unwrap();
    invoke(
        &e,
        "scene.create",
        json!({"id":"identity","name":"identity"}),
    );
    invoke(
        &e,
        "geometry.brep.primitive.create",
        json!({"scene_id":"identity","entity_id":"box","expected_scene_version":"scene_v00001","spec":{"primitive":"box","size":[100,70,30]}}),
    );
    let version = e.scene("identity", "main").unwrap().version_id;
    let selected = invoke(
        &e,
        "geometry.brep.topology.query",
        json!({"scene_id":"identity","entity_id":"box","expected_scene_version":version,"selector":selector()}),
    );
    let all = invoke(
        &e,
        "geometry.brep.topology.query",
        json!({"scene_id":"identity","entity_id":"box","selector":{"schema_version":1,"kind":"face","units":"mm","distance_tolerance_mm":0.01,"area_tolerance_mm2":0.01}}),
    );
    let saved_references: Vec<Value> = all["candidates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["reference"].clone())
        .collect();
    let reference = selected["candidates"][0]["reference"].clone();
    let resource = reference["resource_id"].clone();
    let valid = invoke(
        &e,
        "geometry.brep.topology.resolve",
        json!({"scene_id":"identity","entity_id":"box","reference":reference}),
    );
    assert_eq!(valid["outcome"], "valid");
    drop(e);
    let e = Engine::open(dir.path()).unwrap();
    for saved in saved_references.iter().take(3) {
        assert_eq!(
            invoke(
                &e,
                "geometry.brep.topology.resolve",
                json!({"scene_id":"identity","entity_id":"box","reference":saved})
            )["outcome"],
            "valid"
        );
    }
    assert_eq!(
        invoke(
            &e,
            "geometry.brep.topology.resolve",
            json!({"scene_id":"identity","entity_id":"box","reference":reference})
        )["outcome"],
        "valid"
    );
    let mut bad = reference.clone();
    bad["content_hash"] = json!("bad");
    assert_eq!(
        e.invoke(
            "geometry.brep.topology.resolve",
            json!({"scene_id":"identity","entity_id":"box","reference":bad})
        )
        .error
        .unwrap()
        .code,
        ErrorCode::InvalidTopologyReference
    );
    invoke(
        &e,
        "geometry.brep.primitive.create",
        json!({"scene_id":"identity","entity_id":"tool","expected_scene_version":version,"spec":{"primitive":"box","size":[94,64,40]}}),
    );
    let v = e.scene("identity", "main").unwrap().version_id;
    invoke(
        &e,
        "geometry.transform",
        json!({"scene_id":"identity","entity_id":"tool","expected_scene_version":v,"transform":{"translation":[0,0,8],"rotation":[0,0,0,1],"scale":[1,1,1]}}),
    );
    let v = e.scene("identity", "main").unwrap().version_id;
    invoke(
        &e,
        "geometry.brep.boolean",
        json!({"scene_id":"identity","lhs":"box","rhs":"tool","operation":"difference","expected_scene_version":v}),
    );
    let current = e.scene("identity", "main").unwrap().version_id;
    let unknown = invoke(
        &e,
        "geometry.brep.topology.resolve",
        json!({"scene_id":"identity","entity_id":"box","reference":reference,"expected_scene_version":current,"selector":selector()}),
    );
    assert_eq!(unknown["outcome"], "unknown");
    assert!(unknown["current"].is_null());
    assert_eq!(
        unknown["semantic_candidates"]["candidates"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let lineage = invoke(
        &e,
        "geometry.brep.topology.lineage",
        json!({"scene_id":"identity","entity_id":"box","source_resource_id":resource}),
    );
    assert!(!lineage["records"].as_array().unwrap().is_empty());
    assert!(lineage["records"]
        .as_array()
        .unwrap()
        .iter()
        .all(|r| r["relation"] == "unknown"));
    assert_eq!(
        e.invoke(
            "geometry.brep.topology.query",
            json!({"scene_id":"identity","entity_id":"box","expected_resource_id":resource})
        )
        .error
        .unwrap()
        .code,
        ErrorCode::StaleTopologyReference
    );
    assert_eq!(
        e.invoke(
            "geometry.brep.topology.query",
            json!({"scene_id":"identity","entity_id":"box","expected_scene_version":version})
        )
        .error
        .unwrap()
        .code,
        ErrorCode::SceneVersionConflict
    );
    let accepted = serde_json::to_value(e.scene("identity", "main").unwrap()).unwrap();
    let failed=e.invoke("geometry.brep.feature.rebuild",json!({"scene_id":"identity","entity_id":"box","expected_scene_version":current,"plan":{"features":{"new":{"kind":"primitive","spec":{"primitive":"box","size":[101,70,30]}},"guard":{"kind":"topology_guard","input":"new","reference":reference}},"output":"guard"}}));
    assert_eq!(
        failed.error.unwrap().code,
        ErrorCode::UnresolvedTopologyDependency
    );
    assert_eq!(e.scene("identity", "main").unwrap().version_id, current);
    assert_eq!(e.invoke("geometry.brep.primitive.create",json!({"scene_id":"identity","expected_scene_version":version,"spec":{"primitive":"cube","size":1}})).error.unwrap().code,ErrorCode::SceneVersionConflict);
    assert_eq!(e.scene("identity", "main").unwrap().version_id, current);
    assert_eq!(
        serde_json::to_value(e.scene("identity", "main").unwrap()).unwrap(),
        accepted
    );
}
