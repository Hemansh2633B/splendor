//! Common geometry abstraction, capabilities, parametric primitive specifications,
//! CAD feature specifications, boolean/SDF specs, mesh buffers, and topological descriptors.

use glam::DVec3;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::{
    sha256_hex, BoundingBox3D, ErrorCode, RepresentationFamily, SplendorError, Transform3D,
    MAX_COORDINATE,
};
use thiserror::Error;

/// Capabilities declared explicitly by a `GeometryKernel` implementation (`AGENTS.md`, `docs/AI_PROTOCOL.md`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct KernelCapabilities {
    pub backend_name: String,
    pub backend_version: String,
    pub representation: RepresentationFamily,
    pub exact_analytic_surfaces: bool,
    pub persistent_topology_naming: bool,
    pub primitives: Vec<String>,
    pub boolean_operations: Vec<String>,
    pub feature_operations: Vec<String>,
    pub mesh_operations: Vec<String>,
    pub sdf_operations: Vec<String>,
    pub default_linear_tolerance_mm: f64,
    pub limitations: Vec<String>,
}

/// Parametric primitive specification in canonical scene length units.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "primitive", rename_all = "snake_case", deny_unknown_fields)]
pub enum PrimitiveSpec {
    /// Axis-aligned box centered at local origin `[-sx/2..+sx/2, -sy/2..+sy/2, -sz/2..+sz/2]`.
    Box { size: [f64; 3] },
    /// Cube of uniform edge length centered at local origin.
    Cube { size: f64 },
    /// Sphere centered at local origin.
    Sphere {
        radius: f64,
        #[serde(default = "default_segments")]
        segments: u32,
    },
    /// Cylinder along local `+Z` axis centered at local origin (`z in [-height/2, +height/2]`).
    Cylinder {
        radius: f64,
        height: f64,
        #[serde(default = "default_segments")]
        segments: u32,
    },
    /// Cone / frustum along local `+Z` axis centered at local origin.
    Cone {
        radius_bottom: f64,
        #[serde(default)]
        radius_top: f64,
        height: f64,
        #[serde(default = "default_segments")]
        segments: u32,
    },
    /// Torus in the local `XY` plane centered at origin (`major_radius` from Z axis, `minor_radius` tube).
    Torus {
        major_radius: f64,
        minor_radius: f64,
        #[serde(default = "default_segments")]
        major_segments: u32,
        #[serde(default = "default_minor_segments")]
        minor_segments: u32,
    },
    /// Capsule along local `Z` axis with hemispherical caps (`total_height = cylinder_height + 2 * radius`).
    Capsule {
        radius: f64,
        cylinder_height: f64,
        #[serde(default = "default_segments")]
        segments: u32,
    },
    /// Thin bounded planar plate in local `XY` (`thickness` defaults to `0.0` for pure surface or `>0` for thin solid).
    Plane {
        size: [f64; 2],
        #[serde(default)]
        thickness: f64,
    },
}

fn default_segments() -> u32 {
    32
}

fn default_minor_segments() -> u32 {
    24
}

impl PrimitiveSpec {
    fn lengths(&self) -> Vec<f64> {
        match *self {
            Self::Box { size } => size.to_vec(),
            Self::Cube { size } => vec![size],
            Self::Sphere { radius, .. } => vec![radius],
            Self::Cylinder { radius, height, .. } => vec![radius, height],
            Self::Cone {
                radius_bottom,
                radius_top,
                height,
                ..
            } => vec![radius_bottom, radius_top, height],
            Self::Torus {
                major_radius,
                minor_radius,
                ..
            } => vec![major_radius, minor_radius],
            Self::Capsule {
                radius,
                cylinder_height,
                ..
            } => vec![radius, cylinder_height],
            Self::Plane { size, thickness } => vec![size[0], size[1], thickness],
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Box { .. } => "box",
            Self::Cube { .. } => "cube",
            Self::Sphere { .. } => "sphere",
            Self::Cylinder { .. } => "cylinder",
            Self::Cone { .. } => "cone",
            Self::Torus { .. } => "torus",
            Self::Capsule { .. } => "capsule",
            Self::Plane { .. } => "plane",
        }
    }

