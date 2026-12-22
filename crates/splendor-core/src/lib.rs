//! Core domain identifiers, physical units, coordinate frames, transforms,
//! bounding volumes, canonical error codes, and capability metadata for Splendor.

#[cfg(not(target_os = "linux"))]
compile_error!("This vendored experimental snapshot supports Linux only; restore upstream target dependencies before porting.");

use std::fmt;

use chrono::{DateTime, Utc};
use glam::{DMat4, DQuat, DVec3};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;
use uuid::Uuid;

/// Splendor runtime semantic version.
pub const SPLENDOR_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Canonical tool protocol version.
pub const PROTOCOL_VERSION: &str = "1.0";

/// Canonical scene format schema version.
pub const SCENE_SCHEMA_VERSION: &str = "1.0.0";

/// Canonical review manifest version.
pub const MANIFEST_VERSION: &str = "1.0.0";

/// Largest accepted magnitude for any input length, translation or scale, in scene units.
/// Areas and volumes computed within this bound stay finite and serializable.
pub const MAX_COORDINATE: f64 = 1.0e9;

/// Generate a prefixed unique identifier (e.g. `scene_...`, `op_...`, `job_...`).
pub fn new_id(prefix: &str) -> String {
    let raw = Uuid::new_v4().simple().to_string();
    format!("{prefix}_{}", &raw[..16])
}

/// Compute lowercase hex SHA-256 digest of arbitrary bytes.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut out = String::with_capacity(64);
    for b in digest {
        use fmt::Write as _;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Physical length unit with exact millimeter conversion factors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum LengthUnit {
    #[default]
    Mm,
    Cm,
    M,
    In,
    Ft,
}

impl LengthUnit {
    /// Conversion factor to millimeters (`1 unit = factor mm`).
    pub fn to_mm_factor(self) -> f64 {
        match self {
            Self::Mm => 1.0,
            Self::Cm => 10.0,
            Self::M => 1_000.0,
            Self::In => 25.4,
            Self::Ft => 304.8,
        }
    }

    /// Convert a scalar value from `self` into `target` length units.
    pub fn convert_to(self, value: f64, target: Self) -> f64 {
        if self == target {
            return value;
        }
        value * (self.to_mm_factor() / target.to_mm_factor())
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mm => "mm",
            Self::Cm => "cm",
            Self::M => "m",
            Self::In => "in",
            Self::Ft => "ft",
        }
    }

    pub fn parse_str(s: &str) -> Result<Self, SplendorError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "mm" | "millimeter" | "millimeters" => Ok(Self::Mm),
            "cm" | "centimeter" | "centimeters" => Ok(Self::Cm),
            "m" | "meter" | "meters" => Ok(Self::M),
            "in" | "inch" | "inches" => Ok(Self::In),
            "ft" | "foot" | "feet" => Ok(Self::Ft),
            other => Err(SplendorError::invalid_argument(format!(
                "Unsupported length unit '{other}'. Supported units: mm, cm, m, in, ft."
            ))),
        }
    }
}

impl fmt::Display for LengthUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Physical angle unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum AngleUnit {
    #[default]
    Deg,
    Rad,
}

impl AngleUnit {
    pub fn to_radians(self, value: f64) -> f64 {
        match self {
            Self::Deg => value.to_radians(),
            Self::Rad => value,
        }
    }

    pub fn to_degrees(self, value: f64) -> f64 {
        match self {
            Self::Deg => value,
            Self::Rad => value.to_degrees(),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deg => "deg",
            Self::Rad => "rad",
        }
    }
}

/// Physical mass unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum MassUnit {
    G,
    #[default]
    Kg,
}

impl MassUnit {
    pub fn to_kg(self, value: f64) -> f64 {
        match self {
            Self::G => value * 1e-3,
            Self::Kg => value,
        }
    }
}

/// Physical time unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum TimeUnit {
    Ms,
    #[default]
    S,
}

