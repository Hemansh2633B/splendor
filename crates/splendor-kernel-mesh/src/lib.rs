//! Polygon Mesh Geometry Kernel backed by `manifold-rust` (`v0.19.6`).
//!
//! Provides guaranteed-manifold 3D primitives, exact-fallback CSG booleans (`union`,
//! `difference`, `intersection`), mesh simplification/decimation, subdivision, repair,
//! and topological halfedge analysis.

mod loft;
pub use loft::{Loft, MAX_LOFT_CONTROLS, MAX_LOFT_SUBDIVISIONS, MAX_LOFT_VERTICES};

use manifold_rust::linalg::{Mat3x4, Vec2, Vec3};
use manifold_rust::manifold::Manifold;
use manifold_rust::types::{Error as ManifoldError, MeshGLP, Polygons};
use rustc_hash::FxHashMap;
use splendor_core::{new_id, BoundingBox3D, RepresentationFamily, Transform3D};
use splendor_kernel::{
    AnalyticSurfaceKind, BooleanOperation, CadFeatureSpec, GeometryError, GeometryHandle,
    GeometryInspection, GeometryKernel, GeometryPayload, KernelCapabilities, MeshData,
    PrimitiveSpec, TessellationOptions, TopologicalFaceDescriptor,
};

pub const MESH_BACKEND_NAME: &str = "splendor-manifold-mesh";
pub const MESH_BACKEND_VERSION: &str = "0.19.6";

#[derive(Debug, Default, Clone)]
pub struct ManifoldMeshKernel;

impl ManifoldMeshKernel {
    pub fn new() -> Self {
        Self
    }

    /// Convert a `Manifold` instance into Splendor's canonical `MeshData`.
    pub fn manifold_to_mesh_data(
        m: &Manifold,
        source_rep: RepresentationFamily,
        conversion_lossy: bool,
    ) -> Result<MeshData, GeometryError> {
        if m.status() != ManifoldError::NoError {
            return Err(GeometryError::KernelFailure(format!(
                "Manifold reported error status: {}",
                m.status().to_str()
            )));
        }
        let gl: MeshGLP<f64, u32> = m.get_mesh_glp(-1);
        let stride = gl.num_prop as usize;
        if stride < 3 && !gl.vert_properties.is_empty() {
            return Err(GeometryError::KernelFailure(
                "Invalid MeshGLP vertex stride < 3.".to_string(),
            ));
        }
        let n_verts = gl.vert_properties.len().checked_div(stride).unwrap_or(0);
        let mut positions = Vec::with_capacity(n_verts);
        for i in 0..n_verts {
            let base = i * stride;
            positions.push([
                gl.vert_properties[base],
                gl.vert_properties[base + 1],
                gl.vert_properties[base + 2],
            ]);
        }
        let n_tris = gl.tri_verts.len() / 3;
        let mut indices = Vec::with_capacity(n_tris);
        for t in 0..n_tris {
            indices.push([
                gl.tri_verts[3 * t],
                gl.tri_verts[3 * t + 1],
                gl.tri_verts[3 * t + 2],
            ]);
        }
        let face_groups = if gl.face_id.len() == n_tris {
            gl.face_id
        } else {
            vec![0; n_tris]
        };

        let mut mesh = MeshData {
            positions,
            normals: Vec::new(),
            uvs: Vec::new(),
            indices,
            face_groups,
            conversion_lossy,
            source_representation: Some(source_rep),
        };
        mesh.recompute_normals_and_uvs();
        Ok(mesh)
    }

