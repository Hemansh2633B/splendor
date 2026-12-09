//! Executable headless enclosure recipe. Run with `cargo run -p splendor-operations --example enclosure`.
use serde_json::{json, Value};
use splendor_operations::Engine;
fn call(e: &Engine, name: &str, mut p: Value) -> Value {
    p["scene_id"] = json!("mechanical_enclosure");
    if let Ok(doc) = e.scene("mechanical_enclosure", "main") {
        p["expected_scene_version"] = json!(doc.version_id);
    }
    let r = e.invoke(name, p);
    assert!(r.error.is_none(), "{name}: {:?}", r.error);
    r.data.unwrap()
}
fn primitive(e: &Engine, id: &str, spec: Value) {
    call(
        e,
        "geometry.primitive.create",
        json!({"entity_id":id,"name":id.replace('_'," "),"spec":spec}),
    );
}
fn place(e: &Engine, id: &str, at: [f64; 3]) {
    call(
        e,
        "geometry.transform",
        json!({"entity_id":id,"transform":{"translation":at,"rotation":[0,0,0,1],"scale":[1,1,1]}}),
    );
}
pub fn build(e: &Engine) -> Value {
    call(
        e,
        "scene.create",
        json!({"id":"mechanical_enclosure","name":"Mechanical enclosure · 100 × 70 mm"}),
    );
    primitive(
        e,
        "enclosure_base",
        json!({"primitive":"box","size":[100,70,30]}),
    );
    place(e, "enclosure_base", [0., 0., 15.]);
    primitive(
        e,
        "hollow_tool",
        json!({"primitive":"box","size":[94,64,30]}),
    );
    place(e, "hollow_tool", [0., 0., 18.]);
    call(
        e,
        "geometry.boolean",
        json!({"lhs":"enclosure_base","rhs":"hollow_tool","operation":"difference"}),
    );
    for (i, (x, y)) in [(-40., -25.), (40., -25.), (-40., 25.), (40., 25.)]
        .into_iter()
        .enumerate()
    {
        let boss = format!("mounting_boss_{i}");
        let hole = format!("mounting_hole_{i}");
        primitive(
            e,
            &boss,
            json!({"primitive":"cylinder","radius":5,"height":10,"segments":32}),
        );
        place(e, &boss, [x, y, 8.]);
        primitive(
            e,
            &hole,
            json!({"primitive":"cylinder","radius":1.6,"height":14,"segments":32}),
        );
        place(e, &hole, [x, y, 8.]);
        call(
            e,
            "geometry.boolean",
            json!({"lhs":boss,"rhs":hole,"operation":"difference"}),
        );
    }
    primitive(
        e,
        "removable_lid",
        json!({"primitive":"box","size":[100,70,3]}),
    );
    place(e, "removable_lid", [0., 0., 31.5]);
    let mut mat = splendor_scene::MaterialDef::default_neutral();
    mat.id = "mat_abs".into();
    mat.name = "ABS graphite".into();
    mat.base_color = [0.12, 0.21, 0.29, 1.];
    for id in ["enclosure_base", "removable_lid"] {
        call(e, "material.assign", json!({"entity_id":id,"material":mat}));
    }
    call(e, "scene.bounds", json!({}));
    call(e, "qa.run", json!({}));
    call(e, "scene.snapshot", json!({"label":"before-review"}));
    call(e, "viewer.bundle.create", json!({}))
}
fn main() {
    let root = std::env::var("SPLENDOR_DATA_DIR").unwrap_or_else(|_| ".splendor".into());
    let e = Engine::open(root).unwrap();
    let manifest = build(&e);
    println!("{}", serde_json::to_string_pretty(&manifest).unwrap());
}
