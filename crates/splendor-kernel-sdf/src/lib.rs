//! Signed Distance Field (SDF) Geometry Kernel (`splendor-kernel-sdf`).
//!
//! Supports exact implicit primitive distance fields, hard booleans (`union`, `difference`,
//! `intersection`), $C^1$ polynomial smooth union/difference (`smin`), isotropic offsetting,
//! hollow shelling, direct field evaluation $f(\mathbf{p})$, and guaranteed-manifold
//! marching-tetrahedra meshing via `Manifold::level_set`.

use glam::{DVec2, DVec3};
use manifold_rust::linalg::Vec3;
use manifold_rust::manifold::Manifold;
use manifold_rust::types::Box as ManifoldBox;
use splendor_core::{new_id, BoundingBox3D, RepresentationFamily, Transform3D};
use splendor_kernel::{
    BooleanOperation, GeometryError, GeometryHandle, GeometryInspection, GeometryKernel,
    GeometryPayload, KernelCapabilities, MeshData, PrimitiveSpec, SdfNode, TessellationOptions,
};
use splendor_kernel_mesh::{analyze_mesh_topology, ManifoldMeshKernel};

pub const SDF_BACKEND_NAME: &str = "splendor-implicit-sdf";
pub const SDF_BACKEND_VERSION: &str = "0.1.0";

#[derive(Debug, Default, Clone)]
pub struct ImplicitSdfKernel;

impl ImplicitSdfKernel {
    pub fn new() -> Self {
        Self
    }

    /// Evaluate the exact signed distance at world point `p` (`< 0` inside, `0` surface, `> 0` outside).
    pub fn evaluate_point(node: &SdfNode, p: [f64; 3]) -> f64 {
        eval_sdf(node, DVec3::from_array(p))
    }

    /// Smooth $C^1$ union of two SDF solids with `blend_radius > 0`.
    pub fn smooth_union(
        &self,
        lhs: &GeometryHandle,
        rhs: &GeometryHandle,
        blend_radius: f64,
    ) -> Result<GeometryHandle, GeometryError> {
        if !blend_radius.is_finite() || blend_radius <= 0.0 {
            return Err(GeometryError::InvalidParameter(
                "SDF smooth_union blend_radius must be > 0.".to_string(),
            ));
        }
        let (l_node, l_bb) = extract_sdf(lhs)?;
        let (r_node, r_bb) = extract_sdf(rhs)?;
        let pad = blend_radius * 1.25;
        let combined = l_bb.union(&r_bb);
        let bounds = BoundingBox3D::new(
            [
                combined.min[0] - pad,
                combined.min[1] - pad,
                combined.min[2] - pad,
            ],
            [
                combined.max[0] + pad,
                combined.max[1] + pad,
                combined.max[2] + pad,
            ],
        );
        let field = SdfNode::SmoothUnion {
            lhs: Box::new(l_node),
            rhs: Box::new(r_node),
            blend_radius,
        };
        Ok(GeometryHandle::new(
            new_id("sdf"),
            SDF_BACKEND_NAME,
            SDF_BACKEND_VERSION,
            GeometryPayload::Sdf {
                field,
                bounds,
                faces: Vec::new(),
            },
        ))
    }

    /// Isotropic surface offset (`distance > 0` dilates outward, `< 0` erodes inward).
    pub fn offset(
        &self,
        geometry: &GeometryHandle,
        offset_distance: f64,
    ) -> Result<GeometryHandle, GeometryError> {
        if !offset_distance.is_finite() {
            return Err(GeometryError::InvalidParameter(
                "offset_distance must be finite.".to_string(),
            ));
        }
        let (node, bb) = extract_sdf(geometry)?;
        let pad = offset_distance.max(0.0) + 0.5;
        let bounds = BoundingBox3D::new(
            [bb.min[0] - pad, bb.min[1] - pad, bb.min[2] - pad],
            [bb.max[0] + pad, bb.max[1] + pad, bb.max[2] + pad],
        );
        let field = SdfNode::Offset {
            inner: Box::new(node),
            offset_distance,
        };
        Ok(GeometryHandle::new(
            new_id("sdf"),
            SDF_BACKEND_NAME,
            SDF_BACKEND_VERSION,
            GeometryPayload::Sdf {
                field,
                bounds,
                faces: Vec::new(),
            },
        ))
    }
}