/// Declared unit system for a scene or review manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct UnitSystem {
    pub length: LengthUnit,
    pub angle: AngleUnit,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<MassUnit>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<TimeUnit>,
}

impl Default for UnitSystem {
    fn default() -> Self {
        Self {
            length: LengthUnit::Mm,
            angle: AngleUnit::Deg,
            mass: Some(MassUnit::Kg),
            time: Some(TimeUnit::S),
        }
    }
}

/// Coordinate handedness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "lowercase")]
pub enum Handedness {
    #[default]
    Right,
    Left,
}

/// Signed cardinal axis direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
pub enum AxisDirection {
    #[serde(rename = "+X")]
    PosX,
    #[serde(rename = "-X")]
    NegX,
    #[serde(rename = "+Y")]
    PosY,
    #[serde(rename = "-Y")]
    NegY,
    #[default]
    #[serde(rename = "+Z")]
    PosZ,
    #[serde(rename = "-Z")]
    NegZ,
}

impl AxisDirection {
    pub fn unit_vector(self) -> [f64; 3] {
        match self {
            Self::PosX => [1.0, 0.0, 0.0],
            Self::NegX => [-1.0, 0.0, 0.0],
            Self::PosY => [0.0, 1.0, 0.0],
            Self::NegY => [0.0, -1.0, 0.0],
            Self::PosZ => [0.0, 0.0, 1.0],
            Self::NegZ => [0.0, 0.0, -1.0],
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::PosX => "+X",
            Self::NegX => "-X",
            Self::PosY => "+Y",
            Self::NegY => "-Y",
            Self::PosZ => "+Z",
            Self::NegZ => "-Z",
        }
    }
}

/// World coordinate frame convention. Defaults to right-handed `+Z` up, `-Y` forward (`docs/SCENE_FORMAT.md`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct CoordinateConvention {
    pub handedness: Handedness,
    pub up_axis: AxisDirection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub forward_axis: Option<String>,
}

impl Default for CoordinateConvention {
    fn default() -> Self {
        Self {
            handedness: Handedness::Right,
            up_axis: AxisDirection::PosZ,
            forward_axis: Some("-Y".to_string()),
        }
    }
}

/// Dimensional scalar value with explicit length unit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QuantityLength {
    pub value: f64,
    #[serde(default)]
    pub unit: LengthUnit,
}

impl QuantityLength {
    pub fn mm(value: f64) -> Self {
        Self {
            value,
            unit: LengthUnit::Mm,
        }
    }

    pub fn in_unit(self, target: LengthUnit) -> f64 {
        self.unit.convert_to(self.value, target)
    }
}

/// Dimensional 3D vector with explicit length unit.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QuantityVec3 {
    pub value: [f64; 3],
    #[serde(default)]
    pub unit: LengthUnit,
}

impl QuantityVec3 {
    pub fn mm(x: f64, y: f64, z: f64) -> Self {
        Self {
            value: [x, y, z],
            unit: LengthUnit::Mm,
        }
    }

    pub fn in_unit(self, target: LengthUnit) -> [f64; 3] {
        [
            self.unit.convert_to(self.value[0], target),
            self.unit.convert_to(self.value[1], target),
            self.unit.convert_to(self.value[2], target),
        ]
    }
}

/// 3D rigid/affine transform with translation, quaternion `[x, y, z, w]`, and dimensionless scale.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Transform3D {
    #[serde(default)]
    pub translation: [f64; 3],
    /// Quaternion in `[x, y, z, w]` order (`docs/SCENE_FORMAT.md`).
    #[serde(default = "default_identity_quat")]
    pub rotation: [f64; 4],
    #[serde(default = "default_unit_scale")]
    pub scale: [f64; 3],
}

fn default_identity_quat() -> [f64; 4] {
    [0.0, 0.0, 0.0, 1.0]
}

fn default_unit_scale() -> [f64; 3] {
    [1.0, 1.0, 1.0]
}