    pub fn validate(&self) -> Result<(), GeometryError> {
        let pos = |v: f64, name: &str| {
            if !v.is_finite() || v <= 0.0 {
                Err(GeometryError::InvalidParameter(format!(
                    "Parameter '{name}' must be finite and > 0 (got {v})."
                )))
            } else {
                Ok(())
            }
        };
        if let Some(v) = self.lengths().iter().find(|v| v.abs() > MAX_COORDINATE) {
            return Err(GeometryError::InvalidParameter(format!(
                "Primitive lengths must not exceed {MAX_COORDINATE:e} (got {v:e})."
            )));
        }
        match *self {
            Self::Box { size } => {
                pos(size[0], "size[0]")?;
                pos(size[1], "size[1]")?;
                pos(size[2], "size[2]")?;
            }
            Self::Cube { size } => pos(size, "size")?,
            Self::Sphere { radius, segments } => {
                pos(radius, "radius")?;
                if !(6..=512).contains(&segments) {
                    return Err(GeometryError::InvalidParameter(
                        "Sphere segments must be in 6..=512.".to_string(),
                    ));
                }
            }
            Self::Cylinder {
                radius,
                height,
                segments,
            } => {
                pos(radius, "radius")?;
                pos(height, "height")?;
                if !(6..=512).contains(&segments) {
                    return Err(GeometryError::InvalidParameter(
                        "Cylinder segments must be in 6..=512.".to_string(),
                    ));
                }
            }
            Self::Cone {
                radius_bottom,
                radius_top,
                height,
                segments,
            } => {
                if !radius_bottom.is_finite()
                    || !radius_top.is_finite()
                    || radius_bottom < 0.0
                    || radius_top < 0.0
                    || (radius_bottom + radius_top) <= 0.0
                {
                    return Err(GeometryError::InvalidParameter(
                        "Cone radii must be non-negative and at least one radius > 0.".to_string(),
                    ));
                }
                pos(height, "height")?;
                if !(6..=512).contains(&segments) {
                    return Err(GeometryError::InvalidParameter(
                        "Cone segments must be in 6..=512.".to_string(),
                    ));
                }
            }
            Self::Torus {
                major_radius,
                minor_radius,
                major_segments,
                minor_segments,
            } => {
                pos(major_radius, "major_radius")?;
                pos(minor_radius, "minor_radius")?;
                if minor_radius >= major_radius {
                    return Err(GeometryError::InvalidParameter(
                        "Torus minor_radius must be strictly less than major_radius.".to_string(),
                    ));
                }
                if !(8..=512).contains(&major_segments) || !(6..=512).contains(&minor_segments) {
                    return Err(GeometryError::InvalidParameter(
                        "Torus segments must be in 8..=512 (major) and 6..=512 (minor)."
                            .to_string(),
                    ));
                }
            }
            Self::Capsule {
                radius,
                cylinder_height,
                segments,
            } => {
                pos(radius, "radius")?;
                if !cylinder_height.is_finite() || cylinder_height < 0.0 {
                    return Err(GeometryError::InvalidParameter(
                        "Capsule cylinder_height must be finite and >= 0.".to_string(),
                    ));
                }
                if !(8..=512).contains(&segments) {
                    return Err(GeometryError::InvalidParameter(
                        "Capsule segments must be in 8..=512.".to_string(),
                    ));
                }
            }
            Self::Plane { size, thickness } => {
                pos(size[0], "size[0]")?;
                pos(size[1], "size[1]")?;
                if !thickness.is_finite() || thickness < 0.0 {
                    return Err(GeometryError::InvalidParameter(
                        "Plane thickness must be finite and >= 0.".to_string(),
                    ));
                }
            }
        }
        Ok(())
    }
}

/// 2D closed profile for extrusion, revolution, lofting, and sweeping.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "profile_kind", rename_all = "snake_case")]
pub enum Profile2D {
    Rectangle {
        width: f64,
        height: f64,
        #[serde(default)]
        center: [f64; 2],
    },
    Circle {
        radius: f64,
        #[serde(default)]
        center: [f64; 2],
        #[serde(default = "default_segments")]
        segments: u32,
    },
    Polygon {
        /// Counter-clockwise outer ring vertices in 2D sketch plane.
        outer: Vec<[f64; 2]>,
        /// Optional clockwise hole rings.
        #[serde(default)]
        holes: Vec<Vec<[f64; 2]>>,
    },
}