    /// Convert Splendor `MeshData` into a `Manifold` solid (falls back to `from_mesh_gl64_robust` if needed).
    pub fn mesh_data_to_manifold(mesh: &MeshData) -> Result<Manifold, GeometryError> {
        if mesh.positions.is_empty() || mesh.indices.is_empty() {
            return Err(GeometryError::InvalidTopology(
                "Cannot build solid Manifold from an empty mesh.".to_string(),
            ));
        }
        let mut vert_properties = Vec::with_capacity(mesh.positions.len() * 3);
        for p in &mesh.positions {
            vert_properties.extend_from_slice(p);
        }
        let mut tri_verts = Vec::with_capacity(mesh.indices.len() * 3);
        for tri in &mesh.indices {
            tri_verts.extend_from_slice(tri);
        }
        let mut gl = MeshGLP::<f64, u32> {
            num_prop: 3,
            vert_properties,
            tri_verts,
            ..Default::default()
        };
        if mesh.face_groups.len() == mesh.indices.len() {
            gl.face_id = mesh.face_groups.clone();
        }
        let m = Manifold::from_mesh_glp(&gl);
        if m.status() == ManifoldError::NoError && !m.is_empty() {
            return Ok(m);
        }
        // Try robust repair/merge path if vertices were split
        gl.merge();
        let m_merged = Manifold::from_mesh_glp_robust(&gl);
        if m_merged.status() != ManifoldError::NoError || m_merged.is_empty() {
            return Err(GeometryError::InvalidTopology(format!(
                "Mesh is not a valid closed 2-manifold ({})",
                m_merged.status().to_str()
            )));
        }
        Ok(m_merged)
    }

    /// A watertight solid lofted through cross-section rings.
    pub fn loft(&self, loft: &Loft<'_>) -> Result<GeometryHandle, GeometryError> {
        let surface = loft.mesh()?;
        let manifold = Self::mesh_data_to_manifold(&surface)?;
        let mesh = Self::manifold_to_mesh_data(
            &manifold,
            RepresentationFamily::Mesh,
            surface.conversion_lossy,
        )?;
        let stats = analyze_mesh_topology(&mesh);
        if !stats.is_manifold || !stats.is_watertight {
            return Err(GeometryError::InvalidTopology(
                "The loft is not watertight; check the point order of the sections.".to_string(),
            ));
        }
        let faces = infer_planar_face_descriptors(&mesh);
        Ok(GeometryHandle::new(
            new_id("geom"),
            MESH_BACKEND_NAME,
            MESH_BACKEND_VERSION,
            GeometryPayload::Mesh { mesh, faces },
        ))
    }

    /// Build a `Manifold` from a `PrimitiveSpec`.
    pub fn build_primitive_manifold(spec: &PrimitiveSpec) -> Result<Manifold, GeometryError> {
        spec.validate()?;
        let m = match *spec {
            PrimitiveSpec::Box { size } => {
                Manifold::cube(Vec3::new(size[0], size[1], size[2]), true)
            }
            PrimitiveSpec::Cube { size } => Manifold::cube(Vec3::new(size, size, size), true),
            PrimitiveSpec::Sphere { radius, segments } => Manifold::sphere(radius, segments as i32),
            PrimitiveSpec::Cylinder {
                radius,
                height,
                segments,
            } => Manifold::cylinder_centered(height, radius, radius, segments as i32, true),
            PrimitiveSpec::Cone {
                radius_bottom,
                radius_top,
                height,
                segments,
            } => {
                // Manifold requires radius_low > 0; if radius_bottom == 0, invert from top
                if radius_bottom <= 1e-9 {
                    Manifold::cylinder_centered(height, radius_top, 0.0, segments as i32, true)
                        .rotate(180.0, 0.0, 0.0)
                } else {
                    Manifold::cylinder_centered(
                        height,
                        radius_bottom,
                        radius_top,
                        segments as i32,
                        true,
                    )
                }
            }
            PrimitiveSpec::Torus {
                major_radius,
                minor_radius,
                major_segments,
                minor_segments,
            } => {
                // Construct exact circular cross-section at x = major_radius and revolve 360 degrees
                let mut ring = Vec::with_capacity(minor_segments as usize);
                for i in 0..minor_segments {
                    let theta = 2.0 * std::f64::consts::PI * (i as f64) / (minor_segments as f64);
                    ring.push(Vec2::new(
                        major_radius + minor_radius * theta.cos(),
                        minor_radius * theta.sin(),
                    ));
                }
                let polys: Polygons = vec![ring];
                Manifold::revolve(&polys, major_segments as i32, 360.0)
            }
            PrimitiveSpec::Capsule {
                radius,
                cylinder_height,
                segments,
            } => {
                let half_h = 0.5 * cylinder_height;
                let top_sphere = Manifold::sphere(radius, segments as i32)
                    .translate(Vec3::new(0.0, 0.0, half_h));
                if cylinder_height <= 1e-9 {
                    top_sphere
                } else {
                    let bot_sphere = Manifold::sphere(radius, segments as i32)
                        .translate(Vec3::new(0.0, 0.0, -half_h));
                    let cyl = Manifold::cylinder_centered(
                        cylinder_height,
                        radius,
                        radius,
                        segments as i32,
                        true,
                    );
                    cyl.union(&top_sphere).union(&bot_sphere)
                }
            }
            PrimitiveSpec::Plane { size, thickness } => {
                if thickness > 0.0 {
                    Manifold::cube(Vec3::new(size[0], size[1], thickness), true)
                } else {
                    return Err(GeometryError::InvalidParameter(
                        "Zero-thickness open plane is only constructible as a pure surface mesh; use thickness > 0 for manifold solid operations.".to_string(),
                    ));
                }
            }
        };

        if m.status() != ManifoldError::NoError || m.is_empty() {
            return Err(GeometryError::KernelFailure(format!(
                "Failed to construct primitive '{}': {}",
                spec.kind_name(),
                m.status().to_str()
            )));
        }
        Ok(m)
    }

