//! Exercise the actual public tool catalog, including honest refusal paths.
//! Run after supra_mk4 in the same storage. Not a claim all product features exist.
use serde_json::{json, Value};
use splendor_operations::Engine;
use std::{collections::BTreeSet, time::Instant};
struct Exercise {
    engine: Engine,
    rows: Vec<Value>,
}
impl Exercise {
    fn run(&mut self, tool: &str, mut args: Value, expect_error: bool) -> Value {
        if args.get("scene_id").is_none() {
            args["scene_id"] = json!("supra_engineering");
        }
        if args.get("expected_scene_version").is_none() {
            if let Some(id) = args["scene_id"].as_str() {
                if let Ok(s) = self.engine.scene(id, "main") {
                    args["expected_scene_version"] = json!(s.version_id);
                }
            }
        }
        let start = Instant::now();
        let r = self.engine.invoke(tool, args);
        self.rows.push(json!({"tool":tool,"elapsed_ms":start.elapsed().as_secs_f64()*1000.,"expected_error":expect_error,"error":r.error,"result_scene_version":r.resulting_scene_version}));
        if expect_error {
            assert!(r.error.is_some(), "{tool}: expected explicit refusal");
        } else {
            assert!(r.error.is_none(), "{tool}: {:?}", r.error);
        }
        r.data.unwrap_or(Value::Null)
    }
    fn block(&mut self, id: &str, size: [f64; 3]) {
        self.run(
            "geometry.brep.primitive.create",
            json!({"entity_id":id,"spec":{"primitive":"box","size":size}}),
            false,
        );
    }
}
#[tokio::main]
async fn main() {
    let root = std::env::var("SPLENDOR_DATA_DIR")
        .expect("Set SPLENDOR_DATA_DIR to the completed Supra workspace");
    let engine = Engine::open(&root).unwrap();
    let model: Value =
        serde_json::from_slice(&std::fs::read("artifacts/supra/build-report.json").unwrap())
            .unwrap();
    let mut x = Exercise {
        engine,
        rows: vec![],
    };
    let capabilities = x.run("system.capabilities", json!({}), false);
    x.run("scene.list", json!({}), false);
    x.run("scene.inspect", json!({"scene_id":"supra_mk4"}), false);
    x.run(
        "scene.create",
        json!({"id":"supra_engineering","name":"Supra feature exercise — separate boundary parts"}),
        false,
    );
    x.block("mount", [100., 70., 30.]);
    let selector = json!({"schema_version":1,"kind":"face","units":"mm","distance_tolerance_mm":0.01,"area_tolerance_mm2":0.01,"geometry_type":"plane","normal":{"direction":[0,0,1],"angular_tolerance_rad":0.001},"plane_offset_mm":{"min":15,"max":15},"require_unique":true});
    let selected = x.run(
        "geometry.brep.topology.query",
        json!({"entity_id":"mount","selector":selector}),
        false,
    );
    let reference = selected["candidates"][0]["reference"].clone();
    let source = reference["resource_id"].clone();
    x.run(
        "geometry.brep.face.inspect",
        json!({"entity_id":"mount","face_id":reference["topology_id"]}),
        false,
    );
    let raw = x.run(
        "geometry.brep.topology.query",
        json!({"entity_id":"mount"}),
        false,
    );
    x.run(
        "geometry.brep.edge.inspect",
        json!({"entity_id":"mount","edge_id":raw["shells"][0]["edges"][0]["id"]}),
        false,
    );
    x.run(
        "geometry.brep.topology.resolve",
        json!({"entity_id":"mount","reference":reference}),
        false,
    );
    let before = x
        .engine
        .scene("supra_engineering", "main")
        .unwrap()
        .version_id;
    x.run("scene.snapshot", json!({"label":"mount-before-cut"}), false);
    x.block("pocket_tool", [94., 64., 40.]);
    x.run("geometry.transform",json!({"entity_id":"pocket_tool","transform":{"translation":[0,0,8],"rotation":[0,0,0,1],"scale":[1,1,1]}}),false);
    x.run(
        "geometry.brep.boolean",
        json!({"lhs":"mount","rhs":"pocket_tool","operation":"difference"}),
        false,
    );
    let resolved = x.run(
        "geometry.brep.topology.resolve",
        json!({"entity_id":"mount","reference":reference,"selector":selector}),
        false,
    );
    assert_eq!(resolved["outcome"], "unknown");
    assert!(resolved["current"].is_null());
    let lineage = x.run(
        "geometry.brep.topology.lineage",
        json!({"entity_id":"mount","source_resource_id":source}),
        false,
    );
    x.run(
        "geometry.brep.face.inspect",
        json!({"entity_id":"mount","face_id":reference["topology_id"]}),
        true,
    );
    x.run(
        "geometry.brep.topology.query",
        json!({"entity_id":"mount","expected_resource_id":source}),
        true,
    );
    x.run("geometry.brep.topology.query",json!({"entity_id":"mount","selector":{"schema_version":1,"kind":"face","units":"mm","distance_tolerance_mm":0.01,"area_tolerance_mm2":0.01,"require_unique":true}}),true);
    x.run("geometry.brep.topology.query",json!({"entity_id":"mount","selector":{"schema_version":1,"kind":"edge","units":"mm","distance_tolerance_mm":0.01,"area_tolerance_mm2":0.01,"convexity":"convex"}}),true);
    x.run("geometry.brep.primitive.create",json!({"entity_id":"stale_write","expected_scene_version":before,"spec":{"primitive":"cube","size":1}}),true);
    let validation = x.run(
        "geometry.brep.validate",
        json!({"entity_id":"mount"}),
        false,
    );
    let mass = x.run(
        "geometry.brep.mass_properties",
        json!({"entity_id":"mount","tolerance_mm":0.05}),
        false,
    );
    x.run("geometry.brep.inspect", json!({"entity_id":"mount"}), false);
    let mesh = x.run(
        "geometry.brep.tessellate",
        json!({"entity_id":"mount","tolerance_mm":0.05}),
        false,
    );
    assert!(mesh["conversion"].is_object());
    let native_step = x.run(
        "geometry.brep.export.step",
        json!({"entity_id":"mount"}),
        false,
    );
    x.run(
        "export.verify",
        json!({"export_id":native_step["export_id"]}),
        true,
    );
    x.run("scene.diff", json!({"from_version":before}), false);
    x.run("geometry.brep.extrude",json!({"entity_id":"wing_mount_profile","points_mm":[[-15,-8],[15,-8],[15,8],[-15,8]],"height_mm":35}),false);
    x.run(
        "geometry.brep.revolve",
        json!({"entity_id":"hub_revolution","points_mm":[[-10,5],[10,5],[10,15],[-10,15]]}),
        false,
    );
    for (id, spec) in [
        (
            "cylinder",
            json!({"primitive":"cylinder","radius":10,"height":20}),
        ),
        (
            "cone",
            json!({"primitive":"cone","radius_bottom":12,"radius_top":4,"height":20}),
        ),
        ("sphere", json!({"primitive":"sphere","radius":12})),
        (
            "torus",
            json!({"primitive":"torus","major_radius":16,"minor_radius":4}),
        ),
        ("cube", json!({"primitive":"cube","size":12})),
    ] {
        x.run(
            "geometry.brep.primitive.create",
            json!({"entity_id":id,"spec":spec}),
            false,
        );
        x.run("geometry.brep.validate", json!({"entity_id":id}), false);
    }
    for (suffix, op) in [("union", "union"), ("intersection", "intersection")] {
        let a = format!("a_{suffix}");
        let b = format!("b_{suffix}");
        x.block(&a, [100., 70., 30.]);
        x.block(&b, [90., 80., 60.]);
        x.run("geometry.transform",json!({"entity_id":b,"transform":{"translation":[25,20,5],"rotation":[0,0,0,1],"scale":[1,1,1]}}),false);
        x.run(
            "geometry.brep.boolean",
            json!({"lhs":a,"rhs":b,"operation":op}),
            false,
        );
    }
    let mut plan = json!({"features":{"base":{"kind":"primitive","spec":{"primitive":"box","size":[100,70,30]}},"moved":{"kind":"transform","input":"base","transform":{"translation":[0,0,10],"rotation":[0,0,0,1],"scale":[1,1,1]}},"unrelated":{"kind":"primitive","spec":{"primitive":"cube","size":2}}},"output":"moved"});
    let first = x.run(
        "geometry.brep.feature.rebuild",
        json!({"entity_id":"wing_mount_profile","plan":plan}),
        false,
    );
    let cached = x.run(
        "geometry.brep.feature.rebuild",
        json!({"entity_id":"wing_mount_profile","plan":plan}),
        false,
    );
    assert_eq!(cached["reused_features"].as_array().unwrap().len(), 3);
    plan["features"]["base"]["spec"]["size"] = json!([101, 70, 30]);
    let changed = x.run(
        "geometry.brep.feature.rebuild",
        json!({"entity_id":"wing_mount_profile","plan":plan}),
        false,
    );
    assert_eq!(changed["reused_features"], json!(["unrelated"]));
    let current = x
        .engine
        .scene("supra_engineering", "main")
        .unwrap()
        .version_id;
    let guarded = json!({"features":{"base":{"kind":"primitive","spec":{"primitive":"cube","size":1}},"guard":{"kind":"topology_guard","input":"base","reference":reference}},"output":"guard"});
    x.run(
        "geometry.brep.feature.rebuild",
        json!({"entity_id":"mount","plan":guarded}),
        true,
    );
    assert_eq!(
        x.engine
            .scene("supra_engineering", "main")
            .unwrap()
            .version_id,
        current
    );
    // Explicitly exercise refusal, not invented general CAD support.
    x.run("geometry.brep.fillet", json!({"entity_id":"mount"}), true);
    x.run("geometry.brep.sweep", json!({"entity_id":"mount"}), true);
    x.run("export.create", json!({"format":"step"}), true);
    for (id, spec) in [
        (
            "mesh_capsule",
            json!({"primitive":"capsule","radius":10,"cylinder_height":20}),
        ),
        (
            "mesh_plate",
            json!({"primitive":"plane","size":[20,30],"thickness":2}),
        ),
    ] {
        x.run(
            "geometry.primitive.create",
            json!({"entity_id":id,"spec":spec}),
            false,
        );
    }
    x.run(
        "geometry.brep.boolean",
        json!({"lhs":"mount","rhs":"mesh_plate","operation":"union"}),
        true,
    );
    let job = x.run("qa.submit", json!({"scene_id":"supra_mk4"}), false);
    let job_id = job["job_id"].clone();
    x.run("jobs.list", json!({"scene_id":"supra_mk4"}), false);
    x.run("jobs.get", json!({"job_id":job_id}), false);
    x.run("jobs.cancel", json!({"job_id":job_id}), false);
    let bundle = &model["bundle"];
    x.run("viewer.annotation.create",json!({"annotation":{"annotation_id":"supra-review-001","asset_id":bundle["asset_id"],"scene_version":bundle["scene_version"],"created_at":"2026-12-09T00:00:00Z","position":{"value":[-1720,0,1150],"unit":"mm","frame":"world"},"entity_id":"high_rear_wing","text":"Stylized wing: inspect supports; no load certification.","status":"open"}}),false);
    x.run(
        "viewer.annotation.list",
        json!({"asset_id":bundle["asset_id"]}),
        false,
    );
    x.run("viewer.bundle.list", json!({"scene_id":"supra_mk4"}), false);
    x.run("scene.bounds", json!({"scene_id":"supra_mk4"}), false);
    x.run(
        "viewer.bundle.create",
        json!({"scene_id":"supra_mk4"}),
        false,
    );
    let mut used: BTreeSet<String> = x
        .rows
        .iter()
        .filter_map(|r| r["tool"].as_str().map(str::to_owned))
        .collect();
    for call in model["calls"].as_array().unwrap() {
        used.insert(call["tool"].as_str().unwrap().into());
    }
    let source_code = include_str!("../../splendor-mcp/src/lib.rs");
    let catalog = source_code
        .split("pub const TOOLS: &[&str] = &[")
        .nth(1)
        .unwrap()
        .split("];")
        .next()
        .unwrap();
    let tools: Vec<&str> = catalog
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix('"')
                .and_then(|s| s.split('"').next())
        })
        .collect();
    let unexercised: Vec<_> = tools.iter().filter(|tool| !used.contains(**tool)).collect();
    assert!(unexercised.is_empty(), "Unexercised tools: {unexercised:?}");
    println!("{}",serde_json::to_string_pretty(&json!({"catalog_tools":tools,"unexercised_tools":unexercised,"exercise_calls":x.rows,"capabilities":capabilities,"mount_validation":validation,"mount_mass_estimate":mass,"mount_native_step":native_step,"resolve_after_boolean":resolved,"lineage_record_count":lineage["records"].as_array().unwrap().len(),"feature_rebuild":{"first":first,"cached":cached,"changed":changed},"limitations":["Tool invocation coverage, not proof all options or all product features work.","Job cancellation may race completion; this does not prove preemption.","Fillet, sweep, general persistent naming, exact mass/inertia and exposed SDF modeling remain unsupported/unqualified."]})).unwrap());
}