impl Profile2D {
    pub fn to_rings(&self) -> Result<Vec<Vec<[f64; 2]>>, GeometryError> {
        match self {
            Self::Rectangle {
                width,
                height,
                center,
            } => {
                if *width <= 0.0 || *height <= 0.0 {
                    return Err(GeometryError::InvalidParameter(
                        "Rectangle width and height must be > 0.".to_string(),
                    ));
                }
                let hx = 0.5 * width;
                let hy = 0.5 * height;
                Ok(vec![vec![
                    [center[0] - hx, center[1] - hy],
                    [center[0] + hx, center[1] - hy],
                    [center[0] + hx, center[1] + hy],
                    [center[0] - hx, center[1] + hy],
                ]])
            }
            Self::Circle {
                radius,
                center,
                segments,
            } => {
                if *radius <= 0.0 || *segments < 6 {
                    return Err(GeometryError::InvalidParameter(
                        "Circle radius must be > 0 and segments >= 6.".to_string(),
                    ));
                }
                let mut ring = Vec::with_capacity(*segments as usize);
                for i in 0..*segments {
                    let theta = 2.0 * std::f64::consts::PI * (i as f64) / (*segments as f64);
                    ring.push([
                        center[0] + radius * theta.cos(),
                        center[1] + radius * theta.sin(),
                    ]);
                }
                Ok(vec![ring])
            }
            Self::Polygon { outer, holes } => {
                if outer.len() < 3 {
                    return Err(GeometryError::InvalidParameter(
                        "Polygon outer ring must have at least 3 vertices.".to_string(),
                    ));
                }
                let mut rings = vec![outer.clone()];
                for h in holes {
                    if h.len() < 3 {
                        return Err(GeometryError::InvalidParameter(
                            "Polygon hole ring must have at least 3 vertices.".to_string(),
                        ));
                    }
                    rings.push(h.clone());
                }
                Ok(rings)
            }
        }
    }
}

/// Parametric CAD feature operations (`Phase 2`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "feature", rename_all = "snake_case")]
pub enum CadFeatureSpec {
    Extrude {
        profile: Profile2D,
        height: f64,
        #[serde(default)]
        twist_degrees: f64,
        #[serde(default = "default_one_vec2")]
        scale_top: [f64; 2],
        #[serde(default = "default_true")]
        centered: bool,
    },
    Revolve {
        profile: Profile2D,
        #[serde(default = "default_360")]
        angle_degrees: f64,
        #[serde(default = "default_segments")]
        segments: u32,
    },
    Shell {
        /// Wall thickness (`> 0` hollows inward while optionally opening top face).
        wall_thickness: f64,
        #[serde(default = "default_true")]
        open_top: bool,
    },
    LinearFilletOrChamfer {
        #[serde(default)]
        radius_or_distance: f64,
        #[serde(default)]
        chamfer: bool,
    },
}

fn default_one_vec2() -> [f64; 2] {
    [1.0, 1.0]
}
fn default_true() -> bool {
    true
}
fn default_360() -> f64 {
    360.0
}

/// Boolean CSG operation types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BooleanOperation {
    Union,
    #[serde(alias = "subtract")]
    Difference,
    #[serde(alias = "intersect")]
    Intersection,
}

impl BooleanOperation {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Union => "union",
            Self::Difference => "difference",
            Self::Intersection => "intersection",
        }
    }
}

/// Options controlling tolerance and shading when tessellating exact B-Rep or SDF geometry to `MeshData`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TessellationOptions {
    pub chord_tolerance_mm: f64,
    pub angle_tolerance_deg: f64,
    pub sdf_grid_resolution: u32,
    pub compute_normals: bool,
    pub compute_uvs: bool,
    /// Refuse to mesh curved boundary surfaces whose triangle count would exceed this.
    pub max_triangles: usize,
}

impl Default for TessellationOptions {
    fn default() -> Self {
        Self {
            chord_tolerance_mm: 0.05,
            angle_tolerance_deg: 5.0,
            sdf_grid_resolution: 48,
            compute_normals: true,
            compute_uvs: true,
            max_triangles: 1_000_000,
        }
    }
}

