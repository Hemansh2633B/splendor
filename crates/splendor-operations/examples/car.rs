//! Repeatable stylized coupe built solely through the public operation dispatcher.
//! Not a production automotive/CAD design. X is forward, Y left, Z up; units mm.
use serde_json::{json, Value};
use splendor_operations::Engine;
use splendor_scene::MaterialDef;

fn call(engine: &Engine, tool: &str, mut args: Value) -> Value {
    args["scene_id"] = json!("demo_car");
    if let Ok(scene) = engine.scene("demo_car", "main") {
        args["expected_scene_version"] = json!(scene.version_id);
    }
    let response = engine.invoke(tool, args);
    assert!(response.error.is_none(), "{tool}: {:?}", response.error);
    response.data.unwrap()
}
#[allow(clippy::too_many_arguments)]
fn part(
    engine: &Engine,
    id: &str,
    spec: Value,
    position: [f64; 3],
    scale: [f64; 3],
    wheel: bool,
    color: [f64; 4],
    metallic: f64,
) {
    call(
        engine,
        "geometry.primitive.create",
        json!({"entity_id":id,"name":id.replace('_'," "),"tags":["car",id],"spec":spec}),
    );
    let q = if wheel {
        let v = std::f64::consts::FRAC_1_SQRT_2;
        [v, 0., 0., v]
    } else {
        [0., 0., 0., 1.]
    };
    call(
        engine,
        "geometry.transform",
        json!({"entity_id":id,"transform":{"translation":position,"rotation":q,"scale":scale}}),
    );
    let mut material = MaterialDef::default_neutral();
    material.id = format!("mat_{id}");
    material.name = id.replace('_', " ");
    material.base_color = color;
    material.metallic = metallic;
    material.roughness = if metallic > 0. { 0.25 } else { 0.65 };
    call(
        engine,
        "material.assign",
        json!({"entity_id":id,"material":material}),
    );
}
pub fn build(engine: &Engine) -> Value {
    call(
        engine,
        "scene.create",
        json!({"id":"demo_car","name":"Aster coupe — headless export regression"}),
    );
    let red = [0.55, 0.025, 0.04, 1.];
    let rubber = [0.025, 0.03, 0.035, 1.];
    let metal = [0.6, 0.65, 0.7, 1.];
    let glass = [0.035, 0.13, 0.21, 1.];
    part(
        engine,
        "lower_body",
        json!({"primitive":"box","size":[4200,1720,470]}),
        [0., 0., 640.],
        [1.; 3],
        false,
        red,
        0.7,
    );
    part(
        engine,
        "hood",
        json!({"primitive":"sphere","radius":1,"segments":32}),
        [1200., 0., 860.],
        [950., 850., 220.],
        false,
        red,
        0.7,
    );
    part(
        engine,
        "rear_deck",
        json!({"primitive":"sphere","radius":1,"segments":32}),
        [-1550., 0., 850.],
        [620., 850., 220.],
        false,
        red,
        0.7,
    );
    part(
        engine,
        "glass_cabin",
        json!({"primitive":"sphere","radius":1,"segments":32}),
        [-240., 0., 920.],
        [1280., 760., 610.],
        false,
        glass,
        0.2,
    );
    part(
        engine,
        "roof",
        json!({"primitive":"sphere","radius":1,"segments":24}),
        [-350., 0., 1410.],
        [700., 630., 150.],
        false,
        red,
        0.7,
    );
    for (axle, x) in [("front", 1350.), ("rear", -1350.)] {
        for (side, y) in [("left", 900.), ("right", -900.)] {
            part(
                engine,
                &format!("{axle}_{side}_tire"),
                json!({"primitive":"torus","major_radius":285,"minor_radius":100,"major_segments":32,"minor_segments":16}),
                [x, y, 385.],
                [1.; 3],
                true,
                rubber,
                0.,
            );
            part(
                engine,
                &format!("{axle}_{side}_rim"),
                json!({"primitive":"cylinder","radius":235,"height":210,"segments":32}),
                [x, y, 385.],
                [1.; 3],
                true,
                metal,
                0.9,
            );
            part(
                engine,
                &format!("{axle}_{side}_hub"),
                json!({"primitive":"cylinder","radius":75,"height":225,"segments":24}),
                [x, y, 385.],
                [1.; 3],
                true,
                rubber,
                0.3,
            );
        }
    }
    for (side, y) in [("left", 620.), ("right", -620.)] {
        part(
            engine,
            &format!("{side}_headlight"),
            json!({"primitive":"box","size":[65,320,100]}),
            [2105., y, 760.],
            [1.; 3],
            false,
            [0.8, 0.9, 1., 1.],
            0.3,
        );
        part(
            engine,
            &format!("{side}_tail_light"),
            json!({"primitive":"box","size":[65,320,90]}),
            [-2105., y, 760.],
            [1.; 3],
            false,
            [0.9, 0.01, 0.02, 1.],
            0.1,
        );
        part(
            engine,
            &format!("{side}_mirror"),
            json!({"primitive":"sphere","radius":1,"segments":16}),
            [450., y.signum() * 940., 1130.],
            [170., 100., 70.],
            false,
            red,
            0.7,
        );
    }
    part(
        engine,
        "front_grille",
        json!({"primitive":"box","size":[70,700,160]}),
        [2110., 0., 560.],
        [1.; 3],
        false,
        rubber,
        0.,
    );
    part(
        engine,
        "rear_bumper",
        json!({"primitive":"box","size":[100,1550,110]}),
        [-2120., 0., 470.],
        [1.; 3],
        false,
        rubber,
        0.,
    );
    call(
        engine,
        "scene.snapshot",
        json!({"label":"car-before-export"}),
    );
    let bounds = call(engine, "scene.bounds", json!({}));
    let qa = call(engine, "qa.run", json!({}));
    let bundle = call(engine, "viewer.bundle.create", json!({}));
    let mut exports = Vec::new();
    for format in ["glb", "stl", "obj", "step", "iges", "3mf", "fbx", "usda"] {
        let meta = call(engine, "export.create", json!({"format":format}));
        let verified = call(
            engine,
            "export.verify",
            json!({"export_id":meta["export_id"]}),
        );
        assert_eq!(verified["valid"], true, "{format}");
        exports.push(json!({"artifact":meta,"verification":verified}));
    }
    json!({"scene":"demo_car","bounds":bounds,"qa":qa,"bundle":bundle,"exports":exports,"limitations":["Stylized overlapping mesh parts; not a manufacturable car or certified mechanical design.","QA overlap warnings are expected for intentionally intersecting body details.","Exchange profiles have the limitations listed in each artifact."]})
}
fn main() {
    let root = std::env::var("SPLENDOR_DATA_DIR").unwrap_or_else(|_| ".splendor-data/car".into());
    let engine = Engine::open(root).unwrap();
    println!("{}", serde_json::to_string_pretty(&build(&engine)).unwrap());
}
