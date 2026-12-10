//! Reproducible bounded B-Rep microbenchmarks, not a production performance claim.
//! cargo run -p splendor-operations --example brep_bench --offline -- 3
use serde_json::{json, Value};
use splendor_core::Transform3D;
use splendor_kernel::{BooleanOperation, GeometryKernel, PrimitiveSpec, TessellationOptions};
use splendor_kernel_brep::{
    BrepFeature, BrepFeaturePlan, TruckBrepKernel, TRUCK_BACKEND, TRUCK_VERSION,
};
use splendor_operations::Engine;
use std::{collections::BTreeMap, time::Instant};
fn time<T, E: std::fmt::Display>(
    rows: &mut Vec<Value>,
    stage: &str,
    f: impl FnOnce() -> Result<T, E>,
) -> Result<T, String> {
    let start = Instant::now();
    let result = f();
    let us = start.elapsed().as_secs_f64() * 1e6;
    match result {
        Ok(v) => {
            rows.push(json!({"stage":stage,"elapsed_us":us,"status":"PASS"}));
            Ok(v)
        }
        Err(e) => {
            rows.push(json!({"stage":stage,"elapsed_us":us,"status":"FAIL","error":e.to_string()}));
            Err(e.to_string())
        }
    }
}
fn peak_kib() -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()?
        .lines()
        .find(|s| s.starts_with("VmHWM:"))?
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}
fn invoke(e: &Engine, name: &str, mut p: Value) -> Result<Value, String> {
    p["scene_id"] = json!("bench");
    if name.starts_with("geometry.") {
        p["expected_scene_version"] = json!(
            e.scene("bench", "main")
                .map_err(|e| e.to_string())?
                .version_id
        );
    }
    let r = e.invoke(name, p);
    if let Some(err) = r.error {
        return Err(format!("{err:?}"));
    }
    Ok(r.data.unwrap())
}
fn trial(cuts: usize, rows: &mut Vec<Value>) -> Result<Value, String> {
    let k = TruckBrepKernel;
    let spec = PrimitiveSpec::Box {
        size: [100., 70., 30.],
    };
    let mut solid = time(rows, "primitive_create", || {
        k.create_primitive(spec.clone())
    })?;
    let mut features = BTreeMap::from([("base".into(), BrepFeature::Primitive { spec })]);
    let mut output = "base".to_string();
    for i in 0..cuts {
        let tool_spec = PrimitiveSpec::Box {
            size: [8., 8., 40.],
        };
        let tool = k
            .create_primitive(tool_spec.clone())
            .map_err(|e| e.to_string())?;
        let tf = Transform3D::from_translation(-30. + 20. * i as f64, 0., 0.);
        let tool = k.apply_transform(&tool, &tf).map_err(|e| e.to_string())?;
        solid = time(rows, &format!("boolean_difference_{i}"), || {
            k.boolean_operation(BooleanOperation::Difference, &solid, &tool, 0.05)
        })?;
        features.insert(
            format!("tool_{i}"),
            BrepFeature::Primitive { spec: tool_spec },
        );
        features.insert(
            format!("placed_{i}"),
            BrepFeature::Transform {
                input: format!("tool_{i}"),
                transform: tf,
            },
        );
        let next = format!("cut_{i}");
        features.insert(
            next.clone(),
            BrepFeature::Boolean {
                lhs: output,
                rhs: format!("placed_{i}"),
                operation: BooleanOperation::Difference,
                tolerance_mm: 0.05,
            },
        );
        output = next;
    }
    let mesh = time(rows, "tessellation", || {
        k.tessellate(&solid, TessellationOptions::default())
    })?;
    let mass = time(rows, "mass_estimate", || k.mass_properties(&solid, 0.05))?;
    let step = time(rows, "step_export_and_structure", || k.export_step(&solid))?;
    let temp = tempfile::tempdir().map_err(|e| e.to_string())?;
    let e = Engine::open(temp.path()).map_err(|e| e.to_string())?;
    time(rows, "geometry_persist", || e.store.store_geometry(&solid))?;
    let loaded = time(rows, "geometry_reload", || {
        e.store.load_geometry(&solid.resource_id)
    })?
    .ok_or("missing resource")?;
    k.validate(&loaded).map_err(|e| e.to_string())?;
    invoke(&e, "scene.create", json!({"id":"bench"}))?;
    invoke(
        &e,
        "geometry.brep.primitive.create",
        json!({"entity_id":"part","spec":{"primitive":"cube","size":1}}),
    )?;
    let plan = BrepFeaturePlan { features, output };
    time(rows, "scene_rebuild_and_publish", || {
        invoke(
            &e,
            "geometry.brep.feature.rebuild",
            json!({"entity_id":"part","plan":plan}),
        )
    })?;
    drop(e);
    let e = time(rows, "application_reopen", || Engine::open(temp.path()))?;
    let scene = time(rows, "scene_metadata_reload", || e.scene("bench", "main"))?;
    let id = &scene.entities["part"]
        .authoritative_geometry()
        .unwrap()
        .resource_id;
    let geometry = time(rows, "scene_geometry_reload", || e.store.load_geometry(id))?
        .ok_or("missing scene resource")?;
    time(rows, "scene_geometry_reconstruct_and_inspect", || {
        k.inspect(&geometry)
    })?;
    Ok(
        json!({"triangles":mesh.indices.len(),"vertices":mesh.positions.len(),"step_bytes":step.len(),"volume_estimate_mm3":mass["volume_mm3"],"peak_process_rss_kib":peak_kib()}),
    )
}
fn main() {
    let repeats = std::env::args()
        .nth(1)
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(3)
        .clamp(1, 20);
    let mut results = vec![];
    for cuts in [1, 2, 4] {
        for sample in 0..repeats {
            let mut timings = vec![];
            let result = trial(cuts, &mut timings);
            results.push(json!({"rectangular_through_cuts":cuts,"sample":sample,"stages":timings,"output":result.as_ref().ok(),"error":result.err()}));
        }
    }
    let failures = results.iter().filter(|r| !r["error"].is_null()).count();
    println!("{}",serde_json::to_string_pretty(&json!({"backend":TRUCK_BACKEND,"backend_version":TRUCK_VERSION,"build_profile":if cfg!(debug_assertions){"debug"}else{"release"},"tolerance_mm":0.05,"native_step_import":"UNSUPPORTED_CAPABILITY; independent import validation is a separate test","memory_method":"Linux process VmHWM cumulative across stages/trials, not incremental kernel allocation","trials":results.len(),"failed_trials":failures,"results":results})).unwrap());
    if failures > 0 {
        std::process::exit(1);
    }
}