impl Default for Transform3D {
    fn default() -> Self {
        Self::identity()
    }
}

impl Transform3D {
    pub fn identity() -> Self {
        Self {
            translation: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }
    }

    pub fn from_translation(x: f64, y: f64, z: f64) -> Self {
        Self {
            translation: [x, y, z],
            ..Self::identity()
        }
    }

    pub fn from_euler_deg(translation: [f64; 3], euler_xyz_deg: [f64; 3], scale: [f64; 3]) -> Self {
        let q = DQuat::from_euler(
            glam::EulerRot::XYZ,
            euler_xyz_deg[0].to_radians(),
            euler_xyz_deg[1].to_radians(),
            euler_xyz_deg[2].to_radians(),
        )
        .normalize();
        Self {
            translation,
            rotation: [q.x, q.y, q.z, q.w],
            scale,
        }
    }

    pub fn validate(&self) -> Result<(), SplendorError> {
        if !self.translation.iter().all(|v| v.is_finite())
            || !self.rotation.iter().all(|v| v.is_finite())
            || !self.scale.iter().all(|v| v.is_finite())
        {
            return Err(SplendorError::invalid_argument(
                "Transform contains non-finite floating point numbers.",
            ));
        }
        let q_len_sq = self.rotation.iter().map(|v| v * v).sum::<f64>();
        if !(1e-12..=1e12).contains(&q_len_sq) {
            return Err(SplendorError::invalid_argument(
                "Transform quaternion norm must be finite and nonzero.",
            ));
        }
        if self.scale.iter().any(|&s| s.abs() < 1e-9) {
            return Err(SplendorError::invalid_argument(
                "Transform scale components must be non-zero.",
            ));
        }
        if self
            .translation
            .iter()
            .chain(&self.scale)
            .any(|v| v.abs() > MAX_COORDINATE)
        {
            return Err(SplendorError::invalid_argument(format!(
                "Transform translation and scale magnitudes must not exceed {MAX_COORDINATE:e}."
            )));
        }
        Ok(())
    }

    /// `self` expressed in the coordinates of `frame`, so that `frame.compose(&result)`
    /// reproduces `self`. `None` when that needs shear, which this representation cannot hold.
    pub fn relative_to(&self, frame: &Self) -> Option<Self> {
        if *frame == Self::identity() {
            return Some(*self);
        }
        let target = frame.to_matrix().inverse() * self.to_matrix();
        let relative = Self::from_matrix(target);
        let scale = target
            .to_cols_array()
            .iter()
            .fold(1.0_f64, |m, v| m.max(v.abs()));
        relative
            .to_matrix()
            .abs_diff_eq(target, 1e-9 * scale)
            .then_some(relative)
    }

    /// Column-major 4x4 homogeneous matrix (`T * R * S`).
    pub fn to_matrix(&self) -> DMat4 {
        let t = DVec3::from_array(self.translation);
        let q = DQuat::from_xyzw(
            self.rotation[0],
            self.rotation[1],
            self.rotation[2],
            self.rotation[3],
        )
        .normalize();
        let s = DVec3::from_array(self.scale);
        DMat4::from_scale_rotation_translation(s, q, t)
    }

    /// Compose `self * child` (parent applied after child).
    pub fn compose(&self, child: &Self) -> Self {
        let m = self.to_matrix() * child.to_matrix();
        Self::from_matrix(m)
    }

    pub fn from_matrix(m: DMat4) -> Self {
        let (scale, rot, trans) = m.to_scale_rotation_translation();
        let rot = rot.normalize();
        Self {
            translation: trans.to_array(),
            rotation: [rot.x, rot.y, rot.z, rot.w],
            scale: scale.to_array(),
        }
    }

    pub fn transform_point(&self, p: [f64; 3]) -> [f64; 3] {
        self.to_matrix()
            .transform_point3(DVec3::from_array(p))
            .to_array()
    }

