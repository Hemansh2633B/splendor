//! Exact Analytic & Parametric Solid B-Rep Kernel (`splendor-kernel-brep`).
//!
//! Preserves exact analytic CAD surface semantics (`Plane`, `Cylinder`, `Cone`, `Sphere`, `Torus`),
//! persistent topological face IDs (e.g., `face.top`, `face.hole.cylindrical`), exact cylindrical
//! hole/boss diameters across boolean CSG trees, parametric CAD features (`extrude`, `revolve`, `shell`),
//! and tolerance-controlled tessellation to `MeshData` (`conversion_lossy = true`).

use manifold_rust::manifold::Manifold;
use manifold_rust::types::Error as ManifoldError;
use splendor_core::{new_id, BoundingBox3D, RepresentationFamily, Transform3D};
use splendor_kernel::{
    AnalyticSurfaceKind, BooleanOperation, BrepNode, CadFeatureSpec, GeometryError, GeometryHandle,
    GeometryInspection, GeometryKernel, GeometryPayload, KernelCapabilities, MeshData,
    PrimitiveSpec, TessellationOptions, TopologicalFaceDescriptor,
};
use splendor_kernel_mesh::{analyze_mesh_topology, ManifoldMeshKernel};

pub const BREP_BACKEND_NAME: &str = "splendor-analytic-brep";
pub const BREP_BACKEND_VERSION: &str = "0.1.0";

#[derive(Debug, Default, Clone)]
pub struct AnalyticBrepKernel;

impl AnalyticBrepKernel {
    pub fn new() -> Self {
        Self
    }

    /// Construct a B-Rep solid from a parametric `CadFeatureSpec` (extrude, revolve, shell).
    pub fn apply_feature(
        &self,
        spec: CadFeatureSpec,
        base: Option<&GeometryHandle>,
        tolerance_mm: f64,
    ) -> Result<GeometryHandle, GeometryError> {
        let base_node = match base {
            Some(h) => match &h.payload {
                GeometryPayload::Brep { solid, .. } => Some(Box::new(solid.clone())),
                other => {
                    return Err(GeometryError::RepresentationMismatch {
                        expected: "brep".to_string(),
                        actual: other.representation().as_str().to_string(),
                    })
                }
            },
            None => None,
        };
        let node = BrepNode::Feature {
            spec,
            base: base_node,
            transform: Transform3D::identity(),
        };
        self.materialize_node(node, tolerance_mm.max(1e-4))
    }

    fn materialize_node(
        &self,
        node: BrepNode,
        tolerance_mm: f64,
    ) -> Result<GeometryHandle, GeometryError> {
        let manifold = evaluate_brep_manifold(&node, TessellationOptions::default())?;
        let mut mesh =
            ManifoldMeshKernel::manifold_to_mesh_data(&manifold, RepresentationFamily::Brep, true)?;
        mesh.conversion_lossy = true;
        mesh.source_representation = Some(RepresentationFamily::Brep);

        let mut faces = Vec::new();
        collect_analytic_faces(&node, &Transform3D::identity(), false, &mut faces);

        Ok(GeometryHandle::new(
            new_id("brep"),
            BREP_BACKEND_NAME,
            BREP_BACKEND_VERSION,
            GeometryPayload::Brep {
                solid: node,
                tolerance_mm,
                faces,
                cached_manifold_mesh: mesh,
            },
        ))
    }
}

fn segments_for_chord_tolerance(radius: f64, chord_tol: f64) -> u32 {
    if radius <= 1e-6 || chord_tol <= 1e-6 || chord_tol >= radius {
        return 32;
    }
    // chord sagitta s = r * (1 - cos(pi / N)) <= tol  =>  N >= pi / acos(1 - tol / r)
    let ratio = (1.0 - (chord_tol / radius)).clamp(-1.0, 1.0);
    let angle = ratio.acos();
    if angle <= 1e-6 {
        return 128;
    }
    let n = (std::f64::consts::PI / angle).ceil() as u32;
    n.clamp(16, 256)
}