fn extract_sdf(geometry: &GeometryHandle) -> Result<(SdfNode, BoundingBox3D), GeometryError> {
    match &geometry.payload {
        GeometryPayload::Sdf { field, bounds, .. } => Ok((field.clone(), *bounds)),
        other => Err(GeometryError::RepresentationMismatch {
            expected: "sdf".to_string(),
            actual: other.representation().as_str().to_string(),
        }),
    }
}

fn primitive_bounds(spec: &PrimitiveSpec) -> BoundingBox3D {
    match *spec {
        PrimitiveSpec::Box { size } => BoundingBox3D::new(
            [-0.5 * size[0], -0.5 * size[1], -0.5 * size[2]],
            [0.5 * size[0], 0.5 * size[1], 0.5 * size[2]],
        ),
        PrimitiveSpec::Cube { size } => {
            let h = 0.5 * size;
            BoundingBox3D::new([-h, -h, -h], [h, h, h])
        }
        PrimitiveSpec::Sphere { radius, .. } => {
            BoundingBox3D::new([-radius, -radius, -radius], [radius, radius, radius])
        }
        PrimitiveSpec::Cylinder { radius, height, .. } => BoundingBox3D::new(
            [-radius, -radius, -0.5 * height],
            [radius, radius, 0.5 * height],
        ),
        PrimitiveSpec::Cone {
            radius_bottom,
            radius_top,
            height,
            ..
        } => {
            let r = radius_bottom.max(radius_top);
            BoundingBox3D::new([-r, -r, -0.5 * height], [r, r, 0.5 * height])
        }
        PrimitiveSpec::Torus {
            major_radius,
            minor_radius,
            ..
        } => {
            let r = major_radius + minor_radius;
            BoundingBox3D::new([-r, -r, -minor_radius], [r, r, minor_radius])
        }
        PrimitiveSpec::Capsule {
            radius,
            cylinder_height,
            ..
        } => {
            let hz = 0.5 * cylinder_height + radius;
            BoundingBox3D::new([-radius, -radius, -hz], [radius, radius, hz])
        }
        PrimitiveSpec::Plane { size, thickness } => {
            let hz = 0.5 * thickness.max(0.5);
            BoundingBox3D::new(
                [-0.5 * size[0], -0.5 * size[1], -hz],
                [0.5 * size[0], 0.5 * size[1], hz],
            )
        }
    }
}

fn eval_sdf(node: &SdfNode, p: DVec3) -> f64 {
    match node {
        SdfNode::Primitive { spec, transform } => {
            let inv = transform.to_matrix().inverse();
            let lp = inv.transform_point3(p);
            let min_scale = transform.scale[0]
                .abs()
                .min(transform.scale[1].abs())
                .min(transform.scale[2].abs());
            eval_primitive_sdf(spec, lp) * min_scale
        }
        SdfNode::Boolean { op, lhs, rhs } => {
            let dl = eval_sdf(lhs, p);
            let dr = eval_sdf(rhs, p);
            match op {
                BooleanOperation::Union => dl.min(dr),
                BooleanOperation::Difference => dl.max(-dr),
                BooleanOperation::Intersection => dl.max(dr),
            }
        }
        SdfNode::SmoothUnion {
            lhs,
            rhs,
            blend_radius,
        } => {
            let dl = eval_sdf(lhs, p);
            let dr = eval_sdf(rhs, p);
            let k = (*blend_radius).max(1e-6);
            let h = (0.5 + 0.5 * (dr - dl) / k).clamp(0.0, 1.0);
            dr * (1.0 - h) + dl * h - k * h * (1.0 - h)
        }
        SdfNode::SmoothDifference {
            lhs,
            rhs,
            blend_radius,
        } => {
            let dl = eval_sdf(lhs, p);
            let dr = eval_sdf(rhs, p);
            let k = (*blend_radius).max(1e-6);
            let h = (0.5 - 0.5 * (dl + dr) / k).clamp(0.0, 1.0);
            dl * (1.0 - h) + (-dr) * h + k * h * (1.0 - h)
        }
        SdfNode::Offset {
            inner,
            offset_distance,
        } => eval_sdf(inner, p) - *offset_distance,
        SdfNode::Shell { inner, thickness } => eval_sdf(inner, p).abs() - 0.5 * *thickness,
        SdfNode::Transformed { inner, transform } => {
            let inv = transform.to_matrix().inverse();
            let lp = inv.transform_point3(p);
            let min_scale = transform.scale[0]
                .abs()
                .min(transform.scale[1].abs())
                .min(transform.scale[2].abs());
            eval_sdf(inner, lp) * min_scale
        }
    }
}