    pub fn transform_vector(&self, v: [f64; 3]) -> [f64; 3] {
        self.to_matrix()
            .transform_vector3(DVec3::from_array(v))
            .to_array()
    }
}

/// Axis-aligned 3D bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct BoundingBox3D {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl BoundingBox3D {
    pub fn new(min: [f64; 3], max: [f64; 3]) -> Self {
        Self {
            min: [min[0].min(max[0]), min[1].min(max[1]), min[2].min(max[2])],
            max: [min[0].max(max[0]), min[1].max(max[1]), min[2].max(max[2])],
        }
    }

    pub fn from_points(points: &[[f64; 3]]) -> Option<Self> {
        let first = points.first()?;
        let mut min = *first;
        let mut max = *first;
        for p in &points[1..] {
            for i in 0..3 {
                min[i] = min[i].min(p[i]);
                max[i] = max[i].max(p[i]);
            }
        }
        Some(Self { min, max })
    }

    pub fn dimensions(&self) -> [f64; 3] {
        [
            (self.max[0] - self.min[0]).max(0.0),
            (self.max[1] - self.min[1]).max(0.0),
            (self.max[2] - self.min[2]).max(0.0),
        ]
    }

    pub fn center(&self) -> [f64; 3] {
        [
            0.5 * (self.min[0] + self.max[0]),
            0.5 * (self.min[1] + self.max[1]),
            0.5 * (self.min[2] + self.max[2]),
        ]
    }

    pub fn volume(&self) -> f64 {
        let d = self.dimensions();
        d[0] * d[1] * d[2]
    }

    pub fn corners(&self) -> [[f64; 3]; 8] {
        [
            [self.min[0], self.min[1], self.min[2]],
            [self.max[0], self.min[1], self.min[2]],
            [self.min[0], self.max[1], self.min[2]],
            [self.max[0], self.max[1], self.min[2]],
            [self.min[0], self.min[1], self.max[2]],
            [self.max[0], self.min[1], self.max[2]],
            [self.min[0], self.max[1], self.max[2]],
            [self.max[0], self.max[1], self.max[2]],
        ]
    }

    pub fn transformed(&self, transform: &Transform3D) -> Self {
        let pts: Vec<[f64; 3]> = self
            .corners()
            .into_iter()
            .map(|c| transform.transform_point(c))
            .collect();
        Self::from_points(&pts).unwrap_or(*self)
    }

    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: [
                self.min[0].min(other.min[0]),
                self.min[1].min(other.min[1]),
                self.min[2].min(other.min[2]),
            ],
            max: [
                self.max[0].max(other.max[0]),
                self.max[1].max(other.max[1]),
                self.max[2].max(other.max[2]),
            ],
        }
    }

    pub fn intersects(&self, other: &Self, tolerance: f64) -> bool {
        (0..3).all(|i| {
            self.min[i] <= other.max[i] + tolerance && self.max[i] + tolerance >= other.min[i]
        })
    }

    /// Minimum Euclidean distance between two AABBs (`0.0` if overlapping or touching).
    pub fn distance_to(&self, other: &Self) -> f64 {
        let mut sq = 0.0;
        for i in 0..3 {
            let d = if self.max[i] < other.min[i] {
                other.min[i] - self.max[i]
            } else if other.max[i] < self.min[i] {
                self.min[i] - other.max[i]
            } else {
                0.0
            };
            sq += d * d;
        }
        sq.sqrt()
    }

    /// Penetration depth along each axis if overlapping (`> 0` on all 3 axes means volumetric overlap).
    pub fn overlap_extents(&self, other: &Self) -> Option<[f64; 3]> {
        let ox = self.max[0].min(other.max[0]) - self.min[0].max(other.min[0]);
        let oy = self.max[1].min(other.max[1]) - self.min[1].max(other.min[1]);
        let oz = self.max[2].min(other.max[2]) - self.min[2].max(other.min[2]);
        if ox > 0.0 && oy > 0.0 && oz > 0.0 {
            Some([ox, oy, oz])
        } else {
            None
        }
    }
}