/// Canonical indexed triangle mesh payload (`docs/SCENE_FORMAT.md`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MeshData {
    /// Vertex positions in canonical units (`[x, y, z]`).
    pub positions: Vec<[f64; 3]>,
    /// Per-vertex unit normals (`[nx, ny, nz]`).
    pub normals: Vec<[f64; 3]>,
    /// Optional UV0 coordinates (`[u, v]`).
    pub uvs: Vec<[f64; 2]>,
    /// Counter-clockwise triangle vertex indices (`[i0, i1, i2]`).
    pub indices: Vec<[u32; 3]>,
    /// Optional per-triangle face/feature group IDs for persistent topological mapping.
    #[serde(default)]
    pub face_groups: Vec<u32>,
    /// Indicates whether conversion from the source representation lost exact analytic fidelity.
    #[serde(default)]
    pub conversion_lossy: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_representation: Option<RepresentationFamily>,
}

impl MeshData {
    pub fn bounds(&self) -> Option<BoundingBox3D> {
        BoundingBox3D::from_points(&self.positions)
    }

    pub fn transformed(&self, transform: &Transform3D) -> Self {
        let m = transform.to_matrix();
        let inv_transpose = m.inverse().transpose();
        let det_negative = m.determinant() < 0.0;

        let positions: Vec<[f64; 3]> = self
            .positions
            .iter()
            .map(|p| m.transform_point3(DVec3::from_array(*p)).to_array())
            .collect();

        let normals: Vec<[f64; 3]> = self
            .normals
            .iter()
            .map(|n| {
                let tn = inv_transpose.transform_vector3(DVec3::from_array(*n));
                let norm = tn.normalize_or_zero();
                if det_negative {
                    (-norm).to_array()
                } else {
                    norm.to_array()
                }
            })
            .collect();

        let indices = if det_negative {
            self.indices.iter().map(|t| [t[0], t[2], t[1]]).collect()
        } else {
            self.indices.clone()
        };

        Self {
            positions,
            normals,
            uvs: self.uvs.clone(),
            indices,
            face_groups: self.face_groups.clone(),
            conversion_lossy: self.conversion_lossy,
            source_representation: self.source_representation,
        }
    }

    /// Recompute per-vertex area-weighted normals from triangle winding and generate planar/box UVs if absent.
    pub fn recompute_normals_and_uvs(&mut self) {
        let mut accum = vec![DVec3::ZERO; self.positions.len()];
        for tri in &self.indices {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 < self.positions.len() && i1 < self.positions.len() && i2 < self.positions.len() {
                let p0 = DVec3::from_array(self.positions[i0]);
                let p1 = DVec3::from_array(self.positions[i1]);
                let p2 = DVec3::from_array(self.positions[i2]);
                let fn_vec = (p1 - p0).cross(p2 - p0);
                accum[i0] += fn_vec;
                accum[i1] += fn_vec;
                accum[i2] += fn_vec;
            }
        }
        self.normals = accum
            .into_iter()
            .map(|v| {
                let n = v.normalize_or_zero();
                if n.length_squared() < 0.5 {
                    [0.0, 0.0, 1.0]
                } else {
                    n.to_array()
                }
            })
            .collect();

        if self.uvs.len() != self.positions.len() {
            if let Some(bbox) = self.bounds() {
                let dims = bbox.dimensions();
                let sx = dims[0].max(1e-6);
                let sy = dims[1].max(1e-6);
                let sz = dims[2].max(1e-6);
                self.uvs = self
                    .positions
                    .iter()
                    .zip(self.normals.iter())
                    .map(|(p, n)| {
                        let ax = n[0].abs();
                        let ay = n[1].abs();
                        let az = n[2].abs();
                        if az >= ax && az >= ay {
                            [(p[0] - bbox.min[0]) / sx, (p[1] - bbox.min[1]) / sy]
                        } else if ax >= ay {
                            [(p[1] - bbox.min[1]) / sy, (p[2] - bbox.min[2]) / sz]
                        } else {
                            [(p[0] - bbox.min[0]) / sx, (p[2] - bbox.min[2]) / sz]
                        }
                    })
                    .collect();
            } else {
                self.uvs = vec![[0.0, 0.0]; self.positions.len()];
            }
        }
    }