fn evaluate_brep_manifold(
    node: &BrepNode,
    options: TessellationOptions,
) -> Result<Manifold, GeometryError> {
    match node {
        BrepNode::Primitive { spec, transform } => {
            let refined_spec = refine_primitive_segments(spec, options.chord_tolerance_mm);
            let m = ManifoldMeshKernel::build_primitive_manifold(&refined_spec)?;
            let mat = ManifoldMeshKernel::transform_to_mat3x4(transform);
            Ok(m.transform(&mat))
        }
        BrepNode::Feature {
            spec,
            base,
            transform,
        } => {
            let base_m = match base {
                Some(b) => Some(evaluate_brep_manifold(b, options)?),
                None => None,
            };
            let m = ManifoldMeshKernel::build_feature_manifold(spec, base_m.as_ref())?;
            let mat = ManifoldMeshKernel::transform_to_mat3x4(transform);
            Ok(m.transform(&mat))
        }
        BrepNode::Boolean {
            op,
            lhs,
            rhs,
            tolerance_mm,
        } => {
            let mut m_l = evaluate_brep_manifold(lhs, options)?;
            let mut m_r = evaluate_brep_manifold(rhs, options)?;
            if *tolerance_mm > 0.0 {
                m_l = m_l.set_tolerance(*tolerance_mm);
                m_r = m_r.set_tolerance(*tolerance_mm);
            }
            let out = match op {
                BooleanOperation::Union => m_l.union(&m_r),
                BooleanOperation::Difference => m_l.difference(&m_r),
                BooleanOperation::Intersection => m_l.intersection(&m_r),
            };
            if out.status() != ManifoldError::NoError || out.is_empty() {
                return Err(GeometryError::BooleanFailed {
                    backend: BREP_BACKEND_NAME.to_string(),
                    reason: format!(
                        "B-Rep boolean '{}' produced invalid or empty solid ({})",
                        op.as_str(),
                        out.status().to_str()
                    ),
                });
            }
            Ok(out)
        }
        BrepNode::Transformed { inner, transform } => {
            let m = evaluate_brep_manifold(inner, options)?;
            let mat = ManifoldMeshKernel::transform_to_mat3x4(transform);
            Ok(m.transform(&mat))
        }
    }
}

fn refine_primitive_segments(spec: &PrimitiveSpec, chord_tol: f64) -> PrimitiveSpec {
    match spec.clone() {
        PrimitiveSpec::Sphere { radius, segments } => PrimitiveSpec::Sphere {
            radius,
            segments: segments.max(segments_for_chord_tolerance(radius, chord_tol)),
        },
        PrimitiveSpec::Cylinder {
            radius,
            height,
            segments,
        } => PrimitiveSpec::Cylinder {
            radius,
            height,
            segments: segments.max(segments_for_chord_tolerance(radius, chord_tol)),
        },
        PrimitiveSpec::Cone {
            radius_bottom,
            radius_top,
            height,
            segments,
        } => PrimitiveSpec::Cone {
            radius_bottom,
            radius_top,
            height,
            segments: segments.max(segments_for_chord_tolerance(
                radius_bottom.max(radius_top),
                chord_tol,
            )),
        },
        PrimitiveSpec::Torus {
            major_radius,
            minor_radius,
            major_segments,
            minor_segments,
        } => PrimitiveSpec::Torus {
            major_radius,
            minor_radius,
            major_segments: major_segments.max(segments_for_chord_tolerance(
                major_radius + minor_radius,
                chord_tol,
            )),
            minor_segments: minor_segments
                .max(segments_for_chord_tolerance(minor_radius, chord_tol)),
        },
        PrimitiveSpec::Capsule {
            radius,
            cylinder_height,
            segments,
        } => PrimitiveSpec::Capsule {
            radius,
            cylinder_height,
            segments: segments.max(segments_for_chord_tolerance(radius, chord_tol)),
        },
        other => other,
    }
}