    /// Build an open bounded planar sheet when `Plane { thickness: 0.0 }` is requested on the Mesh kernel.
    fn build_zero_thickness_plane(size: [f64; 2]) -> MeshData {
        let hx = 0.5 * size[0];
        let hy = 0.5 * size[1];
        MeshData {
            positions: vec![
                [-hx, -hy, 0.0],
                [hx, -hy, 0.0],
                [hx, hy, 0.0],
                [-hx, hy, 0.0],
            ],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uvs: vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
            indices: vec![[0, 1, 2], [0, 2, 3]],
            face_groups: vec![1, 1],
            conversion_lossy: false,
            source_representation: Some(RepresentationFamily::Mesh),
        }
    }

    pub fn transform_to_mat3x4(transform: &Transform3D) -> Mat3x4 {
        let m = transform.to_matrix();
        let cols = m.to_cols_array_2d();
        Mat3x4::from_cols(
            Vec3::new(cols[0][0], cols[0][1], cols[0][2]),
            Vec3::new(cols[1][0], cols[1][1], cols[1][2]),
            Vec3::new(cols[2][0], cols[2][1], cols[2][2]),
            Vec3::new(cols[3][0], cols[3][1], cols[3][2]),
        )
    }

    /// Build a `Manifold` from a `CadFeatureSpec` (extrude, revolve, shell).
    pub fn build_feature_manifold(
        spec: &CadFeatureSpec,
        base: Option<&Manifold>,
    ) -> Result<Manifold, GeometryError> {
        match spec {
            CadFeatureSpec::Extrude {
                profile,
                height,
                twist_degrees,
                scale_top,
                centered,
            } => {
                if *height <= 0.0 {
                    return Err(GeometryError::InvalidParameter(
                        "Extrude height must be > 0.".to_string(),
                    ));
                }
                let rings = profile.to_rings()?;
                let polys: Polygons = rings
                    .into_iter()
                    .map(|r| r.into_iter().map(|p| Vec2::new(p[0], p[1])).collect())
                    .collect();
                let n_divs = if twist_degrees.abs() > 1.0 { 16 } else { 1 };
                let mut m = Manifold::extrude(
                    &polys,
                    *height,
                    n_divs,
                    *twist_degrees,
                    Vec2::new(scale_top[0], scale_top[1]),
                );
                if *centered {
                    m = m.translate(Vec3::new(0.0, 0.0, -0.5 * height));
                }
                if m.status() != ManifoldError::NoError || m.is_empty() {
                    return Err(GeometryError::KernelFailure(format!(
                        "Extrude failed: {}",
                        m.status().to_str()
                    )));
                }
                Ok(m)
            }
            CadFeatureSpec::Revolve {
                profile,
                angle_degrees,
                segments,
            } => {
                if *angle_degrees <= 0.0 || *angle_degrees > 360.0 {
                    return Err(GeometryError::InvalidParameter(
                        "Revolve angle_degrees must be in (0, 360].".to_string(),
                    ));
                }
                let rings = profile.to_rings()?;
                let polys: Polygons = rings
                    .into_iter()
                    .map(|r| r.into_iter().map(|p| Vec2::new(p[0], p[1])).collect())
                    .collect();
                let m = Manifold::revolve(&polys, (*segments).max(8) as i32, *angle_degrees);
                if m.status() != ManifoldError::NoError || m.is_empty() {
                    return Err(GeometryError::KernelFailure(format!(
                        "Revolve failed: {}",
                        m.status().to_str()
                    )));
                }
                Ok(m)
            }
            CadFeatureSpec::Shell {
                wall_thickness,
                open_top,
            } => {
                let Some(solid) = base else {
                    return Err(GeometryError::InvalidParameter(
                        "Shell feature requires a base solid.".to_string(),
                    ));
                };
                if *wall_thickness <= 0.0 {
                    return Err(GeometryError::InvalidParameter(
                        "Shell wall_thickness must be > 0.".to_string(),
                    ));
                }
                let bb = solid.bounding_box();
                let size = [
                    bb.max.x - bb.min.x,
                    bb.max.y - bb.min.y,
                    bb.max.z - bb.min.z,
                ];
                let center = [
                    0.5 * (bb.min.x + bb.max.x),
                    0.5 * (bb.min.y + bb.max.y),
                    0.5 * (bb.min.z + bb.max.z),
                ];
                let inner_x = size[0] - 2.0 * wall_thickness;
                let inner_y = size[1] - 2.0 * wall_thickness;
                let inner_z = if *open_top {
                    size[2] - wall_thickness + 1.0
                } else {
                    size[2] - 2.0 * wall_thickness
                };
                if inner_x <= 0.0 || inner_y <= 0.0 || inner_z <= 0.0 {
                    return Err(GeometryError::InvalidParameter(format!(
                        "Wall thickness ({wall_thickness}) exceeds half of solid extent ({size:?})."
                    )));
                }
                let sx = inner_x / size[0];
                let sy = inner_y / size[1];
                let sz = (size[2] - 2.0 * wall_thickness).max(0.1 * wall_thickness) / size[2];
                let inner = if *open_top {
                    solid
                        .translate(Vec3::new(-center[0], -center[1], -center[2]))
                        .scale(Vec3::new(sx, sy, 1.0))
                        .translate(Vec3::new(center[0], center[1], center[2] + *wall_thickness))
                } else {
                    solid
                        .translate(Vec3::new(-center[0], -center[1], -center[2]))
                        .scale(Vec3::new(sx, sy, sz))
                        .translate(Vec3::new(center[0], center[1], center[2]))
                };
                let shelled = solid.difference(&inner);
                if shelled.status() != ManifoldError::NoError || shelled.is_empty() {
                    return Err(GeometryError::KernelFailure(
                        "Shell boolean subtraction produced an invalid or empty solid.".to_string(),
                    ));
                }
                Ok(shelled)
            }
            CadFeatureSpec::LinearFilletOrChamfer { .. } => {
                Err(GeometryError::UnsupportedOperation {
                    backend: MESH_BACKEND_NAME.to_string(),
                    operation: "fillet_or_chamfer".to_string(),
                    reason:
                        "Exact edge fillet/chamfer requires B-Rep topology or SDF smooth blending."
                            .to_string(),
                })
            }
        }
    }

