//! Reproducible debug/release topology baseline; no cross-kernel performance claim.
use serde_json::{json, Value};
use splendor_core::Transform3D;
use splendor_kernel::{BooleanOperation, GeometryKernel, PrimitiveSpec};
use splendor_kernel_brep::*;
use splendor_storage::SplendorStore;
use std::{collections::BTreeMap, time::Instant};
fn measure<T>(rows: &mut Vec<Value>, stage: &str, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let value = f();
    rows.push(json!({"stage":stage,"elapsed_us":start.elapsed().as_secs_f64()*1e6}));
    value
}
fn selector(kind: &str) -> TopologySelector {
    serde_json::from_value(json!({"schema_version":1,"kind":kind,"units":"mm","distance_tolerance_mm":0.05,"area_tolerance_mm2":0.01})).unwrap()
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let k = TruckBrepKernel;
    let mut cases = vec![];
    for cuts in [0, 1, 2, 4] {
        let mut h = k.create_primitive(PrimitiveSpec::Box {
            size: [100., 70., 30.],
        })?;
        for i in 0..cuts {
            let tool = k.create_primitive(PrimitiveSpec::Box {
                size: [7., 12., 40.],
            })?;
            let tool = k.apply_transform(
                &tool,
                &Transform3D::from_translation(-35. + i as f64 * 20., 0., 0.),
            )?;
            h = k.boolean_operation(BooleanOperation::Difference, &h, &tool, 0.05)?;
        }
        let scope = TopologyScope {
            scene_id: "benchmark".into(),
            entity_id: "part".into(),
            scene_version: format!("resource:{}", h.resource_id),
        };
        let mut rows = vec![];
        let descriptors = measure(&mut rows, "enumeration", || {
            k.topology_descriptors(&h, &scope, 0.05)
        })?;
        let faces = measure(&mut rows, "face_selection", || {
            k.select_topology(&h, &scope, &selector("face"))
        })?;
        let edges = measure(&mut rows, "edge_selection", || {
            k.select_topology(&h, &scope, &selector("edge"))
        })?;
        let reference = &faces.candidates[0].reference;
        let mut adjacent = selector("edge");
        adjacent.adjacent_ids = vec![reference.topology_id.clone()];
        let adjacency = measure(&mut rows, "adjacency_selection", || {
            k.select_topology(&h, &scope, &adjacent)
        })?;
        measure(&mut rows, "lineage_retrieval", || {
            k.reference_lineage(&h, &h, &scope, reference)
        })?;
        let dir = tempfile::tempdir()?;
        let store = SplendorStore::open(dir.path())?;
        measure(
            &mut rows,
            "geometry_and_reference_persist",
            || -> Result<(), Box<dyn std::error::Error>> {
                store.store_geometry(&h)?;
                std::fs::write(
                    dir.path().join("reference.json"),
                    serde_json::to_vec(reference)?,
                )?;
                Ok(())
            },
        )?;
        measure(
            &mut rows,
            "reference_reload_and_validate",
            || -> Result<(), Box<dyn std::error::Error>> {
                let r: TopologyReference =
                    serde_json::from_slice(&std::fs::read(dir.path().join("reference.json"))?)?;
                let loaded = store
                    .load_geometry(&r.resource_id)?
                    .ok_or("missing resource")?;
                k.validate_reference(&loaded, &r)?;
                Ok(())
            },
        )?;
        let mut plan = BrepFeaturePlan {
            features: BTreeMap::from([
                (
                    "base".into(),
                    BrepFeature::Primitive {
                        spec: PrimitiveSpec::Cube { size: 10. },
                    },
                ),
                (
                    "unrelated".into(),
                    BrepFeature::Primitive {
                        spec: PrimitiveSpec::Cube { size: 2. },
                    },
                ),
                (
                    "placed".into(),
                    BrepFeature::Transform {
                        input: "base".into(),
                        transform: Transform3D::from_translation(0., 0., 5.),
                    },
                ),
            ]),
            output: "placed".into(),
        };
        let first = plan.reconstruct(None, &BTreeMap::new())?;
        let stored = first
            .geometry
            .values()
            .map(|h| (h.resource_id.clone(), h.clone()))
            .collect();
        let reused = measure(&mut rows, "feature_rebuild_all_reused", || {
            plan.reconstruct(Some(&first.history), &stored)
        })?;
        plan.features.insert(
            "base".into(),
            BrepFeature::Primitive {
                spec: PrimitiveSpec::Cube { size: 11. },
            },
        );
        let rebuilt = measure(&mut rows, "feature_rebuild_changed", || {
            plan.reconstruct(Some(&first.history), &stored)
        })?;
        let rss = std::fs::read_to_string("/proc/self/status")
            .ok()
            .and_then(|s| {
                s.lines()
                    .find(|l| l.starts_with("VmHWM:"))
                    .map(str::to_owned)
            });
        cases.push(json!({"rectangular_cuts":cuts,"topology_count":descriptors.len(),"face_candidates":faces.candidates.len(),"edge_candidates":edges.candidates.len(),"adjacent_candidates":adjacency.candidates.len(),"reused_nodes":reused.reused,"changed_rebuilt":rebuilt.rebuilt,"changed_reused":rebuilt.reused,"process_cumulative_peak_rss":rss,"stages":rows}));
    }
    println!(
        "{}",
        serde_json::to_string_pretty(
            &json!({"schema_version":1,"backend":TRUCK_VERSION,"profile":if cfg!(debug_assertions){"debug"}else{"release"},"samples_per_case":1,"notes":"single-sample baseline; RSS is cumulative process high-water, not allocations; fixture construction excluded","cases":cases})
        )?
    );
    Ok(())
}