fn eval_primitive_sdf(spec: &PrimitiveSpec, p: DVec3) -> f64 {
    match *spec {
        PrimitiveSpec::Box { size } => {
            let b = DVec3::new(0.5 * size[0], 0.5 * size[1], 0.5 * size[2]);
            let q = p.abs() - b;
            q.max(DVec3::ZERO).length() + q.x.max(q.y.max(q.z)).min(0.0)
        }
        PrimitiveSpec::Cube { size } => {
            let b = DVec3::splat(0.5 * size);
            let q = p.abs() - b;
            q.max(DVec3::ZERO).length() + q.x.max(q.y.max(q.z)).min(0.0)
        }
        PrimitiveSpec::Sphere { radius, .. } => p.length() - radius,
        PrimitiveSpec::Cylinder { radius, height, .. } => {
            let d = DVec2::new(DVec2::new(p.x, p.y).length(), p.z.abs())
                - DVec2::new(radius, 0.5 * height);
            d.x.max(d.y).min(0.0) + d.max(DVec2::ZERO).length()
        }
        PrimitiveSpec::Cone {
            radius_bottom,
            radius_top,
            height,
            ..
        } => {
            // Exact capped cone SDF along Z
            let h = 0.5 * height;
            let q = DVec2::new(DVec2::new(p.x, p.y).length(), p.z);
            let k1 = DVec2::new(radius_top, h);
            let k2 = DVec2::new(radius_top - radius_bottom, 2.0 * h);
            let ca = DVec2::new(
                q.x - q.x.min(if q.y < 0.0 { radius_bottom } else { radius_top }),
                q.y.abs() - h,
            );
            let cb = q - k1 + k2 * ((k1 - q).dot(k2) / k2.length_squared()).clamp(0.0, 1.0);
            let s = if cb.x < 0.0 && ca.y < 0.0 { -1.0 } else { 1.0 };
            s * ca.length_squared().min(cb.length_squared()).sqrt()
        }
        PrimitiveSpec::Torus {
            major_radius,
            minor_radius,
            ..
        } => {
            let q = DVec2::new(DVec2::new(p.x, p.y).length() - major_radius, p.z);
            q.length() - minor_radius
        }
        PrimitiveSpec::Capsule {
            radius,
            cylinder_height,
            ..
        } => {
            let h = 0.5 * cylinder_height;
            let pz = p.z - p.z.clamp(-h, h);
            DVec3::new(p.x, p.y, pz).length() - radius
        }
        PrimitiveSpec::Plane { size, thickness } => {
            let b = DVec3::new(0.5 * size[0], 0.5 * size[1], 0.5 * thickness.max(0.1));
            let q = p.abs() - b;
            q.max(DVec3::ZERO).length() + q.x.max(q.y.max(q.z)).min(0.0)
        }
    }
}