    /// Decimate/simplify a mesh within a linear chord tolerance (`Phase 3` mesh operation).
    pub fn simplify_mesh(
        &self,
        geometry: &GeometryHandle,
        tolerance_mm: f64,
    ) -> Result<GeometryHandle, GeometryError> {
        if !tolerance_mm.is_finite() || tolerance_mm <= 0.0 {
            return Err(GeometryError::InvalidParameter(
                "Simplify tolerance_mm must be > 0.".to_string(),
            ));
        }
        let mesh = extract_mesh(geometry)?;
        let m = Self::mesh_data_to_manifold(mesh)?;
        let simplified = m.simplify(tolerance_mm);
        let out_mesh = Self::manifold_to_mesh_data(&simplified, RepresentationFamily::Mesh, true)?;
        let faces = infer_planar_face_descriptors(&out_mesh);
        Ok(GeometryHandle::new(
            new_id("geom"),
            MESH_BACKEND_NAME,
            MESH_BACKEND_VERSION,
            GeometryPayload::Mesh {
                mesh: out_mesh,
                faces,
            },
        ))
    }

    /// Repair duplicate vertices, unmerged seams, and recompute normals (`Phase 3` mesh repair).
    pub fn repair_mesh(&self, mesh: &MeshData) -> Result<GeometryHandle, GeometryError> {
        // Weld coincident vertices within 1e-6 tolerance and orient via Manifold robust constructor where closed.
        let welded = weld_coincident_vertices(mesh, 1e-6);
        let repaired = if let Ok(m) = Self::mesh_data_to_manifold(&welded) {
            Self::manifold_to_mesh_data(&m, RepresentationFamily::Mesh, false)?
        } else {
            let mut m = welded;
            m.recompute_normals_and_uvs();
            m
        };
        let faces = infer_planar_face_descriptors(&repaired);
        Ok(GeometryHandle::new(
            new_id("geom"),
            MESH_BACKEND_NAME,
            MESH_BACKEND_VERSION,
            GeometryPayload::Mesh {
                mesh: repaired,
                faces,
            },
        ))
    }
}