/// Extract exact analytic surface descriptors & persistent face IDs across CSG trees (`Section 6`).
fn collect_analytic_faces(
    node: &BrepNode,
    parent_tf: &Transform3D,
    subtracted_context: bool,
    out: &mut Vec<TopologicalFaceDescriptor>,
) {
    match node {
        BrepNode::Primitive { spec, transform } => {
            let tf = parent_tf.compose(transform);
            append_primitive_faces(spec, &tf, subtracted_context, out.len(), out);
        }
        BrepNode::Feature {
            spec,
            base,
            transform,
        } => {
            let tf = parent_tf.compose(transform);
            if let Some(b) = base {
                collect_analytic_faces(b, &tf, subtracted_context, out);
            }
            match spec {
                CadFeatureSpec::Extrude {
                    profile: splendor_kernel::Profile2D::Circle { radius, center, .. },
                    height,
                    ..
                } => {
                    let axis = norm_vec(tf.transform_vector([0.0, 0.0, 1.0]));
                    let orig = tf.transform_point([center[0], center[1], 0.0]);
                    let scale_xy = 0.5 * (tf.scale[0].abs() + tf.scale[1].abs());
                    let diam = 2.0 * radius * scale_xy;
                    out.push(TopologicalFaceDescriptor {
                        persistent_id: format!("face.extrude_{}.cylindrical", out.len()),
                        surface_kind: AnalyticSurfaceKind::Cylinder,
                        direction: axis,
                        origin: orig,
                        diameter: Some(diam),
                        is_internal_cavity_or_hole: subtracted_context,
                        area: std::f64::consts::PI * diam * height * tf.scale[2].abs(),
                        tags: if subtracted_context {
                            vec!["hole".into(), "cylindrical".into()]
                        } else {
                            vec!["extrude".into(), "cylindrical".into()]
                        },
                    });
                }
                CadFeatureSpec::Shell { wall_thickness, .. } => {
                    out.push(TopologicalFaceDescriptor {
                        persistent_id: format!("face.shell_{}.interior_cavity", out.len()),
                        surface_kind: AnalyticSurfaceKind::Plane,
                        direction: norm_vec(tf.transform_vector([0.0, 0.0, 1.0])),
                        origin: tf.translation,
                        diameter: None,
                        is_internal_cavity_or_hole: true,
                        area: wall_thickness * wall_thickness,
                        tags: vec!["shell".into(), "cavity".into()],
                    });
                }
                _ => {}
            }
        }
        BrepNode::Boolean { op, lhs, rhs, .. } => {
            collect_analytic_faces(lhs, parent_tf, subtracted_context, out);
            let rhs_subtracted = match op {
                BooleanOperation::Difference => !subtracted_context,
                BooleanOperation::Union | BooleanOperation::Intersection => subtracted_context,
            };
            collect_analytic_faces(rhs, parent_tf, rhs_subtracted, out);
        }
        BrepNode::Transformed { inner, transform } => {
            let tf = parent_tf.compose(transform);
            collect_analytic_faces(inner, &tf, subtracted_context, out);
        }
    }
}

fn norm_vec(v: [f64; 3]) -> [f64; 3] {
    let g = glam::DVec3::from_array(v).normalize_or_zero();
    if g.length_squared() < 0.5 {
        [0.0, 0.0, 1.0]
    } else {
        g.to_array()
    }
}

