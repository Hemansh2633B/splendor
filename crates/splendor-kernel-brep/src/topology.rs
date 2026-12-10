//! Resource-bound identities. Semantic matches are evidence, never identity maps.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::{ErrorCode, SplendorError};
use splendor_kernel::GeometryHandle;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TopologyKind {
    Vertex,
    Edge,
    Face,
    Shell,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TopologyReference {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    pub scene_id: String,
    pub entity_id: String,
    pub resource_id: String,
    pub content_hash: String,
    pub backend: String,
    pub backend_version: String,
    #[schemars(range(min = 1, max = 1))]
    pub topology_schema_version: u32,
    pub kind: TopologyKind,
    pub topology_id: String,
    pub originating_feature_id: Option<String>,
    pub resolved_scene_version: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TopologyScope {
    pub scene_id: String,
    pub entity_id: String,
    pub scene_version: String,
}
impl TopologyScope {
    pub fn reference(
        &self,
        h: &GeometryHandle,
        kind: TopologyKind,
        id: String,
    ) -> TopologyReference {
        TopologyReference {
            schema_version: 1,
            scene_id: self.scene_id.clone(),
            entity_id: self.entity_id.clone(),
            resource_id: h.resource_id.clone(),
            content_hash: h.content_hash.clone(),
            backend: h.backend_name.clone(),
            backend_version: h.backend_version.clone(),
            topology_schema_version: 1,
            kind,
            topology_id: id,
            originating_feature_id: None,
            resolved_scene_version: self.scene_version.clone(),
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TopologyOutcome {
    Valid,
    Preserved,
    Stale,
    Deleted,
    Split,
    Merged,
    Unknown,
    Invalid,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NumericRange {
    pub min: f64,
    pub max: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BoxRange {
    pub min: [f64; 3],
    pub max: [f64; 3],
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DirectionPredicate {
    pub direction: [f64; 3],
    pub angular_tolerance_rad: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DistancePredicate {
    pub point_mm: [f64; 3],
    pub range_mm: NumericRange,
}
/// All populated predicates are ANDed. Unknown fields fail deserialization.
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TopologySelector {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    pub kind: TopologyKind,
    pub units: String,
    #[schemars(range(min = 0.01, max = 1.0))]
    pub distance_tolerance_mm: f64,
    #[schemars(range(min = 0.0))]
    pub area_tolerance_mm2: f64,
    #[serde(default)]
    pub require_unique: bool,
    pub geometry_type: Option<String>,
    pub normal: Option<DirectionPredicate>,
    pub direction: Option<DirectionPredicate>,
    pub plane_offset_mm: Option<NumericRange>,
    pub area_mm2: Option<NumericRange>,
    pub length_mm: Option<NumericRange>,
    pub position_mm: Option<BoxRange>,
    pub bounds_mm: Option<BoxRange>,
    pub distance_from: Option<DistancePredicate>,
    /// All listed scoped IDs must be adjacent in the current resource.
    #[serde(default)]
    pub adjacent_ids: Vec<String>,
    pub adjacent_face_surface_type: Option<String>,
    /// Reserved typed predicate: currently explicitly unsupported.
    pub convexity: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TopologyDescriptor {
    pub reference: TopologyReference,
    pub geometry_type: String,
    pub units: String,
    pub coordinate_frame: String,
    pub position_mm: Option<[f64; 3]>,
    pub bounds_mm: Option<BoxRange>,
    pub normal: Option<[f64; 3]>,
    pub direction: Option<[f64; 3]>,
    pub plane_offset_mm: Option<f64>,
    pub area_mm2: Option<f64>,
    pub length_mm: Option<f64>,
    pub adjacent_ids: Vec<String>,
    pub adjacent_face_surface_types: Vec<String>,
    pub measurement_method: String,
    pub matched_predicates: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TopologySelection {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    pub scope: TopologyScope,
    pub candidates: Vec<TopologyDescriptor>,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MappingMethod {
    KernelHistory,
    ProvenIdentity,
    SemanticReresolution,
    Unknown,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LineageRelation {
    Preserved,
    Split,
    Merged,
    Deleted,
    Unknown,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TopologyLineage {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    pub operation_id: String,
    pub source: TopologyReference,
    pub destination_resource_id: String,
    pub results: Vec<TopologyReference>,
    pub relation: LineageRelation,
    pub method: MappingMethod,
    pub backend: String,
    pub backend_version: String,
    pub confidence: String,
    pub evidence: Vec<String>,
    pub explanation: String,
}
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct TopologyResolution {
    #[schemars(range(min = 1, max = 1))]
    pub schema_version: u32,
    pub outcome: TopologyOutcome,
    pub original: TopologyReference,
    pub current: Option<TopologyReference>,
    pub lineage: TopologyLineage,
    pub semantic_candidates: Option<TopologySelection>,
}
pub(crate) fn invalid(message: impl Into<String>) -> SplendorError {
    SplendorError::new(ErrorCode::InvalidTopologyReference, message)
}