    /// Split shared vertices across sharp edges so flat CAD faces render crisp normals in GLB/Three.js,
    /// while preserving topological connectivity in the canonical `MeshData` before export if desired.
    pub fn with_split_sharp_normals(&self, crease_angle_deg: f64) -> Self {
        let cos_limit = crease_angle_deg.to_radians().cos();
        let mut out_pos = Vec::with_capacity(self.indices.len() * 3);
        let mut out_norm = Vec::with_capacity(self.indices.len() * 3);
        let mut out_uv = Vec::with_capacity(self.indices.len() * 3);
        let mut out_idx = Vec::with_capacity(self.indices.len());

        // Compute face normals first
        let face_normals: Vec<DVec3> = self
            .indices
            .iter()
            .map(|tri| {
                let p0 = DVec3::from_array(self.positions[tri[0] as usize]);
                let p1 = DVec3::from_array(self.positions[tri[1] as usize]);
                let p2 = DVec3::from_array(self.positions[tri[2] as usize]);
                (p1 - p0).cross(p2 - p0).normalize_or_zero()
            })
            .collect();

        // Map original vertex -> incident faces
        let mut vert_faces: Vec<Vec<usize>> = vec![Vec::new(); self.positions.len()];
        for (fi, tri) in self.indices.iter().enumerate() {
            for &vi in tri {
                vert_faces[vi as usize].push(fi);
            }
        }

        for (fi, tri) in self.indices.iter().enumerate() {
            let fn_cur = face_normals[fi];
            let base = out_pos.len() as u32;
            for &vi in tri {
                let v_idx = vi as usize;
                let mut smooth = DVec3::ZERO;
                for &other_fi in &vert_faces[v_idx] {
                    let fn_other = face_normals[other_fi];
                    if fn_cur.dot(fn_other) >= cos_limit {
                        smooth += fn_other;
                    }
                }
                let n = smooth.normalize_or_zero();
                let final_n = if n.length_squared() < 0.5 {
                    [0.0, 0.0, 1.0]
                } else {
                    n.to_array()
                };
                out_pos.push(self.positions[v_idx]);
                out_norm.push(final_n);
                out_uv.push(self.uvs.get(v_idx).copied().unwrap_or([0.0, 0.0]));
            }
            out_idx.push([base, base + 1, base + 2]);
        }

        Self {
            positions: out_pos,
            normals: out_norm,
            uvs: out_uv,
            indices: out_idx,
            face_groups: self.face_groups.clone(),
            conversion_lossy: self.conversion_lossy,
            source_representation: self.source_representation,
        }
    }

    /// Signed volume via divergence theorem and total surface area.
    pub fn signed_volume_and_area(&self) -> (f64, f64) {
        let mut vol6 = 0.0;
        let mut area = 0.0;
        for tri in &self.indices {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 < self.positions.len() && i1 < self.positions.len() && i2 < self.positions.len() {
                let p0 = DVec3::from_array(self.positions[i0]);
                let p1 = DVec3::from_array(self.positions[i1]);
                let p2 = DVec3::from_array(self.positions[i2]);
                vol6 += p0.dot(p1.cross(p2));
                area += 0.5 * (p1 - p0).cross(p2 - p0).length();
            }
        }
        (vol6 / 6.0, area)
    }

    /// Compute volume-weighted centroid for closed meshes (falls back to AABB center if near-zero volume).
    pub fn center_of_mass(&self) -> [f64; 3] {
        let mut vol6 = 0.0;
        let mut weighted = DVec3::ZERO;
        for tri in &self.indices {
            let (i0, i1, i2) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
            if i0 < self.positions.len() && i1 < self.positions.len() && i2 < self.positions.len() {
                let p0 = DVec3::from_array(self.positions[i0]);
                let p1 = DVec3::from_array(self.positions[i1]);
                let p2 = DVec3::from_array(self.positions[i2]);
                let v = p0.dot(p1.cross(p2));
                vol6 += v;
                weighted += v * (p0 + p1 + p2);
            }
        }
        if vol6.abs() > 1e-9 {
            (weighted / (4.0 * vol6)).to_array()
        } else {
            self.bounds().map(|b| b.center()).unwrap_or([0.0, 0.0, 0.0])
        }
    }
}

/// Persistent semantic surface/topological feature descriptor (`docs/SCENE_FORMAT.md` §5, §8).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct TopologicalFaceDescriptor {
    /// Persistent semantic ID (e.g. `face.top`, `face.hole_01.cylindrical_wall`).
    pub persistent_id: String,
    pub surface_kind: AnalyticSurfaceKind,
    /// Outward normal (for planar faces) or axis direction (for cylindrical/conical/toroidal faces).
    pub direction: [f64; 3],
    pub origin: [f64; 3],
    /// Characteristic diameter in canonical units (populated for cylindrical holes, bosses, spheres).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diameter: Option<f64>,
    #[serde(default)]
    pub is_internal_cavity_or_hole: bool,
    pub area: f64,
    #[serde(default)]
    pub tags: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AnalyticSurfaceKind {
    Plane,
    Cylinder,
    Cone,
    Sphere,
    Torus,
    FreeformOrSampled,
}