/// Geometry representation family (`docs/ARCHITECTURE.md` & `docs/SCENE_FORMAT.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RepresentationFamily {
    Brep,
    Mesh,
    Sdf,
}

impl RepresentationFamily {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Brep => "brep",
            Self::Mesh => "mesh",
            Self::Sdf => "sdf",
        }
    }
}

/// Stable error codes mandated by `docs/AI_PROTOCOL.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    InvalidTopologyReference,
    StaleTopologyReference,
    TopologyAmbiguous,
    TopologyNoMatch,
    UnresolvedTopologyDependency,
    InvalidArgument,
    UnsupportedCapability,
    SceneVersionConflict,
    SceneNotFound,
    BranchNotFound,
    EntityNotFound,
    LockConflict,
    GeometryKernelFailure,
    TopologyInvalid,
    ResourceLimitExceeded,
    JobTimeout,
    JobCancelled,
    SandboxViolation,
    IdempotencyKeyReused,
    StorageError,
    StorageCorruption,
    InvalidGeometry,
    ExportValidationFailed,
    Unauthorized,
    PathTraversalDenied,
    InternalError,
}

impl ErrorCode {
    pub fn is_retryable(self) -> bool {
        matches!(
            self,
            Self::SceneVersionConflict | Self::LockConflict | Self::JobTimeout
        )
    }

    /// What a caller can do about this error.
    pub fn recovery_hint(self) -> Option<&'static str> {
        Some(match self {
            Self::InvalidArgument => {
                "Correct the reported fields; MCP tool discovery lists each tool's schema."
            }
            Self::UnsupportedCapability => {
                "Call system.capabilities for supported tools, kernels and formats."
            }
            Self::SceneVersionConflict => {
                "Re-read the scene (scene.inspect), then resend against its current version ID."
            }
            Self::SceneNotFound => "List scenes with scene.list, or create one with scene.create.",
            Self::BranchNotFound => "Use an existing branch_id; the default is 'main'.",
            Self::EntityNotFound => "Inspect the scene or list records to obtain current IDs.",
            Self::LockConflict => "The store is busy; retry shortly with the same request_id.",
            Self::IdempotencyKeyReused => "Use a new request_id for a different request.",
            Self::ResourceLimitExceeded => {
                "Reduce input size or complexity; system.capabilities reports the limits."
            }
            Self::JobTimeout => "Reduce the workload or raise timeout_ms within the limits.",
            Self::StorageCorruption => {
                "Run 'splendor-cli storage verify' and restore from a backup."
            }
            Self::InvalidGeometry => "Use finite dimensions within the documented limits.",
            Self::ExportValidationFailed => {
                "Check that the scene has visible geometry; see details.diagnostics."
            }
            _ => return None,
        })
    }
}

/// Structured, machine-readable Splendor error (`docs/AI_PROTOCOL.md`).
#[derive(Debug, Clone, Error, Serialize, Deserialize, JsonSchema)]
#[error("[{code:?}] {message}")]
pub struct SplendorError {
    pub code: ErrorCode,
    pub message: String,
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_hint: Option<String>,
}