/// Analyze halfedge topology on any `MeshData` without assuming it came from `Manifold`.
pub fn analyze_mesh_topology(mesh: &MeshData) -> MeshTopologyStats {
    let mut directed_edges: FxHashMap<(u32, u32), usize> = FxHashMap::default();
    let mut undirected_edges: FxHashMap<(u32, u32), usize> = FxHashMap::default();
    let mut degenerate_triangles = 0usize;

    for tri in &mesh.indices {
        let (a, b, c) = (tri[0], tri[1], tri[2]);
        if a == b || b == c || c == a {
            degenerate_triangles += 1;
            continue;
        }
        let pa = glam::DVec3::from_array(mesh.positions[a as usize]);
        let pb = glam::DVec3::from_array(mesh.positions[b as usize]);
        let pc = glam::DVec3::from_array(mesh.positions[c as usize]);
        let area2 = (pb - pa).cross(pc - pa).length();
        if area2 < 1e-12 {
            degenerate_triangles += 1;
        }

        for (u, v) in [(a, b), (b, c), (c, a)] {
            *directed_edges.entry((u, v)).or_insert(0) += 1;
            let key = if u < v { (u, v) } else { (v, u) };
            *undirected_edges.entry(key).or_insert(0) += 1;
        }
    }

    let mut open_boundary_edges = 0usize;
    let mut non_manifold_edges = 0usize;
    let mut wind_mismatch_edges = 0usize;

    for (&(u, v), &count) in &undirected_edges {
        if count == 1 {
            open_boundary_edges += 1;
        } else if count > 2 {
            non_manifold_edges += 1;
        } else {
            let fwd = directed_edges.get(&(u, v)).copied().unwrap_or(0);
            let rev = directed_edges.get(&(v, u)).copied().unwrap_or(0);
            if fwd != 1 || rev != 1 {
                wind_mismatch_edges += 1;
            }
        }
    }

    let is_watertight =
        !mesh.indices.is_empty() && open_boundary_edges == 0 && non_manifold_edges == 0;
    let is_oriented = is_watertight && wind_mismatch_edges == 0;
    let is_manifold = non_manifold_edges == 0 && wind_mismatch_edges == 0;

    let v_cnt = mesh.positions.len() as i32;
    let e_cnt = undirected_edges.len() as i32;
    let f_cnt = mesh.indices.len() as i32;
    // Euler characteristic V - E + F = 2 - 2g for single closed shell
    let euler = v_cnt - e_cnt + f_cnt;
    let genus = if is_watertight && euler <= 2 {
        (2 - euler) / 2
    } else {
        0
    };

    MeshTopologyStats {
        edge_count: undirected_edges.len(),
        degenerate_triangles,
        open_boundary_edges,
        non_manifold_edges,
        wind_mismatch_edges,
        is_manifold,
        is_watertight,
        is_oriented,
        genus,
    }
}

#[derive(Debug, Clone, Copy)]
pub struct MeshTopologyStats {
    pub edge_count: usize,
    pub degenerate_triangles: usize,
    pub open_boundary_edges: usize,
    pub non_manifold_edges: usize,
    pub wind_mismatch_edges: usize,
    pub is_manifold: bool,
    pub is_watertight: bool,
    pub is_oriented: bool,
    pub genus: i32,
}