fn level_set_extract(
    node: &SdfNode,
    bounds: &BoundingBox3D,
    grid_resolution: u32,
) -> Result<(Manifold, f64), GeometryError> {
    let res = grid_resolution.clamp(12, 192) as f64;
    let dims = bounds.dimensions();
    let max_dim = dims[0].max(dims[1]).max(dims[2]).max(1.0);
    let edge_len = max_dim / res;
    let pad = 2.0 * edge_len;
    let mbox = ManifoldBox {
        min: Vec3::new(
            bounds.min[0] - pad,
            bounds.min[1] - pad,
            bounds.min[2] - pad,
        ),
        max: Vec3::new(
            bounds.max[0] + pad,
            bounds.max[1] + pad,
            bounds.max[2] + pad,
        ),
    };
    // Manifold::level_set treats > 0 as inside, whereas standard SDF has < 0 inside: negate eval_sdf!
    let m = Manifold::level_set(
        |v: Vec3| -eval_sdf(node, DVec3::new(v.x, v.y, v.z)),
        mbox,
        edge_len,
    );
    if m.is_empty() {
        return Err(GeometryError::BooleanFailed {
            backend: SDF_BACKEND_NAME.to_string(),
            reason: "SDF zero-isosurface extraction produced an empty volume.".to_string(),
        });
    }
    Ok((m, edge_len))
}