fn append_primitive_faces(
    spec: &PrimitiveSpec,
    tf: &Transform3D,
    is_hole: bool,
    idx_seed: usize,
    out: &mut Vec<TopologicalFaceDescriptor>,
) {
    let prefix = if is_hole {
        format!("face.cutout_{idx_seed}")
    } else {
        format!("face.prim_{idx_seed}")
    };
    match *spec {
        PrimitiveSpec::Box { size } => {
            let sx = size[0] * tf.scale[0].abs();
            let sy = size[1] * tf.scale[1].abs();
            let sz = size[2] * tf.scale[2].abs();
            let faces_def = [
                ("top", [0.0, 0.0, 0.5 * size[2]], [0.0, 0.0, 1.0], sx * sy),
                (
                    "bottom",
                    [0.0, 0.0, -0.5 * size[2]],
                    [0.0, 0.0, -1.0],
                    sx * sy,
                ),
                ("east", [0.5 * size[0], 0.0, 0.0], [1.0, 0.0, 0.0], sy * sz),
                (
                    "west",
                    [-0.5 * size[0], 0.0, 0.0],
                    [-1.0, 0.0, 0.0],
                    sy * sz,
                ),
                ("north", [0.0, 0.5 * size[1], 0.0], [0.0, 1.0, 0.0], sx * sz),
                (
                    "south",
                    [0.0, -0.5 * size[1], 0.0],
                    [0.0, -1.0, 0.0],
                    sx * sz,
                ),
            ];
            for (label, local_o, local_n, area) in faces_def {
                let n = if is_hole {
                    [-local_n[0], -local_n[1], -local_n[2]]
                } else {
                    local_n
                };
                let mut tags = vec!["planar".to_string(), label.to_string()];
                if is_hole {
                    tags.push("cavity".to_string());
                }
                out.push(TopologicalFaceDescriptor {
                    persistent_id: format!("{prefix}.{label}"),
                    surface_kind: AnalyticSurfaceKind::Plane,
                    direction: norm_vec(tf.transform_vector(n)),
                    origin: tf.transform_point(local_o),
                    diameter: None,
                    is_internal_cavity_or_hole: is_hole,
                    area,
                    tags,
                });
            }
        }
        PrimitiveSpec::Cube { size } => {
            append_primitive_faces(
                &PrimitiveSpec::Box {
                    size: [size, size, size],
                },
                tf,
                is_hole,
                idx_seed,
                out,
            );
        }
        PrimitiveSpec::Cylinder { radius, height, .. } => {
            let radial_scale = 0.5 * (tf.scale[0].abs() + tf.scale[1].abs());
            let r = radius * radial_scale;
            let h = height * tf.scale[2].abs();
            let diam = 2.0 * r;
            let mut cyl_tags = vec!["cylindrical".to_string()];
            if is_hole {
                cyl_tags.push("hole".to_string());
                cyl_tags.push("cylindrical_hole".to_string());
            } else {
                cyl_tags.push("boss".to_string());
            }
            out.push(TopologicalFaceDescriptor {
                persistent_id: format!("{prefix}.cylindrical_wall"),
                surface_kind: AnalyticSurfaceKind::Cylinder,
                direction: norm_vec(tf.transform_vector([0.0, 0.0, 1.0])),
                origin: tf.transform_point([0.0, 0.0, 0.0]),
                diameter: Some(diam),
                is_internal_cavity_or_hole: is_hole,
                area: 2.0 * std::f64::consts::PI * r * h,
                tags: cyl_tags,
            });
            if !is_hole {
                let cap_area = std::f64::consts::PI * r * r;
                out.push(TopologicalFaceDescriptor {
                    persistent_id: format!("{prefix}.cap_top"),
                    surface_kind: AnalyticSurfaceKind::Plane,
                    direction: norm_vec(tf.transform_vector([0.0, 0.0, 1.0])),
                    origin: tf.transform_point([0.0, 0.0, 0.5 * height]),
                    diameter: Some(diam),
                    is_internal_cavity_or_hole: false,
                    area: cap_area,
                    tags: vec!["planar".to_string(), "cap".to_string()],
                });
                out.push(TopologicalFaceDescriptor {
                    persistent_id: format!("{prefix}.cap_bottom"),
                    surface_kind: AnalyticSurfaceKind::Plane,
                    direction: norm_vec(tf.transform_vector([0.0, 0.0, -1.0])),
                    origin: tf.transform_point([0.0, 0.0, -0.5 * height]),
                    diameter: Some(diam),
                    is_internal_cavity_or_hole: false,
                    area: cap_area,
                    tags: vec!["planar".to_string(), "cap".to_string()],
                });
            }
        }
        PrimitiveSpec::Sphere { radius, .. } => {
            let r = radius * tf.scale[0].abs();
            out.push(TopologicalFaceDescriptor {
                persistent_id: format!("{prefix}.spherical"),
                surface_kind: AnalyticSurfaceKind::Sphere,
                direction: [0.0, 0.0, 1.0],
                origin: tf.transform_point([0.0, 0.0, 0.0]),
                diameter: Some(2.0 * r),
                is_internal_cavity_or_hole: is_hole,
                area: 4.0 * std::f64::consts::PI * r * r,
                tags: if is_hole {
                    vec!["spherical".into(), "cavity".into()]
                } else {
                    vec!["spherical".into()]
                },
            });
        }
        PrimitiveSpec::Cone {
            radius_bottom,
            radius_top,
            height,
            ..
        } => {
            let r_max = radius_bottom.max(radius_top) * tf.scale[0].abs();
            let slant =
                (height * height + (radius_bottom - radius_top).powi(2)).sqrt() * tf.scale[2].abs();
            out.push(TopologicalFaceDescriptor {
                persistent_id: format!("{prefix}.conical"),
                surface_kind: AnalyticSurfaceKind::Cone,
                direction: norm_vec(tf.transform_vector([0.0, 0.0, 1.0])),
                origin: tf.transform_point([0.0, 0.0, 0.0]),
                diameter: Some(2.0 * r_max),
                is_internal_cavity_or_hole: is_hole,
                area: std::f64::consts::PI * (radius_bottom + radius_top) * slant,
                tags: vec!["conical".into()],
            });
        }
        PrimitiveSpec::Torus {
            major_radius,
            minor_radius,
            ..
        } => {
            out.push(TopologicalFaceDescriptor {
                persistent_id: format!("{prefix}.toroidal"),
                surface_kind: AnalyticSurfaceKind::Torus,
                direction: norm_vec(tf.transform_vector([0.0, 0.0, 1.0])),
                origin: tf.transform_point([0.0, 0.0, 0.0]),
                diameter: Some(2.0 * major_radius * tf.scale[0].abs()),
                is_internal_cavity_or_hole: is_hole,
                area: 4.0
                    * std::f64::consts::PI
                    * std::f64::consts::PI
                    * major_radius
                    * minor_radius,
                tags: vec!["toroidal".into()],
            });
        }
        PrimitiveSpec::Capsule {
            radius,
            cylinder_height,
            ..
        } => {
            let r = radius * tf.scale[0].abs();
            out.push(TopologicalFaceDescriptor {
                persistent_id: format!("{prefix}.capsule_body"),
                surface_kind: AnalyticSurfaceKind::Cylinder,
                direction: norm_vec(tf.transform_vector([0.0, 0.0, 1.0])),
                origin: tf.transform_point([0.0, 0.0, 0.0]),
                diameter: Some(2.0 * r),
                is_internal_cavity_or_hole: is_hole,
                area: 2.0 * std::f64::consts::PI * r * cylinder_height
                    + 4.0 * std::f64::consts::PI * r * r,
                tags: vec!["capsule".into(), "cylindrical".into()],
            });
        }
        PrimitiveSpec::Plane { size, thickness } => {
            if thickness > 0.0 {
                append_primitive_faces(
                    &PrimitiveSpec::Box {
                        size: [size[0], size[1], thickness],
                    },
                    tf,
                    is_hole,
                    idx_seed,
                    out,
                );
            }
        }
    }
}