fn weld_coincident_vertices(mesh: &MeshData, eps: f64) -> MeshData {
    let inv = 1.0 / eps.max(1e-12);
    let mut map: FxHashMap<(i64, i64, i64), u32> = FxHashMap::default();
    let mut new_pos = Vec::new();
    let mut remap = Vec::with_capacity(mesh.positions.len());

    for p in &mesh.positions {
        let key = (
            (p[0] * inv).round() as i64,
            (p[1] * inv).round() as i64,
            (p[2] * inv).round() as i64,
        );
        let idx = *map.entry(key).or_insert_with(|| {
            let id = new_pos.len() as u32;
            new_pos.push(*p);
            id
        });
        remap.push(idx);
    }

    let mut new_indices = Vec::with_capacity(mesh.indices.len());
    let mut new_groups = Vec::new();
    for (ti, tri) in mesh.indices.iter().enumerate() {
        let a = remap[tri[0] as usize];
        let b = remap[tri[1] as usize];
        let c = remap[tri[2] as usize];
        if a != b && b != c && c != a {
            new_indices.push([a, b, c]);
            if let Some(&g) = mesh.face_groups.get(ti) {
                new_groups.push(g);
            }
        }
    }

    let mut out = MeshData {
        positions: new_pos,
        normals: Vec::new(),
        uvs: Vec::new(),
        indices: new_indices,
        face_groups: new_groups,
        conversion_lossy: mesh.conversion_lossy,
        source_representation: mesh.source_representation,
    };
    out.recompute_normals_and_uvs();
    out
}

/// Infer cardinal planar face groups from a mesh for basic semantic inspection on polygon meshes.
pub fn infer_planar_face_descriptors(mesh: &MeshData) -> Vec<TopologicalFaceDescriptor> {
    let cardinals: [(&str, [f64; 3]); 6] = [
        ("face.pos_z", [0.0, 0.0, 1.0]),
        ("face.neg_z", [0.0, 0.0, -1.0]),
        ("face.pos_x", [1.0, 0.0, 0.0]),
        ("face.neg_x", [-1.0, 0.0, 0.0]),
        ("face.pos_y", [0.0, 1.0, 0.0]),
        ("face.neg_y", [0.0, -1.0, 0.0]),
    ];
    let mut areas = [0.0f64; 6];
    let mut centroids = [glam::DVec3::ZERO; 6];

    for tri in &mesh.indices {
        let p0 = glam::DVec3::from_array(mesh.positions[tri[0] as usize]);
        let p1 = glam::DVec3::from_array(mesh.positions[tri[1] as usize]);
        let p2 = glam::DVec3::from_array(mesh.positions[tri[2] as usize]);
        let cross = (p1 - p0).cross(p2 - p0);
        let area = 0.5 * cross.length();
        if area < 1e-12 {
            continue;
        }
        let n = cross / (2.0 * area);
        let center = (p0 + p1 + p2) / 3.0;
        for (idx, (_, dir)) in cardinals.iter().enumerate() {
            let d = glam::DVec3::from_array(*dir);
            if n.dot(d) > 0.985 {
                areas[idx] += area;
                centroids[idx] += center * area;
                break;
            }
        }
    }

    let mut out = Vec::new();
    for (idx, (id, dir)) in cardinals.iter().enumerate() {
        if areas[idx] > 1e-6 {
            let origin = (centroids[idx] / areas[idx]).to_array();
            out.push(TopologicalFaceDescriptor {
                persistent_id: (*id).to_string(),
                surface_kind: AnalyticSurfaceKind::Plane,
                direction: *dir,
                origin,
                diameter: None,
                is_internal_cavity_or_hole: false,
                area: areas[idx],
                tags: vec!["planar".to_string()],
            });
        }
    }
    out
}

fn extract_mesh(geometry: &GeometryHandle) -> Result<&MeshData, GeometryError> {
    match &geometry.payload {
        GeometryPayload::Mesh { mesh, .. } => Ok(mesh),
        other => Err(GeometryError::RepresentationMismatch {
            expected: "mesh".to_string(),
            actual: other.representation().as_str().to_string(),
        }),
    }
}