impl GeometryKernel for ImplicitSdfKernel {
    fn capabilities(&self) -> KernelCapabilities {
        KernelCapabilities {
            backend_name: SDF_BACKEND_NAME.to_string(),
            backend_version: SDF_BACKEND_VERSION.to_string(),
            representation: RepresentationFamily::Sdf,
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
            feature_operations: vec![],
            mesh_operations: vec![],
            sdf_operations: vec![
                "smooth_union".into(),
                "smooth_difference".into(),
                "offset".into(),
                "shell".into(),
                "evaluate_point".into(),
            ],
            default_linear_tolerance_mm: 0.5,
            limitations: vec![
                "Meshing an SDF uses marching-tetrahedra isosurface extraction at finite grid edge length, rounding sharp crease edges at the grid resolution scale.".into(),
                "Persistent CAD face/edge naming is not applicable to implicit fields.".into(),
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
                    "Implicit SDF solids require finite positive thickness.".to_string(),
                ));
            }
        }
        let bounds = primitive_bounds(&specification);
        let field = SdfNode::Primitive {
            spec: specification,
            transform: Transform3D::identity(),
        };
        Ok(GeometryHandle::new(
            new_id("sdf"),
            SDF_BACKEND_NAME,
            SDF_BACKEND_VERSION,
            GeometryPayload::Sdf {
                field,
                bounds,
                faces: Vec::new(),
            },
        ))
    }

    fn apply_transform(
        &self,
        geometry: &GeometryHandle,
        transform: &Transform3D,
    ) -> Result<GeometryHandle, GeometryError> {
        transform
            .validate()
            .map_err(|e| GeometryError::InvalidParameter(e.message))?;
        let (node, bb) = extract_sdf(geometry)?;
        let next_bounds = bb.transformed(transform);
        let next_node = SdfNode::Transformed {
            inner: Box::new(node),
            transform: *transform,
        };
        Ok(GeometryHandle::new(
            new_id("sdf"),
            SDF_BACKEND_NAME,
            SDF_BACKEND_VERSION,
            GeometryPayload::Sdf {
                field: next_node,
                bounds: next_bounds,
                faces: Vec::new(),
            },
        ))
    }

    fn boolean_operation(
        &self,
        operation: BooleanOperation,
        lhs: &GeometryHandle,
        rhs: &GeometryHandle,
        _tolerance_mm: f64,
    ) -> Result<GeometryHandle, GeometryError> {
        let (l_node, l_bb) = extract_sdf(lhs)?;
        let (r_node, r_bb) = extract_sdf(rhs)?;
        let bounds = match operation {
            BooleanOperation::Union => l_bb.union(&r_bb),
            BooleanOperation::Difference => l_bb,
            BooleanOperation::Intersection => l_bb.union(&r_bb),
        };
        let field = SdfNode::Boolean {
            op: operation,
            lhs: Box::new(l_node),
            rhs: Box::new(r_node),
        };
        // Validate non-empty result by coarse sampling
        let (_, _) = level_set_extract(&field, &bounds, 24)?;
        Ok(GeometryHandle::new(
            new_id("sdf"),
            SDF_BACKEND_NAME,
            SDF_BACKEND_VERSION,
            GeometryPayload::Sdf {
                field,
                bounds,
                faces: Vec::new(),
            },
        ))
    }

    fn inspect(&self, geometry: &GeometryHandle) -> Result<GeometryInspection, GeometryError> {
        let (field, bounds) = extract_sdf(geometry)?;
        let (m, edge_len) = level_set_extract(&field, &bounds, 36)?;
        let mesh = ManifoldMeshKernel::manifold_to_mesh_data(&m, RepresentationFamily::Sdf, true)?;
        let actual_bounds = mesh.bounds().unwrap_or(bounds);
        let stats = analyze_mesh_topology(&mesh);
        let (signed_vol, surface_area) = mesh.signed_volume_and_area();
        Ok(GeometryInspection {
            representation: RepresentationFamily::Sdf,
            backend_name: SDF_BACKEND_NAME.to_string(),
            backend_version: SDF_BACKEND_VERSION.to_string(),
            bounds: actual_bounds,
            dimensions: actual_bounds.dimensions(),
            volume: signed_vol.abs(),
            surface_area,
            center_of_mass: mesh.center_of_mass(),
            vertex_count: mesh.positions.len(),
            edge_count: stats.edge_count,
            triangle_count: mesh.indices.len(),
            analytic_face_count: 0,
            is_manifold: stats.is_manifold,
            is_watertight: stats.is_watertight,
            is_oriented: stats.is_oriented,
            genus: stats.genus,
            degenerate_triangles: stats.degenerate_triangles,
            open_boundary_edges: stats.open_boundary_edges,
            non_manifold_edges: stats.non_manifold_edges,
            tolerance_mm: edge_len,
            faces: Vec::new(),
        })
    }

    fn tessellate(
        &self,
        geometry: &GeometryHandle,
        options: TessellationOptions,
    ) -> Result<MeshData, GeometryError> {
        let (field, bounds) = extract_sdf(geometry)?;
        let (m, _) = level_set_extract(&field, &bounds, options.sdf_grid_resolution)?;
        let mut mesh =
            ManifoldMeshKernel::manifold_to_mesh_data(&m, RepresentationFamily::Sdf, true)?;
        mesh.conversion_lossy = true;
        mesh.source_representation = Some(RepresentationFamily::Sdf);
        Ok(mesh)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sdf_smooth_union_and_isosurface_extraction_produce_closed_mesh() {
        let kernel = ImplicitSdfKernel::new();
        let s1 = kernel
            .create_primitive(PrimitiveSpec::Sphere {
                radius: 10.0,
                segments: 24,
            })
            .unwrap();
        let s2 = kernel
            .apply_transform(
                &kernel
                    .create_primitive(PrimitiveSpec::Sphere {
                        radius: 10.0,
                        segments: 24,
                    })
                    .unwrap(),
                &Transform3D::from_translation(12.0, 0.0, 0.0),
            )
            .unwrap();
        let blended = kernel.smooth_union(&s1, &s2, 4.0).unwrap();
        if let GeometryPayload::Sdf { field, .. } = &blended.payload {
            // Midpoint (6, 0, 0) should be strictly inside (< 0)
            assert!(ImplicitSdfKernel::evaluate_point(field, [6.0, 0.0, 0.0]) < 0.0);
        }
        let mesh = kernel
            .tessellate(&blended, TessellationOptions::default())
            .unwrap();
        assert!(mesh.conversion_lossy);
        let stats = analyze_mesh_topology(&mesh);
        assert!(stats.is_manifold);
        assert!(stats.is_watertight);
    }
}