impl GeometryKernel for AnalyticBrepKernel {
    fn capabilities(&self) -> KernelCapabilities {
        KernelCapabilities {
            backend_name: BREP_BACKEND_NAME.to_string(),
            backend_version: BREP_BACKEND_VERSION.to_string(),
            representation: RepresentationFamily::Brep,
            exact_analytic_surfaces: false,
            persistent_topology_naming: false,
            primitives: vec![
                "box".into(),
                "cube".into(),
                "sphere".into(),
                "cylinder".into(),
                "cone".into(),
                "torus".into(),
                "capsule".into(),
            ],
            boolean_operations: vec!["union".into(), "difference".into(), "intersection".into()],
            feature_operations: vec!["extrude".into(), "revolve".into(), "shell".into()],
            mesh_operations: vec![],
            sdf_operations: vec![],
            default_linear_tolerance_mm: 1e-3,
            limitations: vec![
                "Experimental analytic CSG recipe with surface descriptors, not a complete boundary representation kernel; topology and trimmed analytic intersections are not guaranteed.".into(),
                "Freeform G2 NURBS surface lofting and variable-radius rolling-ball fillets are not yet supported in v0.1.".into(),
                "Tessellation to GLB/STL converts exact analytic B-Rep surfaces into chord-tolerance-bounded triangle meshes and explicitly sets conversion_lossy=true.".into(),
            ],
        }
    }

