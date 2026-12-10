//! Real boundary Boolean enclosure, using the same public dispatcher as MCP.
//! Run once in a fresh SPLENDOR_DATA_DIR; no browser required.
use serde_json::{json, Value};
use splendor_operations::Engine;
fn call(e: &Engine, name: &str, mut args: Value) -> Value {
    args["scene_id"] = json!("brep_enclosure");
    if matches!(
        name,
        "geometry.brep.primitive.create" | "geometry.brep.boolean" | "geometry.transform"
    ) {
        args["expected_scene_version"] =
            json!(e.scene("brep_enclosure", "main").unwrap().version_id);
    }
    let r = e.invoke(name, args);
    assert!(r.error.is_none(), "{name}: {:?}", r.error);
    r.data.unwrap()
}
pub fn build(e: &Engine) -> Value {
    call(
        e,
        "scene.create",
        json!({"id":"brep_enclosure","name":"Boundary solid enclosure"}),
    );
    call(
        e,
        "geometry.brep.primitive.create",
        json!({"entity_id":"outer","name":"Hollow B-Rep enclosure","spec":{"primitive":"box","size":[100,70,30]}}),
    );
    call(
        e,
        "geometry.brep.primitive.create",
        json!({"entity_id":"interior","spec":{"primitive":"box","size":[94,64,40]}}),
    );
    call(
        e,
        "geometry.transform",
        json!({"entity_id":"interior","transform":{"translation":[0,0,8],"rotation":[0,0,0,1],"scale":[1,1,1]}}),
    );
    call(
        e,
        "geometry.brep.boolean",
        json!({"lhs":"outer","rhs":"interior","operation":"difference","tolerance_mm":0.05}),
    );
    let validation = call(e, "geometry.brep.validate", json!({"entity_id":"outer"}));
    let mass = call(
        e,
        "geometry.brep.mass_properties",
        json!({"entity_id":"outer","tolerance_mm":0.05}),
    );
    assert!((mass["volume_mm3"].as_f64().unwrap() - 47568.).abs() < 0.001);
    let topology = call(
        e,
        "geometry.brep.topology.query",
        json!({"entity_id":"outer"}),
    );
    let step = call(e, "geometry.brep.export.step", json!({"entity_id":"outer"}));
    let glb = call(e, "export.create", json!({"format":"glb"}));
    let bundle = call(e, "viewer.bundle.create", json!({}));
    json!({"validation":validation,"mass_estimate":mass,"topology":topology,"native_step":step,"glb":glb,"bundle":bundle})
}
fn main() {
    let root = std::env::var("SPLENDOR_DATA_DIR")
        .unwrap_or_else(|_| ".splendor-data/brep-enclosure".into());
    let e = Engine::open(&root).unwrap();
    let report = build(&e);
    drop(e);
    let reopened = Engine::open(&root).unwrap();
    call(
        &reopened,
        "geometry.brep.inspect",
        json!({"entity_id":"outer"}),
    );
    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}