/// Legacy analytic CSG recipe (not a trimmed boundary solid) stored in `GeometryPayload::Brep`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "node_kind", rename_all = "snake_case")]
pub enum BrepNode {
    Primitive {
        spec: PrimitiveSpec,
        transform: Transform3D,
    },
    Feature {
        spec: CadFeatureSpec,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<Box<BrepNode>>,
        transform: Transform3D,
    },
    Boolean {
        op: BooleanOperation,
        lhs: Box<BrepNode>,
        rhs: Box<BrepNode>,
        tolerance_mm: f64,
    },
    Transformed {
        inner: Box<BrepNode>,
        transform: Transform3D,
    },
}

/// Exact composable Signed Distance Field tree stored in `GeometryPayload::Sdf`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "sdf_kind", rename_all = "snake_case")]
pub enum SdfNode {
    Primitive {
        spec: PrimitiveSpec,
        transform: Transform3D,
    },
    Boolean {
        op: BooleanOperation,
        lhs: Box<SdfNode>,
        rhs: Box<SdfNode>,
    },
    SmoothUnion {
        lhs: Box<SdfNode>,
        rhs: Box<SdfNode>,
        blend_radius: f64,
    },
    SmoothDifference {
        lhs: Box<SdfNode>,
        rhs: Box<SdfNode>,
        blend_radius: f64,
    },
    Offset {
        inner: Box<SdfNode>,
        offset_distance: f64,
    },
    Shell {
        inner: Box<SdfNode>,
        thickness: f64,
    },
    Transformed {
        inner: Box<SdfNode>,
        transform: Transform3D,
    },
}

/// Concrete serializable payload for a geometry resource, preserving representation separation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "representation", rename_all = "snake_case")]
pub enum GeometryPayload {
    Brep {
        solid: BrepNode,
        tolerance_mm: f64,
        faces: Vec<TopologicalFaceDescriptor>,
        /// Legacy mesh preview; not an exact B-Rep verification result.
        cached_manifold_mesh: MeshData,
    },
    /// Versioned genuine boundary topology. Internal JSON contains backend geometry,
    /// connectivity and persisted opaque public topology IDs, never a recipe/mesh.
    BrepSolid {
        schema_version: u32,
        backend_schema: String,
        topology: serde_json::Value,
    },
    Mesh {
        mesh: MeshData,
        faces: Vec<TopologicalFaceDescriptor>,
    },
    Sdf {
        field: SdfNode,
        bounds: BoundingBox3D,
        faces: Vec<TopologicalFaceDescriptor>,
    },
}

impl GeometryPayload {
    pub fn representation(&self) -> RepresentationFamily {
        match self {
            Self::Brep { .. } | Self::BrepSolid { .. } => RepresentationFamily::Brep,
            Self::Mesh { .. } => RepresentationFamily::Mesh,
            Self::Sdf { .. } => RepresentationFamily::Sdf,
        }
    }

    pub fn faces(&self) -> &[TopologicalFaceDescriptor] {
        match self {
            Self::Brep { faces, .. } | Self::Mesh { faces, .. } | Self::Sdf { faces, .. } => faces,
            Self::BrepSolid { .. } => &[],
        }
    }
}

/// Content-addressed handle wrapping a `GeometryPayload`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeometryHandle {
    pub resource_id: String,
    pub content_hash: String,
    pub backend_name: String,
    pub backend_version: String,
    pub payload: GeometryPayload,
}

impl GeometryHandle {
    pub fn new(
        resource_id: impl Into<String>,
        backend_name: impl Into<String>,
        backend_version: impl Into<String>,
        payload: GeometryPayload,
    ) -> Self {
        let bytes = serde_json::to_vec(&payload).unwrap_or_default();
        let content_hash = sha256_hex(&bytes);
        Self {
            resource_id: resource_id.into(),
            content_hash,
            backend_name: backend_name.into(),
            backend_version: backend_version.into(),
            payload,
        }
    }

