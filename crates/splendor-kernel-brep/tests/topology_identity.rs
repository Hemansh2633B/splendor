use serde_json::{json, Value};
use splendor_core::{ErrorCode, Transform3D};
use splendor_kernel::*;
use splendor_kernel_brep::*;
use std::collections::BTreeMap;
fn scope() -> TopologyScope {
    TopologyScope {
        scene_id: "scene".into(),
        entity_id: "part".into(),
        scene_version: "scene_v00001".into(),
    }
}
fn block() -> GeometryHandle {
    TruckBrepKernel
        .create_primitive(PrimitiveSpec::Box {
            size: [100., 70., 30.],
        })
        .unwrap()
}
fn selector(kind: &str, extra: Value) -> TopologySelector {
    let mut v = json!({"schema_version":1,"kind":kind,"units":"mm","distance_tolerance_mm":0.01,"area_tolerance_mm2":0.001});
    v.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    serde_json::from_value(v).unwrap()
}
#[test]
fn box_semantics_units_orientation_and_ambiguity() {
    let k = TruckBrepKernel;
    let h = block();
    let ctx = scope();
    let s = selector("face", json!({"geometry_type":"plane"}));
    let faces = k.select_topology(&h, &ctx, &s).unwrap();
    assert_eq!(faces.candidates.len(), 6);
    for d in &faces.candidates {
        assert!(d.normal.is_some());
        assert!(d.area_mm2.unwrap() > 0.);
        assert_eq!(d.coordinate_frame, "resource_local");
    }
    for (normal, area, offset) in [
        ([0., 0., 1.], 7000., 15.),
        ([0., 0., -1.], 7000., 15.),
        ([1., 0., 0.], 2100., 50.),
        ([0., 1., 0.], 3000., 35.),
    ] {
        let top = selector(
            "face",
            json!({"geometry_type":"plane","normal":{"direction":normal,"angular_tolerance_rad":0.000001},"area_mm2":{"min":area,"max":area},"plane_offset_mm":{"min":offset,"max":offset},"require_unique":true}),
        );
        let found = k.select_topology(&h, &ctx, &top).unwrap();
        assert_eq!(found.candidates.len(), 1);
        assert_eq!(found.candidates[0].normal.unwrap(), normal);
    }
    let broad = selector("face", json!({"require_unique":true}));
    assert_eq!(
        k.select_topology(&h, &ctx, &broad).unwrap_err().code,
        ErrorCode::TopologyAmbiguous
    );
    let none = selector(
        "face",
        json!({"geometry_type":"plane","area_mm2":{"min":99999.,"max":100000.},"require_unique":true}),
    );
    assert_eq!(
        k.select_topology(&h, &ctx, &none).unwrap_err().code,
        ErrorCode::TopologyNoMatch
    );
    let edges=k.select_topology(&h,&ctx,&selector("edge",json!({"length_mm":{"min":100.,"max":100.},"direction":{"direction":[1.,0.,0.],"angular_tolerance_rad":0.000001}}))).unwrap();
    assert_eq!(edges.candidates.len(), 4);
    let vertex=k.select_topology(&h,&ctx,&selector("vertex",json!({"position_mm":{"min":[50.,35.,15.],"max":[50.,35.,15.]},"require_unique":true}))).unwrap();
    assert_eq!(vertex.candidates[0].adjacent_ids.len(), 6);
    let adjacent = selector(
        "edge",
        json!({"adjacent_ids":[vertex.candidates[0].reference.topology_id]}),
    );
    assert_eq!(
        k.select_topology(&h, &ctx, &adjacent)
            .unwrap()
            .candidates
            .len(),
        3
    );
    assert_eq!(
        serde_json::to_value(&faces).unwrap(),
        serde_json::to_value(k.select_topology(&h, &ctx, &s).unwrap()).unwrap()
    );
}
#[test]
fn cylinder_and_explicit_unsupported_predicates() {
    let k = TruckBrepKernel;
    let h = k
        .create_primitive(PrimitiveSpec::Cylinder {
            radius: 10.,
            height: 20.,
            segments: 32,
        })
        .unwrap();
    let faces = k
        .select_topology(&h, &scope(), &selector("face", json!({})))
        .unwrap();
    assert!(faces.candidates.iter().any(|d| d.geometry_type != "plane"));
    let planar = k
        .select_topology(
            &h,
            &scope(),
            &selector("face", json!({"geometry_type":"plane"})),
        )
        .unwrap();
    assert_eq!(planar.candidates.len(), 2);
    let end=k.select_topology(&h,&scope(),&selector("face",json!({"geometry_type":"plane","normal":{"direction":[0.,0.,1.],"angular_tolerance_rad":0.001},"require_unique":true}))).unwrap();
    assert!((end.candidates[0].area_mm2.unwrap() - std::f64::consts::PI * 100.).abs() < 2.);
    assert!(!k
        .select_topology(&h, &scope(), &selector("edge", json!({})))
        .unwrap()
        .candidates
        .is_empty());
    for s in [
        selector("edge", json!({"convexity":"convex"})),
        selector("face", json!({"geometry_type":"cylinder"})),
    ] {
        assert_eq!(
            k.select_topology(&h, &scope(), &s).unwrap_err().code,
            ErrorCode::UnsupportedCapability
        );
    }
    let bad = selector(
        "face",
        json!({"normal":{"direction":[0.,0.,0.],"angular_tolerance_rad":0.1}}),
    );
    assert_eq!(
        k.select_topology(&h, &scope(), &bad).unwrap_err().code,
        ErrorCode::InvalidArgument
    );
    assert!(serde_json::from_value::<TopologySelector>(
        json!({"kind":"face","expression":"run code"})
    )
    .is_err());
}
#[test]
fn resource_identity_and_unknown_boolean_history_are_not_semantic_identity() {
    let k = TruckBrepKernel;
    let h = block();
    let ctx = scope();
    let top = selector(
        "face",
        json!({"geometry_type":"plane","normal":{"direction":[0.,0.,1.],"angular_tolerance_rad":0.001},"plane_offset_mm":{"min":15.,"max":15.},"require_unique":true}),
    );
    let r = k.select_topology(&h, &ctx, &top).unwrap().candidates[0]
        .reference
        .clone();
    assert_eq!(
        k.resolve_topology(&h, &h, &ctx, &r, None).unwrap().outcome,
        TopologyOutcome::Valid
    );
    let mut next = ctx.clone();
    next.scene_version = "scene_v00002".into();
    assert_eq!(
        k.resolve_topology(&h, &h, &next, &r, None).unwrap().outcome,
        TopologyOutcome::Preserved
    );
    let clone: GeometryHandle = serde_json::from_slice(&serde_json::to_vec(&h).unwrap()).unwrap();
    k.validate_reference(&clone, &r).unwrap();
    let mut corrupt = r.clone();
    corrupt.content_hash = "bad".into();
    assert_eq!(
        k.validate_reference(&h, &corrupt).unwrap_err().code,
        ErrorCode::InvalidTopologyReference
    );
    corrupt = r.clone();
    corrupt.topology_id = "missing".into();
    assert!(k.validate_reference(&h, &corrupt).is_err());
    corrupt = r.clone();
    corrupt.backend_version = "bad".into();
    assert!(k.validate_reference(&h, &corrupt).is_err());
    assert!(k.validate_reference(&block(), &r).is_err());
    let tool = k
        .create_primitive(PrimitiveSpec::Box {
            size: [94., 64., 40.],
        })
        .unwrap();
    let tool = k
        .apply_transform(&tool, &Transform3D::from_translation(0., 0., 8.))
        .unwrap();
    let cut = k
        .boolean_operation(BooleanOperation::Difference, &h, &tool, 0.05)
        .unwrap();
    let result = k.resolve_topology(&h, &cut, &next, &r, Some(&top)).unwrap();
    assert_eq!(result.outcome, TopologyOutcome::Unknown);
    assert!(result.current.is_none());
    assert!(matches!(result.lineage.relation, LineageRelation::Unknown));
    assert!(!result.semantic_candidates.unwrap().candidates.is_empty());
    assert!(k.validate_reference(&cut, &r).is_err());
    let other = k
        .apply_transform(&h, &Transform3D::from_translation(25., 20., 5.))
        .unwrap();
    let union = k
        .boolean_operation(BooleanOperation::Union, &h, &other, 0.05)
        .unwrap();
    assert!(matches!(
        k.reference_lineage(&h, &union, &next, &r).unwrap().relation,
        LineageRelation::Unknown
    ));
    let report = k.validate(&cut).unwrap();
    assert_eq!(report["face_edge_incidence"], "PASS");
    assert_eq!(report["self_intersection"], "NOT_RUN");
}
#[test]
fn feature_topology_guard_refuses_changed_upstream_and_keeps_unrelated_cache() {
    let k = TruckBrepKernel;
    let mut plan = BrepFeaturePlan {
        features: BTreeMap::from([
            (
                "base".into(),
                BrepFeature::Primitive {
                    spec: PrimitiveSpec::Box {
                        size: [100., 70., 30.],
                    },
                },
            ),
            (
                "unrelated".into(),
                BrepFeature::Primitive {
                    spec: PrimitiveSpec::Cube { size: 2. },
                },
            ),
        ]),
        output: "base".into(),
    };
    let first = plan.reconstruct(None, &BTreeMap::new()).unwrap();
    let h = &first.geometry["base"];
    let reference = k
        .select_topology(h, &scope(), &selector("face", json!({})))
        .unwrap()
        .candidates[0]
        .reference
        .clone();
    plan.features.insert(
        "guard".into(),
        BrepFeature::TopologyGuard {
            input: "base".into(),
            reference,
        },
    );
    plan.output = "guard".into();
    let stored = first
        .geometry
        .values()
        .map(|h| (h.resource_id.clone(), h.clone()))
        .collect();
    let guarded = plan.reconstruct(Some(&first.history), &stored).unwrap();
    assert!(guarded.reused.contains(&"unrelated".to_string()));
    plan.features.insert(
        "base".into(),
        BrepFeature::Primitive {
            spec: PrimitiveSpec::Box {
                size: [101., 70., 30.],
            },
        },
    );
    let stored = guarded
        .geometry
        .values()
        .map(|h| (h.resource_id.clone(), h.clone()))
        .collect();
    let err = plan
        .reconstruct(Some(&guarded.history), &stored)
        .err()
        .unwrap()
        .into_splendor_error("test");
    assert_eq!(err.code, ErrorCode::UnresolvedTopologyDependency);
}

#[test]
fn versioned_schema_snapshots_match_runtime_types() {
    for (actual, text) in [
        (
            serde_json::to_value(schemars::schema_for!(TopologyReference)).unwrap(),
            include_str!("../../../docs/schemas/topology-reference-v1.json"),
        ),
        (
            serde_json::to_value(schemars::schema_for!(TopologyLineage)).unwrap(),
            include_str!("../../../docs/schemas/topology-lineage-v1.json"),
        ),
        (
            serde_json::to_value(schemars::schema_for!(TopologySelector)).unwrap(),
            include_str!("../../../docs/schemas/topology-selector-v1.json"),
        ),
    ] {
        let mut saved: Value = serde_json::from_str(text).unwrap();
        saved.as_object_mut().unwrap().remove("$id");
        assert_eq!(actual, saved);
    }
}