impl SplendorError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            retryable: code.is_retryable(),
            details: None,
            recovery_hint: code.recovery_hint().map(str::to_owned),
        }
    }

    /// An `INVALID_ARGUMENT` with machine-readable `details.field_errors`.
    pub fn invalid_fields(tool: &str, errors: Vec<(String, String)>) -> Self {
        let summary = errors
            .iter()
            .map(|(field, message)| format!("{field}: {message}"))
            .collect::<Vec<_>>()
            .join("; ");
        let errors: Vec<_> = errors
            .into_iter()
            .map(|(field, message)| serde_json::json!({ "field": field, "message": message }))
            .collect();
        Self::invalid_argument(format!("Invalid arguments for {tool}: {summary}"))
            .with_details(serde_json::json!({ "field_errors": errors }))
    }

    pub fn with_details(mut self, details: serde_json::Value) -> Self {
        self.details = Some(details);
        self
    }

    pub fn invalid_argument(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::InvalidArgument, msg)
    }

    pub fn unsupported(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::UnsupportedCapability, msg)
    }

    pub fn version_conflict(expected: &str, actual: &str, branch_id: &str) -> Self {
        Self::new(
            ErrorCode::SceneVersionConflict,
            format!(
                "Scene version conflict on branch '{branch_id}': expected '{expected}', actual head is '{actual}'."
            ),
        )
        .with_details(serde_json::json!({
            "branch_id": branch_id,
            "expected": expected,
            "actual": actual,
        }))
    }

    pub fn idempotency_reused(request_id: &str) -> Self {
        Self::new(
            ErrorCode::IdempotencyKeyReused,
            format!(
                "Request ID '{request_id}' was already used with a different operation payload."
            ),
        )
        .with_details(serde_json::json!({ "request_id": request_id }))
    }

    pub fn entity_not_found(entity_id: &str) -> Self {
        Self::new(
            ErrorCode::EntityNotFound,
            format!("Entity '{entity_id}' does not exist in the target scene version."),
        )
        .with_details(serde_json::json!({ "entity_id": entity_id }))
    }

    pub fn kernel_failure(backend: &str, msg: impl Into<String>) -> Self {
        let m = msg.into();
        Self::new(ErrorCode::GeometryKernelFailure, m.clone())
            .with_details(serde_json::json!({ "backend": backend, "reason": m }))
    }

    pub fn storage(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::StorageError, msg)
    }

    pub fn internal(msg: impl Into<String>) -> Self {
        Self::new(ErrorCode::InternalError, msg)
    }
}

/// Audit provenance entry attached to entities, geometry resources, and exports (`docs/SCENE_FORMAT.md`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ProvenanceRecord {
    pub record_id: String,
    pub timestamp: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub request_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub requirement_id: Option<String>,
    pub backend: String,
    pub backend_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    #[serde(default)]
    pub conversion_lossy: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub assumptions: Vec<String>,
    pub summary: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unit_conversions_are_exact() {
        assert!((LengthUnit::Cm.convert_to(12.5, LengthUnit::Mm) - 125.0).abs() < 1e-12);
        assert!((LengthUnit::In.convert_to(1.0, LengthUnit::Mm) - 25.4).abs() < 1e-12);
        assert!((LengthUnit::M.convert_to(0.05, LengthUnit::Mm) - 50.0).abs() < 1e-12);
        assert!((LengthUnit::Mm.convert_to(254.0, LengthUnit::In) - 10.0).abs() < 1e-12);
    }

    #[test]
    fn transform_composition_and_bounds_work() {
        let parent = Transform3D::from_translation(10.0, 20.0, 30.0);
        let child = Transform3D::from_euler_deg([5.0, 0.0, 0.0], [0.0, 0.0, 90.0], [1.0, 1.0, 1.0]);
        let world = parent.compose(&child);
        let p = world.transform_point([2.0, 0.0, 0.0]);
        // Child rotates (2,0,0) by +90 deg around Z -> (0,2,0), translates + (5,0,0) -> (5,2,0), parent adds (10,20,30) -> (15,22,30)
        assert!((p[0] - 15.0).abs() < 1e-9);
        assert!((p[1] - 22.0).abs() < 1e-9);
        assert!((p[2] - 30.0).abs() < 1e-9);

        let b1 = BoundingBox3D::new([0.0, 0.0, 0.0], [10.0, 10.0, 10.0]);
        let b2 = BoundingBox3D::new([13.0, 0.0, 0.0], [20.0, 10.0, 10.0]);
        assert!((b1.distance_to(&b2) - 3.0).abs() < 1e-9);
        assert!(b1.overlap_extents(&b2).is_none());
    }
}