impl GeometryKernel for ManifoldMeshKernel {
    fn capabilities(&self) -> KernelCapabilities {
        KernelCapabilities {
            backend_name: MESH_BACKEND_NAME.to_string(),
            backend_version: MESH_BACKEND_VERSION.to_string(),
            representation: RepresentationFamily::Mesh,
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
                "plane".into(),
            ],
            boolean_operations: vec!["union".into(), "difference".into(), "intersection".into()],
            feature_operations: vec!["extrude".into(), "revolve".into(), "shell".into()],
            mesh_operations: vec![
                "simplify".into(),
                "repair".into(),
                "recompute_normals".into(),
                "convex_hull".into(),
            ],
            sdf_operations: vec![],
            default_linear_tolerance_mm: 1e-5,
            limitations: vec![
                "Curved primitives (sphere, cylinder, cone, torus, capsule) are discretized into guaranteed-manifold triangle meshes.".into(),
                "Exact analytic NURBS/cylindrical surface definitions are not preserved natively on the Mesh backend; use the 'brep' backend when exact CAD surface semantics are required.".into(),
            ],
        }
    }

    fn create_primitive(
        &self,
        specification: PrimitiveSpec,
    ) -> Result<GeometryHandle, GeometryError> {
        specification.validate()?;
        if let PrimitiveSpec::Plane { size, thickness } = specification {
            if thickness == 0.0 {
                let mesh = Self::build_zero_thickness_plane(size);
                let faces = infer_planar_face_descriptors(&mesh);
                return Ok(GeometryHandle::new(
                    new_id("geom"),
                    MESH_BACKEND_NAME,
                    MESH_BACKEND_VERSION,
                    GeometryPayload::Mesh { mesh, faces },
                ));
            }
        }
        let manifold = Self::build_primitive_manifold(&specification)?;
        let lossy = !matches!(
            specification,
            PrimitiveSpec::Box { .. } | PrimitiveSpec::Cube { .. } | PrimitiveSpec::Plane { .. }
        );
        let mesh = Self::manifold_to_mesh_data(&manifold, RepresentationFamily::Mesh, lossy)?;
        let faces = infer_planar_face_descriptors(&mesh);
        Ok(GeometryHandle::new(
            new_id("geom"),
            MESH_BACKEND_NAME,
            MESH_BACKEND_VERSION,
            GeometryPayload::Mesh { mesh, faces },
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
        let mesh = extract_mesh(geometry)?;
        let transformed = mesh.transformed(transform);
        let faces = infer_planar_face_descriptors(&transformed);
        Ok(GeometryHandle::new(
            new_id("geom"),
            MESH_BACKEND_NAME,
            MESH_BACKEND_VERSION,
            GeometryPayload::Mesh {
                mesh: transformed,
                faces,
            },
        ))
    }

    fn boolean_operation(
        &self,
        operation: BooleanOperation,
        lhs: &GeometryHandle,
        rhs: &GeometryHandle,
        tolerance_mm: f64,
    ) -> Result<GeometryHandle, GeometryError> {
        let lhs_mesh = extract_mesh(lhs)?;
        let rhs_mesh = extract_mesh(rhs)?;
        let mut m_lhs = Self::mesh_data_to_manifold(lhs_mesh)?;
        let mut m_rhs = Self::mesh_data_to_manifold(rhs_mesh)?;
        if tolerance_mm > 0.0 && tolerance_mm.is_finite() {
            m_lhs = m_lhs.set_tolerance(tolerance_mm);
            m_rhs = m_rhs.set_tolerance(tolerance_mm);
        }

        let result = match operation {
            BooleanOperation::Union => m_lhs.union(&m_rhs),
            BooleanOperation::Difference => m_lhs.difference(&m_rhs),
            BooleanOperation::Intersection => m_lhs.intersection(&m_rhs),
        };

        if result.status() != ManifoldError::NoError {
            return Err(GeometryError::BooleanFailed {
                backend: MESH_BACKEND_NAME.to_string(),
                reason: format!("Manifold status: {}", result.status().to_str()),
            });
        }
        if result.is_empty() {
            return Err(GeometryError::BooleanFailed {
                backend: MESH_BACKEND_NAME.to_string(),
                reason: format!(
                    "Boolean '{}' produced an empty solid (operands may be disjoint or completely subtracted).",
                    operation.as_str()
                ),
            });
        }

        let out_mesh = Self::manifold_to_mesh_data(
            &result,
            RepresentationFamily::Mesh,
            lhs_mesh.conversion_lossy || rhs_mesh.conversion_lossy,
        )?;
        let stats = analyze_mesh_topology(&out_mesh);
        if !stats.is_manifold || !stats.is_watertight {
            return Err(GeometryError::InvalidTopology(
                "Boolean output failed post-operation manifold/watertight invariant.".to_string(),
            ));
        }
        let faces = infer_planar_face_descriptors(&out_mesh);
        Ok(GeometryHandle::new(
            new_id("geom"),
            MESH_BACKEND_NAME,
            MESH_BACKEND_VERSION,
            GeometryPayload::Mesh {
                mesh: out_mesh,
                faces,
            },
        ))
    }

    fn inspect(&self, geometry: &GeometryHandle) -> Result<GeometryInspection, GeometryError> {
        let (mesh, faces) = match &geometry.payload {
            GeometryPayload::Mesh { mesh, faces } => (mesh, faces),
            other => {
                return Err(GeometryError::RepresentationMismatch {
                    expected: "mesh".to_string(),
                    actual: other.representation().as_str().to_string(),
                })
            }
        };
        let bounds = mesh
            .bounds()
            .unwrap_or_else(|| BoundingBox3D::new([0.0, 0.0, 0.0], [0.0, 0.0, 0.0]));
        let stats = analyze_mesh_topology(mesh);
        let (signed_vol, surface_area) = mesh.signed_volume_and_area();
        let volume = if stats.is_watertight {
            signed_vol.abs()
        } else {
            0.0
        };
        Ok(GeometryInspection {
            representation: RepresentationFamily::Mesh,
            backend_name: MESH_BACKEND_NAME.to_string(),
            backend_version: MESH_BACKEND_VERSION.to_string(),
            bounds,
            dimensions: bounds.dimensions(),
            volume,
            surface_area,
            center_of_mass: mesh.center_of_mass(),
            vertex_count: mesh.positions.len(),
            edge_count: stats.edge_count,
            triangle_count: mesh.indices.len(),
            analytic_face_count: faces.len(),
            is_manifold: stats.is_manifold,
            is_watertight: stats.is_watertight,
            is_oriented: stats.is_oriented && (signed_vol >= 0.0 || !stats.is_watertight),
            genus: stats.genus,
            degenerate_triangles: stats.degenerate_triangles,
            open_boundary_edges: stats.open_boundary_edges,
            non_manifold_edges: stats.non_manifold_edges,
            tolerance_mm: 1e-5,
            faces: faces.clone(),
        })
    }

    fn tessellate(
        &self,
        geometry: &GeometryHandle,
        _options: TessellationOptions,
    ) -> Result<MeshData, GeometryError> {
        let mesh = extract_mesh(geometry)?;
        Ok(mesh.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn primitives_and_booleans_preserve_watertight_manifold_topology() {
        let kernel = ManifoldMeshKernel::new();
        let outer = kernel
            .create_primitive(PrimitiveSpec::Box {
                size: [100.0, 80.0, 40.0],
            })
            .unwrap();
        let cavity_raw = kernel
            .create_primitive(PrimitiveSpec::Box {
                size: [94.0, 74.0, 38.0],
            })
            .unwrap();
        let cavity = kernel
            .apply_transform(&cavity_raw, &Transform3D::from_translation(0.0, 0.0, 3.0))
            .unwrap();

        let hollow = kernel
            .boolean_operation(BooleanOperation::Difference, &outer, &cavity, 1e-4)
            .unwrap();
        let info = kernel.inspect(&hollow).unwrap();
        assert!(info.is_manifold);
        assert!(info.is_watertight);
        assert!(info.is_oriented);
        assert_eq!(info.open_boundary_edges, 0);
        assert_eq!(info.non_manifold_edges, 0);
        // Outer vol = 320,000; cavity overlap z in [-16..+20] = 36mm height -> 94*74*36 = 250,416 -> net = 69,584
        assert!((info.volume - 69_584.0).abs() < 1.0);
    }
}