    pub fn representation(&self) -> RepresentationFamily {
        self.payload.representation()
    }
}

/// Comprehensive geometric & topological inspection report returned by `GeometryKernel::inspect`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeometryInspection {
    pub representation: RepresentationFamily,
    pub backend_name: String,
    pub backend_version: String,
    pub bounds: BoundingBox3D,
    pub dimensions: [f64; 3],
    pub volume: f64,
    pub surface_area: f64,
    pub center_of_mass: [f64; 3],
    pub vertex_count: usize,
    pub edge_count: usize,
    pub triangle_count: usize,
    pub analytic_face_count: usize,
    pub is_manifold: bool,
    pub is_watertight: bool,
    pub is_oriented: bool,
    pub genus: i32,
    pub degenerate_triangles: usize,
    pub open_boundary_edges: usize,
    pub non_manifold_edges: usize,
    pub tolerance_mm: f64,
    pub faces: Vec<TopologicalFaceDescriptor>,
}

/// Kernel-layer error type convertible into canonical `SplendorError`.
#[derive(Debug, Error)]
pub enum GeometryError {
    #[error("Unresolved topology dependency: {0}")]
    UnresolvedTopologyDependency(String),
    #[error("Invalid geometry parameter: {0}")]
    InvalidParameter(String),
    #[error("Unsupported operation '{operation}' on backend '{backend}': {reason}")]
    UnsupportedOperation {
        backend: String,
        operation: String,
        reason: String,
    },
    #[error("Representation mismatch: expected '{expected}', got '{actual}'")]
    RepresentationMismatch { expected: String, actual: String },
    #[error("Boolean operation failed in '{backend}': {reason}")]
    BooleanFailed { backend: String, reason: String },
    #[error("Topology validation failed: {0}")]
    InvalidTopology(String),
    #[error("Kernel internal error: {0}")]
    KernelFailure(String),
    /// Refused before the work was done because its result would be too large.
    #[error("Resource limit exceeded: {0}")]
    ResourceLimit(String),
}

impl GeometryError {
    pub fn into_splendor_error(self, backend: &str) -> SplendorError {
        match self {
            Self::UnresolvedTopologyDependency(msg) => {
                SplendorError::new(ErrorCode::UnresolvedTopologyDependency, msg)
            }
            Self::InvalidParameter(msg) => SplendorError::invalid_argument(msg),
            Self::UnsupportedOperation {
                backend,
                operation,
                reason,
            } => SplendorError::unsupported(format!(
                "Backend '{backend}' does not support '{operation}': {reason}"
            ))
            .with_details(serde_json::json!({
                "backend": backend,
                "operation": operation,
                "reason": reason,
            })),
            Self::RepresentationMismatch { expected, actual } => SplendorError::invalid_argument(
                format!("Expected '{expected}' geometry handle, received '{actual}'."),
            ),
            Self::BooleanFailed { backend, reason } => {
                SplendorError::kernel_failure(&backend, reason)
            }
            Self::InvalidTopology(msg) => SplendorError::new(ErrorCode::TopologyInvalid, msg),
            Self::KernelFailure(msg) => SplendorError::kernel_failure(backend, msg),
            Self::ResourceLimit(msg) => SplendorError::new(ErrorCode::ResourceLimitExceeded, msg),
        }
    }
}

/// Core geometry backend contract (`Section 5.A`).
pub trait GeometryKernel: Send + Sync {
    fn capabilities(&self) -> KernelCapabilities;

    fn create_primitive(
        &self,
        specification: PrimitiveSpec,
    ) -> Result<GeometryHandle, GeometryError>;

    fn apply_transform(
        &self,
        geometry: &GeometryHandle,
        transform: &Transform3D,
    ) -> Result<GeometryHandle, GeometryError>;

    fn boolean_operation(
        &self,
        operation: BooleanOperation,
        lhs: &GeometryHandle,
        rhs: &GeometryHandle,
        tolerance_mm: f64,
    ) -> Result<GeometryHandle, GeometryError>;

    fn inspect(&self, geometry: &GeometryHandle) -> Result<GeometryInspection, GeometryError>;

    fn tessellate(
        &self,
        geometry: &GeometryHandle,
        options: TessellationOptions,
    ) -> Result<MeshData, GeometryError>;
}