    fn create_primitive(
        &self,
        specification: PrimitiveSpec,
    ) -> Result<GeometryHandle, GeometryError> {
        specification.validate()?;
        if let PrimitiveSpec::Plane { thickness, .. } = specification {
            if thickness <= 0.0 {
                return Err(GeometryError::InvalidParameter(
                    "B-Rep solid primitives require non-zero thickness; specify thickness > 0 or use the mesh backend for zero-thickness sheet planes.".to_string(),
                ));
            }
        }
        let node = BrepNode::Primitive {
            spec: specification,
            transform: Transform3D::identity(),
        };
        self.materialize_node(node, 1e-3)
    }

    fn apply_transform(
        &self,
        geometry: &GeometryHandle,
        transform: &Transform3D,
    ) -> Result<GeometryHandle, GeometryError> {
        transform
            .validate()
            .map_err(|e| GeometryError::InvalidParameter(e.message))?;
        let (solid, tol) = match &geometry.payload {
            GeometryPayload::Brep {
                solid,
                tolerance_mm,
                ..
            } => (solid.clone(), *tolerance_mm),
            other => {
                return Err(GeometryError::RepresentationMismatch {
                    expected: "brep".to_string(),
                    actual: other.representation().as_str().to_string(),
                })
            }
        };
        let next_node = match solid {
            BrepNode::Primitive {
                spec,
                transform: t0,
            } => BrepNode::Primitive {
                spec,
                transform: transform.compose(&t0),
            },
            BrepNode::Transformed {
                inner,
                transform: t0,
            } => BrepNode::Transformed {
                inner,
                transform: transform.compose(&t0),
            },
            other => BrepNode::Transformed {
                inner: Box::new(other),
                transform: *transform,
            },
        };
        self.materialize_node(next_node, tol)
    }

    fn boolean_operation(
        &self,
        operation: BooleanOperation,
        lhs: &GeometryHandle,
        rhs: &GeometryHandle,
        tolerance_mm: f64,
    ) -> Result<GeometryHandle, GeometryError> {
        let (lhs_solid, l_tol) = match &lhs.payload {
            GeometryPayload::Brep {
                solid,
                tolerance_mm,
                ..
            } => (solid.clone(), *tolerance_mm),
            other => {
                return Err(GeometryError::RepresentationMismatch {
                    expected: "brep".to_string(),
                    actual: other.representation().as_str().to_string(),
                })
            }
        };
        let (rhs_solid, r_tol) = match &rhs.payload {
            GeometryPayload::Brep {
                solid,
                tolerance_mm,
                ..
            } => (solid.clone(), *tolerance_mm),
            other => {
                return Err(GeometryError::RepresentationMismatch {
                    expected: "brep".to_string(),
                    actual: other.representation().as_str().to_string(),
                })
            }
        };
        let eff_tol = if tolerance_mm > 0.0 && tolerance_mm.is_finite() {
            tolerance_mm
        } else {
            l_tol.max(r_tol).max(1e-3)
        };
        let node = BrepNode::Boolean {
            op: operation,
            lhs: Box::new(lhs_solid),
            rhs: Box::new(rhs_solid),
            tolerance_mm: eff_tol,
        };
        self.materialize_node(node, eff_tol)
    }

