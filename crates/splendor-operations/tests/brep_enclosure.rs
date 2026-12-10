#[allow(dead_code)]
#[path = "../examples/brep_enclosure.rs"]
mod recipe;
use serde_json::json;
use splendor_operations::Engine;
#[test]
fn boundary_enclosure_survives_reload_and_preserves_mesh_pipeline() {
    let dir = tempfile::tempdir().unwrap();
    let e = Engine::open(dir.path()).unwrap();
    let r = recipe::build(&e);
    assert_eq!(r["validation"]["structural_closed_manifold"], "PASS");
    assert_eq!(r["validation"]["curve_surface_consistency"], "INCONCLUSIVE");
    assert_eq!(r["native_step"]["verified"], false);
    assert!(r["glb"]["verified"].as_bool().unwrap());
    let topology = r["topology"].clone();
    for parent in topology["parent_resources"].as_array().unwrap() {
        assert!(
            e.store
                .load_geometry(parent.as_str().unwrap())
                .unwrap()
                .is_some(),
            "provenance parent must survive reload"
        );
    }
    let original_resource = e.scene("brep_enclosure", "main").unwrap().entities["outer"]
        .feature_history[0]
        .output_resource_id
        .clone()
        .unwrap();
    let original = e.store.load_geometry(&original_resource).unwrap().unwrap();
    let original_topology = splendor_kernel_brep::TruckBrepKernel
        .topology_query(&original)
        .unwrap();
    let original_face = &original_topology["shells"][0]["faces"][0]["id"];
    assert!(topology["invalidated_topology"]
        .as_array()
        .unwrap()
        .contains(original_face));
    assert_eq!(topology["shells"][0]["faces"].as_array().unwrap().len(), 11);
    let failed=e.invoke("geometry.boolean",json!({"scene_id":"brep_enclosure","expected_scene_version":e.scene("brep_enclosure","main").unwrap().version_id,"lhs":"outer","rhs":"interior","operation":"union"}));
    assert!(failed.error.is_some());
    let current = e.scene("brep_enclosure", "main").unwrap().version_id;
    let stale=e.invoke("geometry.brep.primitive.create",json!({"scene_id":"brep_enclosure","expected_scene_version":"scene_v00001","spec":{"primitive":"cube","size":10}}));
    assert!(stale.error.is_some());
    assert_eq!(
        current,
        e.scene("brep_enclosure", "main").unwrap().version_id
    );
    let face = topology["shells"][0]["faces"][0]["id"].as_str().unwrap();
    assert!(e
        .invoke(
            "geometry.brep.face.inspect",
            json!({"scene_id":"brep_enclosure","entity_id":"outer","face_id":face})
        )
        .error
        .is_none());
    let resource = e.scene("brep_enclosure", "main").unwrap().entities["outer"]
        .authoritative_geometry()
        .unwrap()
        .resource_id
        .clone();
    drop(e);
    let reopened = Engine::open(dir.path()).unwrap();
    let read = reopened.invoke(
        "geometry.brep.topology.query",
        json!({"scene_id":"brep_enclosure","entity_id":"outer"}),
    );
    assert_eq!(read.data.unwrap(), topology);
    let g = reopened.store.load_geometry(&resource).unwrap().unwrap();
    assert!(matches!(
        g.payload,
        splendor_kernel::GeometryPayload::BrepSolid { .. }
    ));
    // Corrupt on-disk payloads are rejected rather than reconstructed from a mesh cache.
    let blob = dir.path().join(format!("blobs/{}.json", g.content_hash));
    let mut corrupt: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&blob).unwrap()).unwrap();
    corrupt["payload"]["topology"]["tolerance_mm"] = json!(0.1);
    std::fs::write(&blob, serde_json::to_vec(&corrupt).unwrap()).unwrap();
    assert!(reopened.store.load_geometry(&resource).is_err());
}
#[test]
fn scene_feature_rebuild_is_versioned_and_failure_does_not_publish() {
    let dir = tempfile::tempdir().unwrap();
    let e = Engine::open(dir.path()).unwrap();
    assert!(e
        .invoke("scene.create", json!({"id":"features"}))
        .error
        .is_none());
    let mutate = |name: &str, mut p: serde_json::Value| {
        p["scene_id"] = json!("features");
        p["expected_scene_version"] = json!(e.scene("features", "main").unwrap().version_id);
        e.invoke(name, p)
    };
    assert!(mutate(
        "geometry.brep.primitive.create",
        json!({"entity_id":"body","spec":{"primitive":"cube","size":1}})
    )
    .error
    .is_none());
    let plan = json!({"features":{"base":{"kind":"primitive","spec":{"primitive":"box","size":[100,70,30]}},"unrelated":{"kind":"primitive","spec":{"primitive":"cube","size":5}},"move":{"kind":"transform","input":"base","transform":{"translation":[0,0,20],"rotation":[0,0,0,1],"scale":[1,1,1]}}},"output":"move"});
    let first = mutate(
        "geometry.brep.feature.rebuild",
        json!({"entity_id":"body","plan":plan}),
    );
    assert!(first.error.is_none(), "{:?}", first.error);
    let again = mutate(
        "geometry.brep.feature.rebuild",
        json!({"entity_id":"body","plan":plan}),
    );
    assert!(again.data.unwrap()["rebuilt_features"]
        .as_array()
        .unwrap()
        .is_empty());
    let old = e.scene("features", "main").unwrap();
    let mut bad = plan.clone();
    bad["features"]["base"]["spec"]["size"] = json!([-1, 70, 30]);
    assert!(mutate(
        "geometry.brep.feature.rebuild",
        json!({"entity_id":"body","plan":bad})
    )
    .error
    .is_some());
    assert_eq!(
        e.scene("features", "main").unwrap().version_id,
        old.version_id
    );
    let mut changed = plan;
    changed["features"]["base"]["spec"]["size"] = json!([100, 70, 40]);
    let r = mutate(
        "geometry.brep.feature.rebuild",
        json!({"entity_id":"body","plan":changed}),
    );
    assert!(r.error.is_none(), "{:?}", r.error);
    assert_eq!(r.data.unwrap()["reused_features"], json!(["unrelated"]));
}
#[test]
fn immutable_payloads_and_bad_topology_are_refused() {
    use splendor_kernel::{GeometryKernel, GeometryPayload};
    use splendor_kernel_brep::TruckBrepKernel;
    let dir = tempfile::tempdir().unwrap();
    let e = Engine::open(dir.path()).unwrap();
    let k = TruckBrepKernel;
    let h = k
        .create_primitive(splendor_kernel::PrimitiveSpec::Cube { size: 10. })
        .unwrap();
    e.store.store_geometry(&h).unwrap();
    let mut bad = k
        .create_primitive(splendor_kernel::PrimitiveSpec::Cube { size: 20. })
        .unwrap();
    bad.resource_id = h.resource_id.clone();
    assert!(e.store.store_geometry(&bad).is_err());
    let mut bad = h.clone();
    bad.content_hash = "invalid_hash".into();
    assert!(e.store.store_geometry(&bad).is_err());
    let mut bad = h.clone();
    if let GeometryPayload::BrepSolid { topology, .. } = &mut bad.payload {
        topology["boundary"]["boundaries"][0]["edges"][0]["vertices"] = json!([999999, 0]);
    }
    bad.content_hash = splendor_core::sha256_hex(&serde_json::to_vec(&bad.payload).unwrap());
    assert!(k.validate(&bad).is_err());
    let mut incompatible = h;
    incompatible.backend_version = "unknown".into();
    assert!(k.validate(&incompatible).is_err());
}
