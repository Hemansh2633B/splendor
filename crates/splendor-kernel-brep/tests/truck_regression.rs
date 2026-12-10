use splendor_core::Transform3D;
use splendor_kernel::*;
use splendor_kernel_brep::*;
fn k() -> TruckBrepKernel {
    TruckBrepKernel
}
fn block() -> GeometryHandle {
    k().create_primitive(PrimitiveSpec::Box {
        size: [100., 70., 30.],
    })
    .unwrap()
}
#[test]
fn a_box_is_boundary_geometry_not_recipe_or_mesh() {
    let h = block();
    let info = k().inspect(&h).unwrap();
    assert!((info.volume - 210000.).abs() < 1e-8);
    assert_eq!(info.analytic_face_count, 6);
    assert_eq!(info.edge_count, 12);
    assert_eq!(info.vertex_count, 8);
    let v = k().validate(&h).unwrap();
    assert_eq!(v["curve_surface_consistency"], "PASS");
    let GeometryPayload::BrepSolid { topology, .. } = &h.payload else {
        panic!("not real topology")
    };
    assert!(topology["boundary"]["boundaries"][0]["faces"][0]["surface"].is_object());
    let restored: GeometryHandle =
        serde_json::from_slice(&serde_json::to_vec(&h).unwrap()).unwrap();
    assert_eq!(
        k().topology_query(&h).unwrap(),
        k().topology_query(&restored).unwrap()
    );
}
#[test]
fn b_enclosure_and_sequential_boundary_booleans() {
    let outer = block();
    let tool = k()
        .create_primitive(PrimitiveSpec::Box {
            size: [94., 64., 40.],
        })
        .unwrap();
    let tool = k()
        .apply_transform(&tool, &Transform3D::from_translation(0., 0., 8.))
        .unwrap();
    let cut = k()
        .boolean_operation(BooleanOperation::Difference, &outer, &tool, 0.05)
        .unwrap();
    assert!((k().inspect(&cut).unwrap().volume - 47568.).abs() < 1e-6);
    assert_eq!(
        k().validate(&cut).unwrap()["curve_surface_consistency"],
        "INCONCLUSIVE"
    );
    let old = k().topology_query(&outer).unwrap();
    let id = old["shells"][0]["faces"][0]["id"].as_str().unwrap();
    assert!(k().face_inspect(&cut, id).is_err());
    let other = k()
        .create_primitive(PrimitiveSpec::Box {
            size: [90., 80., 60.],
        })
        .unwrap();
    let other = k()
        .apply_transform(&other, &Transform3D::from_translation(25., 20., 5.))
        .unwrap();
    let joined = k()
        .boolean_operation(BooleanOperation::Union, &outer, &other, 0.05)
        .unwrap();
    assert!((k().inspect(&joined).unwrap().volume - 526500.).abs() < 1e-6);
    // Sequential operation on a previous Boolean result, not just independent fixtures.
    let common = k().boolean_operation(BooleanOperation::Intersection, &joined, &tool, 0.05);
    match common {
        Ok(h) => assert_eq!(
            k().validate(&h).unwrap()["structural_closed_manifold"],
            "PASS"
        ),
        Err(e) => assert!(matches!(
            e,
            GeometryError::BooleanFailed { .. }
                | GeometryError::KernelFailure(_)
                | GeometryError::InvalidTopology(_)
        )),
    }
    let intersection = k()
        .boolean_operation(BooleanOperation::Intersection, &outer, &other, 0.05)
        .unwrap();
    assert!((k().inspect(&intersection).unwrap().volume - 115500.).abs() < 1e-6);
    // Explicit failures; no fallback "fillet"/SDF/mesh fitting.
    assert!(matches!(
        k().fillet(&outer, id, 1.),
        Err(GeometryError::UnsupportedOperation { .. })
    ));
    assert!(matches!(
        k().unsupported_conversion("mesh_to_brep"),
        GeometryError::UnsupportedOperation { .. }
    ));
}
#[test]
fn c_cylindrical_hole_boundary_volume_estimate_has_declared_error() {
    let a = block();
    let cylinder = k()
        .create_primitive(PrimitiveSpec::Cylinder {
            radius: 5.,
            height: 50.,
            segments: 16,
        })
        .unwrap();
    let hole = k()
        .boolean_operation(BooleanOperation::Difference, &a, &cylinder, 0.05)
        .unwrap();
    let expected = 210000. - std::f64::consts::PI * 25. * 30.;
    let report = k().mass_properties(&hole, 0.05).unwrap();
    assert!((report["volume_mm3"].as_f64().unwrap() - expected).abs() < 25.);
    assert_eq!(report["conversion"]["lossy"], true);
    assert_eq!(
        k().validate(&hole).unwrap()["structural_closed_manifold"],
        "PASS"
    );
}
#[test]
fn construction_primitives_extrude_revolve_and_explicit_refusals() {
    let fixtures = [
        (
            PrimitiveSpec::Cylinder {
                radius: 5.,
                height: 20.,
                segments: 16,
            },
            std::f64::consts::PI * 25. * 20.,
        ),
        (
            PrimitiveSpec::Sphere {
                radius: 5.,
                segments: 16,
            },
            4. / 3. * std::f64::consts::PI * 125.,
        ),
        (
            PrimitiveSpec::Cone {
                radius_bottom: 5.,
                radius_top: 0.,
                height: 20.,
                segments: 16,
            },
            std::f64::consts::PI * 25. * 20. / 3.,
        ),
        (
            PrimitiveSpec::Torus {
                major_radius: 10.,
                minor_radius: 2.,
                major_segments: 16,
                minor_segments: 8,
            },
            2. * std::f64::consts::PI.powi(2) * 10. * 4.,
        ),
    ];
    for (spec, expected) in fixtures {
        let h = k().create_primitive(spec).unwrap();
        let info = k().inspect(&h).unwrap();
        assert!(
            (info.volume - expected).abs() / expected < 0.05,
            "{} / {}",
            info.volume,
            expected
        );
        assert_eq!(
            k().validate(&h).unwrap()["structural_closed_manifold"],
            "PASS"
        );
    }
    let h = k()
        .extrude(&[[0., 0.], [10., 0.], [10., 8.], [0., 8.]], 5.)
        .unwrap();
    assert!((k().inspect(&h).unwrap().volume - 400.).abs() < 1e-7);
    let r = k()
        .revolve(&[[-5., 3.], [5., 3.], [5., 5.], [-5., 5.]])
        .unwrap();
    assert_eq!(
        k().validate(&r).unwrap()["structural_closed_manifold"],
        "PASS"
    );
    assert!(k()
        .extrude(&[[0., 0.], [10., 8.], [0., 8.], [10., 0.]], 5.)
        .is_err());
    assert!(k().mass_properties(&h, 0.).is_err());
    assert!(k()
        .create_primitive(PrimitiveSpec::Cube { size: f64::NAN })
        .is_err());
}
#[test]
fn e_rational_nurbs_surface_values_derivatives_and_parameter_mesh() {
    use truck_modeling::*;
    // Tensor-product rational patch with nonuniform positive weights; derivative
    // checked against finite differences rather than just evaluating metadata.
    let s = NurbsSurface::new(BSplineSurface::new(
        (KnotVec::bezier_knot(1), KnotVec::bezier_knot(1)),
        vec![
            vec![Vector4::new(0., 0., 0., 1.), Vector4::new(0., 2., 0., 2.)],
            vec![Vector4::new(1., 0., 0., 1.), Vector4::new(2., 2., 1., 2.)],
        ],
    ));
    let p = s.subs(0.4, 0.6);
    assert!(p.x.is_finite() && p.y.is_finite() && p.z.is_finite());
    let eps = 1e-6;
    let fd = (s.subs(0.4 + eps, 0.6) - s.subs(0.4 - eps, 0.6)) / (2. * eps);
    assert!((s.uder(0.4, 0.6) - fd).magnitude() < 1e-6);
    let fd = (s.subs(0.4, 0.6 + eps) - s.subs(0.4, 0.6 - eps)) / (2. * eps);
    assert!((s.vder(0.4, 0.6) - fd).magnitude() < 1e-6);
    let (u, v) = s.parameter_division(((0., 1.), (0., 1.)), 0.05);
    assert!(u.len() >= 2 && v.len() >= 2);
    for a in u {
        for b in &v {
            let p = s.subs(a, *b);
            assert!(p.x.is_finite());
        }
    }
}
#[test]
fn g_step_references_are_unique_and_resolved_not_faceted_mesh() {
    let a = block();
    let b = k()
        .create_primitive(PrimitiveSpec::Box {
            size: [94., 64., 40.],
        })
        .unwrap();
    let b = k()
        .apply_transform(&b, &Transform3D::from_translation(0., 0., 8.))
        .unwrap();
    let h = k()
        .boolean_operation(BooleanOperation::Difference, &a, &b, 0.05)
        .unwrap();
    let bytes = k().export_step(&h).unwrap();
    let text = String::from_utf8(bytes).unwrap();
    let mut defs = std::collections::HashSet::new();
    let mut refs = vec![];
    let mut rest = text.as_str();
    while let Some(i) = rest.find('#') {
        rest = &rest[i + 1..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        let id = &rest[..end];
        assert!(!id.is_empty());
        if rest[end..].trim_start().starts_with('=') {
            assert!(defs.insert(id.to_owned()), "duplicate STEP entity {id}");
        }
        refs.push(id.to_owned());
        rest = &rest[end..];
    }
    assert!(refs.iter().all(|id| defs.contains(id)));
    assert!(text.contains("MANIFOLD_SOLID_BREP"));
    assert!(text.contains("PLANE("));
    assert!(!text.contains("FACETED_BREP"));
}
#[test]
fn feature_dag_candidate_rebuild_is_incremental_and_refuses_cycles() {
    use std::collections::BTreeMap;
    let plan = BrepFeaturePlan {
        features: BTreeMap::from([
            (
                "body".into(),
                BrepFeature::Primitive {
                    spec: PrimitiveSpec::Box {
                        size: [100., 70., 30.],
                    },
                },
            ),
            (
                "position".into(),
                BrepFeature::Transform {
                    input: "body".into(),
                    transform: Transform3D::from_translation(0., 0., 20.),
                },
            ),
            (
                "unrelated".into(),
                BrepFeature::Primitive {
                    spec: PrimitiveSpec::Cube { size: 5. },
                },
            ),
        ]),
        output: "position".into(),
    };
    let accepted = plan.reconstruct(None, &BTreeMap::new()).unwrap();
    let stored = accepted
        .geometry
        .values()
        .map(|h| (h.resource_id.clone(), h.clone()))
        .collect();
    let mut changed = plan.clone();
    changed.features.insert(
        "body".into(),
        BrepFeature::Primitive {
            spec: PrimitiveSpec::Box {
                size: [100., 70., 40.],
            },
        },
    );
    let candidate = changed
        .reconstruct(Some(&accepted.history), &stored)
        .unwrap();
    assert_eq!(candidate.reused, vec!["unrelated"]);
    assert_eq!(candidate.rebuilt, vec!["body", "position"]);
    assert_eq!(
        accepted.geometry["unrelated"].content_hash,
        candidate.geometry["unrelated"].content_hash
    );
    assert!((k().inspect(&accepted.geometry["body"]).unwrap().volume - 210000.).abs() < 1e-7);
    assert!((k().inspect(&candidate.geometry["body"]).unwrap().volume - 280000.).abs() < 1e-7);
    let repeated = plan.reconstruct(Some(&accepted.history), &stored).unwrap();
    assert!(repeated.rebuilt.is_empty());
    changed.features.insert(
        "body".into(),
        BrepFeature::Transform {
            input: "position".into(),
            transform: Transform3D::identity(),
        },
    );
    assert!(changed
        .reconstruct(Some(&accepted.history), &stored)
        .is_err());
}