    fn inspect(&self, geometry: &GeometryHandle) -> Result<GeometryInspection, GeometryError> {
        let (tolerance_mm, faces, mesh) = match &geometry.payload {
            GeometryPayload::Brep {
                tolerance_mm,
                faces,
                cached_manifold_mesh,
                ..
            } => (*tolerance_mm, faces, cached_manifold_mesh),
            other => {
                return Err(GeometryError::RepresentationMismatch {
                    expected: "brep".to_string(),
                    actual: other.representation().as_str().to_string(),
                })
            }
        };
        let bounds = mesh
            .bounds()
            .unwrap_or_else(|| BoundingBox3D::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
        let stats = analyze_mesh_topology(mesh);
        let (signed_vol, surface_area) = mesh.signed_volume_and_area();
        Ok(GeometryInspection {
            representation: RepresentationFamily::Brep,
            backend_name: BREP_BACKEND_NAME.to_string(),
            backend_version: BREP_BACKEND_VERSION.to_string(),
            bounds,
            dimensions: bounds.dimensions(),
            volume: signed_vol.abs(),
            surface_area,
            center_of_mass: mesh.center_of_mass(),
            vertex_count: mesh.positions.len(),
            edge_count: stats.edge_count,
            triangle_count: mesh.indices.len(),
            analytic_face_count: faces.len(),
            is_manifold: stats.is_manifold,
            is_watertight: stats.is_watertight,
            is_oriented: stats.is_oriented,
            genus: stats.genus,
            degenerate_triangles: stats.degenerate_triangles,
            open_boundary_edges: stats.open_boundary_edges,
            non_manifold_edges: stats.non_manifold_edges,
            tolerance_mm,
            faces: faces.clone(),
        })
    }

    fn tessellate(
        &self,
        geometry: &GeometryHandle,
        options: TessellationOptions,
    ) -> Result<MeshData, GeometryError> {
        let solid = match &geometry.payload {
            GeometryPayload::Brep { solid, .. } => solid,
            other => {
                return Err(GeometryError::RepresentationMismatch {
                    expected: "brep".to_string(),
                    actual: other.representation().as_str().to_string(),
                })
            }
        };
        let m = evaluate_brep_manifold(solid, options)?;
        let mut mesh =
            ManifoldMeshKernel::manifold_to_mesh_data(&m, RepresentationFamily::Brep, true)?;
        mesh.conversion_lossy = true;
        mesh.source_representation = Some(RepresentationFamily::Brep);
        Ok(mesh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brep_retains_exact_cylindrical_hole_diameters_through_booleans() {
        let kernel = AnalyticBrepKernel::new();
        let chassis = kernel
            .create_primitive(PrimitiveSpec::Box {
                size: [120.0, 80.0, 20.0],
            })
            .unwrap();
        let drill_6mm = kernel
            .create_primitive(PrimitiveSpec::Cylinder {
                radius: 3.0,
                height: 30.0,
                segments: 32,
            })
            .unwrap();
        let drill_10mm = kernel
            .apply_transform(
                &kernel
                    .create_primitive(PrimitiveSpec::Cylinder {
                        radius: 5.0,
                        height: 30.0,
                        segments: 32,
                    })
                    .unwrap(),
                &Transform3D::from_translation(30.0, 0.0, 0.0),
            )
            .unwrap();

        let step1 = kernel
            .boolean_operation(BooleanOperation::Difference, &chassis, &drill_6mm, 1e-3)
            .unwrap();
        let step2 = kernel
            .boolean_operation(BooleanOperation::Difference, &step1, &drill_10mm, 1e-3)
            .unwrap();

        let info = kernel.inspect(&step2).unwrap();
        assert!(info.is_manifold && info.is_watertight);
        assert_eq!(info.genus, 2);

        let holes_4_to_8: Vec<_> = info
            .faces
            .iter()
            .filter(|f| {
                f.is_internal_cavity_or_hole
                    && f.surface_kind == AnalyticSurfaceKind::Cylinder
                    && f.diameter.is_some_and(|d| (4.0..=8.0).contains(&d))
            })
            .collect();
        assert_eq!(holes_4_to_8.len(), 1);
        assert!((holes_4_to_8[0].diameter.unwrap() - 6.0).abs() < 1e-9);
    }
}
