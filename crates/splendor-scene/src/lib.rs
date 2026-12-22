//! Canonical semantic scene graph, hierarchical assemblies, materials, connectors,
//! constraints, parametric feature history, scene DAG diffs/merges, and multi-agent locks
//! (`docs/SCENE_FORMAT.md`, `docs/ARCHITECTURE.md`).

use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use indexmap::IndexMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::{
    new_id, BoundingBox3D, CoordinateConvention, ErrorCode, ProvenanceRecord, RepresentationFamily,
    SplendorError, Transform3D, UnitSystem, SCENE_SCHEMA_VERSION,
};

/// Semantic category of an entity in the scene graph (`docs/SCENE_FORMAT.md` §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    #[default]
    Part,
    Assembly,
    Feature,
    Mesh,
    Surface,
    Connector,
    Light,
    Camera,
    Rig,
    Joint,
}

/// Entity-level validation status summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, Default)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntityValidationState {
    #[default]
    NotRun,
    Pass,
    Warn,
    Fail,
}

/// Reference from a semantic entity to a stored geometry resource (`docs/SCENE_FORMAT.md` §3, §5).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GeometryRef {
    pub resource_id: String,
    pub content_hash: String,
    pub representation: RepresentationFamily,
    pub backend: String,
    pub backend_version: String,
    pub authoritative: bool,
    #[serde(default)]
    pub conversion_lossy: bool,
}

/// Named 6-DoF coordinate frame / socket / mate connector (`docs/SCENE_FORMAT.md` §4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConnectorFrame {
    pub connector_id: String,
    pub name: String,
    pub local_transform: Transform3D,
    /// Intended role: `mounting`, `mate`, `joint`, `measurement`, `port`, etc.
    pub role: String,
}

/// Parametric feature history node enabling non-destructive parameter updates (`Section 6`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct FeatureHistoryNode {
    pub feature_id: String,
    pub operation_type: String,
    pub operation_id: String,
    #[serde(default)]
    pub input_entity_ids: Vec<String>,
    #[serde(default)]
    pub input_resource_ids: Vec<String>,
    pub parameters: serde_json::Value,
    pub backend: String,
    pub backend_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output_resource_id: Option<String>,
    #[serde(default)]
    pub valid: bool,
}

/// Relational or dimensional constraint between entities/connectors (`docs/SCENE_FORMAT.md` §6).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SceneConstraint {
    pub constraint_id: String,
    pub kind: ConstraintKind,
    pub target_entity_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference_entity_id: Option<String>,
    pub parameters: serde_json::Value,
    pub satisfied: bool,
    pub residual: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ConstraintKind {
    Coincident,
    Concentric,
    Parallel,
    Perpendicular,
    Symmetric,
    FixedDistance,
    FlushAlign,
    PlaceOnTop,
    CenterInside,
    MountAgainst,
}

/// Physically based material definition (`docs/SCENE_FORMAT.md` §7).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MaterialDef {
    pub id: String,
    pub name: String,
    /// Linear sRGB RGBA `[r, g, b, a]` in `0.0..=1.0`.
    pub base_color: [f64; 4],
    pub metallic: f64,
    pub roughness: f64,
    #[serde(default)]
    pub emissive: [f64; 3],
    #[serde(default = "default_alpha_opaque")]
    pub alpha_mode: String,
    /// Optional physical density in `kg/m^3` for mass/inertia calculation (`docs/QA_AND_EXPORT.md` §3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density_kg_m3: Option<f64>,
}

fn default_alpha_opaque() -> String {
    "OPAQUE".to_string()
}

impl MaterialDef {
    pub fn default_neutral() -> Self {
        Self {
            id: "mat_default_aluminum".to_string(),
            name: "Anodized Aluminum".to_string(),
            base_color: [0.74, 0.77, 0.81, 1.0],
            metallic: 0.65,
            roughness: 0.35,
            emissive: [0.0, 0.0, 0.0],
            alpha_mode: "OPAQUE".to_string(),
            density_kg_m3: Some(2_700.0),
        }
    }

    pub fn preset(preset_name: &str, id: Option<String>) -> Self {
        let key = preset_name.trim().to_ascii_lowercase();
        let mat_id = id.unwrap_or_else(|| format!("mat_{}", key.replace(' ', "_")));
        match key.as_str() {
            "steel" | "stainless_steel" => Self {
                id: mat_id,
                name: "Stainless Steel".to_string(),
                base_color: [0.68, 0.70, 0.72, 1.0],
                metallic: 0.85,
                roughness: 0.28,
                emissive: [0.0, 0.0, 0.0],
                alpha_mode: "OPAQUE".to_string(),
                density_kg_m3: Some(7_850.0),
            },
            "abs" | "plastic_dark" | "polycarbonate_dark" => Self {
                id: mat_id,
                name: "ABS Matte Charcoal".to_string(),
                base_color: [0.18, 0.21, 0.25, 1.0],
                metallic: 0.05,
                roughness: 0.58,
                emissive: [0.0, 0.0, 0.0],
                alpha_mode: "OPAQUE".to_string(),
                density_kg_m3: Some(1_050.0),
            },
            "acrylic" | "glass" | "polycarbonate_clear" => Self {
                id: mat_id,
                name: "Clear Polycarbonate".to_string(),
                base_color: [0.78, 0.88, 0.96, 0.55],
                metallic: 0.0,
                roughness: 0.12,
                emissive: [0.0, 0.0, 0.0],
                alpha_mode: "BLEND".to_string(),
                density_kg_m3: Some(1_200.0),
            },
            "brass" | "copper" => Self {
                id: mat_id,
                name: "Machined Brass".to_string(),
                base_color: [0.85, 0.68, 0.32, 1.0],
                metallic: 0.90,
                roughness: 0.25,
                emissive: [0.0, 0.0, 0.0],
                alpha_mode: "OPAQUE".to_string(),
                density_kg_m3: Some(8_500.0),
            },
            _ => Self {
                id: mat_id,
                name: preset_name.to_string(),
                ..Self::default_neutral()
            },
        }
    }
}

/// Authoritative semantic entity in the scene graph (`Section 6`, `docs/SCENE_FORMAT.md` §3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SceneEntity {
    pub id: String,
    pub name: String,
    pub kind: EntityKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub child_ids: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    pub local_transform: Transform3D,
    /// Cached local-space bounding box of authoritative geometry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_bounds: Option<BoundingBox3D>,
    #[serde(default)]
    pub geometry_refs: Vec<GeometryRef>,
    #[serde(default)]
    pub material_refs: Vec<String>,
    #[serde(default)]
    pub feature_history: Vec<FeatureHistoryNode>,
    #[serde(default)]
    pub connectors: Vec<ConnectorFrame>,
    #[serde(default)]
    pub provenance_refs: Vec<String>,
    #[serde(default)]
    pub validation_state: EntityValidationState,
    #[serde(default = "default_visible")]
    pub visible: bool,
    #[serde(default)]
    pub metadata: BTreeMap<String, serde_json::Value>,
}

fn default_visible() -> bool {
    true
}

impl SceneEntity {
    pub fn authoritative_geometry(&self) -> Option<&GeometryRef> {
        self.geometry_refs
            .iter()
            .find(|g| g.authoritative)
            .or_else(|| self.geometry_refs.first())
    }
}

/// Canonical immutable scene document (`docs/SCENE_FORMAT.md` §2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SceneDocument {
    pub schema_version: String,
    pub scene_id: String,
    pub name: String,
    pub version_id: String,
    #[serde(default)]
    pub parent_version_ids: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub units: UnitSystem,
    pub coordinates: CoordinateConvention,
    /// Deterministic insertion-ordered map of `entity_id -> SceneEntity`.
    pub entities: IndexMap<String, SceneEntity>,
    /// Deterministic map of `material_id -> MaterialDef`.
    pub materials: IndexMap<String, MaterialDef>,
    #[serde(default)]
    pub constraints: Vec<SceneConstraint>,
    #[serde(default)]
    pub provenance: Vec<ProvenanceRecord>,
    #[serde(default)]
    pub validation_report_ids: Vec<String>,
}

impl SceneDocument {
    pub fn new_empty(
        scene_id: impl Into<String>,
        name: impl Into<String>,
        units: UnitSystem,
        coordinates: CoordinateConvention,
    ) -> Self {
        let mut materials = IndexMap::new();
        let def_mat = MaterialDef::default_neutral();
        materials.insert(def_mat.id.clone(), def_mat);
        Self {
            schema_version: SCENE_SCHEMA_VERSION.to_string(),
            scene_id: scene_id.into(),
            name: name.into(),
            version_id: "scene_v00001".to_string(),
            parent_version_ids: Vec::new(),
            created_at: Utc::now(),
            units,
            coordinates,
            entities: IndexMap::new(),
            materials,
            constraints: Vec::new(),
            provenance: Vec::new(),
            validation_report_ids: Vec::new(),
        }
    }

    /// Resolve world-space transform for `entity_id` by walking `parent_id` chain with cycle guard.
    pub fn world_transform(&self, entity_id: &str) -> Result<Transform3D, SplendorError> {
        let mut chain = Vec::new();
        let mut cur = Some(entity_id);
        let mut visited = BTreeSet::new();
        while let Some(id) = cur {
            if !visited.insert(id) {
                return Err(SplendorError::internal(format!(
                    "Cycle detected in scene hierarchy at entity '{id}'."
                )));
            }
            let ent = self
                .entities
                .get(id)
                .ok_or_else(|| SplendorError::entity_not_found(id))?;
            chain.push(ent.local_transform);
            cur = ent.parent_id.as_deref();
        }
        // Start from the root's own transform: composing with identity would round-trip it
        // through a matrix and perturb exact values such as unit scale.
        let mut chain = chain.into_iter().rev();
        let root = chain.next().unwrap_or_default();
        Ok(chain.fold(root, |world, tf| world.compose(&tf)))
    }

    /// Compute world-space bounding box of an entity (including its child subassembly bounds if it has no direct geometry).
    pub fn world_bounds(&self, entity_id: &str) -> Result<Option<BoundingBox3D>, SplendorError> {
        let ent = self
            .entities
            .get(entity_id)
            .ok_or_else(|| SplendorError::entity_not_found(entity_id))?;
        let world_tf = self.world_transform(entity_id)?;
        let mut acc: Option<BoundingBox3D> = ent.local_bounds.map(|lb| lb.transformed(&world_tf));
        for child_id in &ent.child_ids {
            if let Some(cb) = self.world_bounds(child_id)? {
                acc = Some(match acc {
                    Some(prev) => prev.union(&cb),
                    None => cb,
                });
            }
        }
        Ok(acc)
    }

    /// Overall world-space bounding box of all visible entities in the scene.
    pub fn overall_bounds(&self) -> Option<BoundingBox3D> {
        let mut acc: Option<BoundingBox3D> = None;
        for (id, ent) in &self.entities {
            if !ent.visible {
                continue;
            }
            if let Some(lb) = ent.local_bounds {
                if let Ok(wtf) = self.world_transform(id) {
                    let wb = lb.transformed(&wtf);
                    acc = Some(match acc {
                        Some(prev) => prev.union(&wb),
                        None => wb,
                    });
                }
            }
        }
        acc
    }

    /// Attach or reparent an entity cleanly while checking against hierarchy cycles.
    pub fn set_parent(
        &mut self,
        entity_id: &str,
        new_parent_id: Option<String>,
    ) -> Result<(), SplendorError> {
        if !self.entities.contains_key(entity_id) {
            return Err(SplendorError::entity_not_found(entity_id));
        }
        if let Some(ref pid) = new_parent_id {
            if pid == entity_id {
                return Err(SplendorError::invalid_argument(
                    "Entity cannot be its own parent.",
                ));
            }
            if !self.entities.contains_key(pid) {
                return Err(SplendorError::entity_not_found(pid));
            }
            // Check pid is not a descendant of entity_id
            let mut probe = Some(pid.as_str());
            while let Some(p) = probe {
                if p == entity_id {
                    return Err(SplendorError::invalid_argument(
                        "Cannot reparent entity under its own descendant.",
                    ));
                }
                probe = self.entities.get(p).and_then(|e| e.parent_id.as_deref());
            }
        }

        // Remove from old parent
        if let Some(old_parent) = self
            .entities
            .get(entity_id)
            .and_then(|e| e.parent_id.clone())
        {
            if let Some(pe) = self.entities.get_mut(&old_parent) {
                pe.child_ids.retain(|c| c != entity_id);
            }
        }

        if let Some(ref pid) = new_parent_id {
            if let Some(pe) = self.entities.get_mut(pid) {
                if !pe.child_ids.iter().any(|c| c == entity_id) {
                    pe.child_ids.push(entity_id.to_string());
                }
            }
        }

        if let Some(ent) = self.entities.get_mut(entity_id) {
            ent.parent_id = new_parent_id;
        }
        Ok(())
    }

    /// Token-compressed semantic serialization for LLM context windows (`Feature #7`).
    pub fn serialize_compact(&self, filter_tag: Option<&str>) -> CompactSceneSummary {
        let mut nodes = Vec::new();
        for (id, ent) in &self.entities {
            if let Some(tag) = filter_tag {
                if !ent.tags.iter().any(|t| t == tag) {
                    continue;
                }
            }
            let world_bounds = self.world_bounds(id).ok().flatten();
            nodes.push(CompactEntitySummary {
                id: id.clone(),
                name: ent.name.clone(),
                kind: ent.kind,
                parent_id: ent.parent_id.clone(),
                tags: ent.tags.clone(),
                representation: ent.authoritative_geometry().map(|g| g.representation),
                position: ent.local_transform.translation,
                dimensions: world_bounds.map(|b| b.dimensions()),
                materials: ent.material_refs.clone(),
                validation: ent.validation_state,
            });
        }
        CompactSceneSummary {
            scene_id: self.scene_id.clone(),
            name: self.name.clone(),
            version_id: self.version_id.clone(),
            length_unit: self.units.length.as_str().to_string(),
            up_axis: self.coordinates.up_axis.as_str().to_string(),
            entity_count: nodes.len(),
            overall_bounds: self.overall_bounds(),
            entities: nodes,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CompactSceneSummary {
    pub scene_id: String,
    pub name: String,
    pub version_id: String,
    pub length_unit: String,
    pub up_axis: String,
    pub entity_count: usize,
    pub overall_bounds: Option<BoundingBox3D>,
    pub entities: Vec<CompactEntitySummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct CompactEntitySummary {
    pub id: String,
    pub name: String,
    pub kind: EntityKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub representation: Option<RepresentationFamily>,
    pub position: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub materials: Vec<String>,
    pub validation: EntityValidationState,
}

/// Branch metadata in the Git-inspired 3D scene version DAG (`Section 8`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct BranchInfo {
    pub branch_id: String,
    pub scene_id: String,
    pub head_version_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_version_id: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// Named immutable scene snapshot (`Section 8`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SnapshotRecord {
    pub snapshot_id: String,
    pub scene_id: String,
    pub version_id: String,
    pub label: String,
    pub created_at: DateTime<Utc>,
}

/// Semantic & geometric diff between two scene versions (`Section 8`, `Feature #94`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SceneDiff {
    pub scene_id: String,
    pub from_version: String,
    pub to_version: String,
    pub added_entities: Vec<String>,
    pub removed_entities: Vec<String>,
    pub modified_entities: Vec<EntityDelta>,
    pub added_materials: Vec<String>,
    pub modified_materials: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct EntityDelta {
    pub entity_id: String,
    pub name: String,
    pub transform_changed: bool,
    pub geometry_changed: bool,
    pub materials_changed: bool,
    pub tags_changed: bool,
    #[serde(default)]
    pub visibility_changed: bool,
    pub translation_delta: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub old_dimensions: Option<[f64; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub new_dimensions: Option<[f64; 3]>,
}

/// Compute exact semantic and geometric diff between two `SceneDocument` snapshots.
pub fn diff_scenes(from: &SceneDocument, to: &SceneDocument) -> SceneDiff {
    let mut added_entities = Vec::new();
    let mut removed_entities = Vec::new();
    let mut modified_entities = Vec::new();

    for id in to.entities.keys() {
        if !from.entities.contains_key(id) {
            added_entities.push(id.clone());
        }
    }
    for id in from.entities.keys() {
        if !to.entities.contains_key(id) {
            removed_entities.push(id.clone());
        }
    }
    for (id, to_ent) in &to.entities {
        if let Some(from_ent) = from.entities.get(id) {
            let transform_changed = from_ent.local_transform != to_ent.local_transform
                || from_ent.parent_id != to_ent.parent_id;
            let from_hash = from_ent.authoritative_geometry().map(|g| &g.content_hash);
            let to_hash = to_ent.authoritative_geometry().map(|g| &g.content_hash);
            let geometry_changed = from_hash != to_hash;
            let materials_changed = from_ent.material_refs != to_ent.material_refs;
            let tags_changed = from_ent.tags != to_ent.tags || from_ent.name != to_ent.name;
            let visibility_changed = from_ent.visible != to_ent.visible;

            if transform_changed
                || geometry_changed
                || materials_changed
                || tags_changed
                || visibility_changed
            {
                let translation_delta = [
                    to_ent.local_transform.translation[0] - from_ent.local_transform.translation[0],
                    to_ent.local_transform.translation[1] - from_ent.local_transform.translation[1],
                    to_ent.local_transform.translation[2] - from_ent.local_transform.translation[2],
                ];
                modified_entities.push(EntityDelta {
                    entity_id: id.clone(),
                    name: to_ent.name.clone(),
                    transform_changed,
                    geometry_changed,
                    materials_changed,
                    tags_changed,
                    visibility_changed,
                    translation_delta,
                    old_dimensions: from_ent.local_bounds.map(|b| b.dimensions()),
                    new_dimensions: to_ent.local_bounds.map(|b| b.dimensions()),
                });
            }
        }
    }

    let mut added_materials = Vec::new();
    let mut modified_materials = Vec::new();
    for (mid, m_to) in &to.materials {
        match from.materials.get(mid) {
            None => added_materials.push(mid.clone()),
            Some(m_from) if m_from != m_to => modified_materials.push(mid.clone()),
            _ => {}
        }
    }

    SceneDiff {
        scene_id: to.scene_id.clone(),
        from_version: from.version_id.clone(),
        to_version: to.version_id.clone(),
        added_entities,
        removed_entities,
        modified_entities,
        added_materials,
        modified_materials,
    }
}

/// Structured merge conflict when two branches modify overlapping entities (`Section 8`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MergeConflict {
    pub entity_id: String,
    pub domain: String,
    pub target_branch_version: String,
    pub source_branch_version: String,
    pub description: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MergeOutcome {
    pub merged_document: Option<SceneDocument>,
    pub conflicts: Vec<MergeConflict>,
}

/// Three-way merge of `source` into `target` relative to common ancestor `base`.
/// Never silently discards conflicting edits (`Section 8`).
pub fn three_way_merge(
    base: &SceneDocument,
    target: &SceneDocument,
    source: &SceneDocument,
    next_version_id: String,
) -> MergeOutcome {
    let diff_target = diff_scenes(base, target);
    let diff_source = diff_scenes(base, source);
    let mut conflicts = Vec::new();

    let target_touched: BTreeSet<&str> = diff_target
        .modified_entities
        .iter()
        .map(|d| d.entity_id.as_str())
        .chain(diff_target.removed_entities.iter().map(|s| s.as_str()))
        .chain(diff_target.added_entities.iter().map(|s| s.as_str()))
        .collect();

    for s_id in &diff_source.added_entities {
        if target_touched.contains(s_id.as_str())
            && target.entities.get(s_id) != source.entities.get(s_id)
        {
            conflicts.push(MergeConflict {
                entity_id: s_id.clone(),
                domain: "entity_creation".to_string(),
                target_branch_version: target.version_id.clone(),
                source_branch_version: source.version_id.clone(),
                description: format!(
                    "Both branches independently added entity '{s_id}' with differing definitions."
                ),
            });
        }
    }

    for s_rem in &diff_source.removed_entities {
        if diff_target
            .modified_entities
            .iter()
            .any(|d| &d.entity_id == s_rem)
        {
            conflicts.push(MergeConflict {
                entity_id: s_rem.clone(),
                domain: "delete_modify".to_string(),
                target_branch_version: target.version_id.clone(),
                source_branch_version: source.version_id.clone(),
                description: format!(
                    "Source branch deleted '{s_rem}' while target branch modified it."
                ),
            });
        }
    }

    for s_mod in &diff_source.modified_entities {
        if diff_target.removed_entities.contains(&s_mod.entity_id) {
            conflicts.push(MergeConflict {
                entity_id: s_mod.entity_id.clone(),
                domain: "modify_delete".to_string(),
                target_branch_version: target.version_id.clone(),
                source_branch_version: source.version_id.clone(),
                description: format!(
                    "Source branch modified '{}' while target branch deleted it.",
                    s_mod.entity_id
                ),
            });
        } else if let Some(t_mod) = diff_target
            .modified_entities
            .iter()
            .find(|d| d.entity_id == s_mod.entity_id)
        {
            if (t_mod.geometry_changed && s_mod.geometry_changed)
                || (t_mod.transform_changed && s_mod.transform_changed)
                || (t_mod.materials_changed && s_mod.materials_changed)
            {
                let t_ent = target.entities.get(&s_mod.entity_id);
                let s_ent = source.entities.get(&s_mod.entity_id);
                if t_ent != s_ent {
                    conflicts.push(MergeConflict {
                        entity_id: s_mod.entity_id.clone(),
                        domain: "concurrent_entity_mutation".to_string(),
                        target_branch_version: target.version_id.clone(),
                        source_branch_version: source.version_id.clone(),
                        description: format!(
                            "Overlapping edits on entity '{}' between target ({}) and source ({}).",
                            s_mod.entity_id, target.version_id, source.version_id
                        ),
                    });
                }
            }
        }
    }

    let target_materials: BTreeSet<&String> = diff_target
        .added_materials
        .iter()
        .chain(&diff_target.modified_materials)
        .collect();
    for mid in diff_source
        .added_materials
        .iter()
        .chain(&diff_source.modified_materials)
    {
        if target_materials.contains(mid) && target.materials.get(mid) != source.materials.get(mid)
        {
            conflicts.push(MergeConflict {
                entity_id: mid.clone(),
                domain: "concurrent_material_definition".to_string(),
                target_branch_version: target.version_id.clone(),
                source_branch_version: source.version_id.clone(),
                description: format!("Both branches defined material '{mid}' differently."),
            });
        }
    }

    if !conflicts.is_empty() {
        return MergeOutcome {
            merged_document: None,
            conflicts,
        };
    }

    // Apply disjoint source changes onto a clone of target
    let mut merged = target.clone();
    merged.version_id = next_version_id;
    merged.parent_version_ids = vec![target.version_id.clone(), source.version_id.clone()];
    merged.created_at = Utc::now();

    for mid in diff_source
        .added_materials
        .iter()
        .chain(&diff_source.modified_materials)
    {
        if let Some(m) = source.materials.get(mid) {
            merged.materials.insert(mid.clone(), m.clone());
        }
    }
    for eid in &diff_source.removed_entities {
        merged.entities.shift_remove(eid);
    }
    for eid in &diff_source.added_entities {
        if let Some(ent) = source.entities.get(eid) {
            merged.entities.insert(eid.clone(), ent.clone());
        }
    }
    for s_mod in &diff_source.modified_entities {
        if let Some(s_ent) = source.entities.get(&s_mod.entity_id) {
            if let Some(m_ent) = merged.entities.get_mut(&s_mod.entity_id) {
                if s_mod.geometry_changed {
                    m_ent.geometry_refs = s_ent.geometry_refs.clone();
                    m_ent.local_bounds = s_ent.local_bounds;
                    m_ent.feature_history = s_ent.feature_history.clone();
                }
                if s_mod.transform_changed {
                    m_ent.local_transform = s_ent.local_transform;
                    m_ent.parent_id = s_ent.parent_id.clone();
                }
                if s_mod.materials_changed {
                    m_ent.material_refs = s_ent.material_refs.clone();
                }
                if s_mod.tags_changed {
                    m_ent.tags = s_ent.tags.clone();
                    m_ent.name = s_ent.name.clone();
                }
                if s_mod.visibility_changed {
                    m_ent.visible = s_ent.visible;
                }
            }
        }
    }

    MergeOutcome {
        merged_document: Some(merged),
        conflicts: Vec::new(),
    }
}

/// Lease-based entity/subassembly lock for multi-agent concurrency (`Section 9`, `docs/ARCHITECTURE.md` §6).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SceneLock {
    pub lock_id: String,
    pub scene_id: String,
    pub branch_id: String,
    pub owner_agent_id: String,
    /// Locked entity IDs (includes descendants when subassembly-scoped).
    pub entity_ids: Vec<String>,
    pub acquired_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

impl SceneLock {
    pub fn new(
        scene_id: impl Into<String>,
        branch_id: impl Into<String>,
        owner_agent_id: impl Into<String>,
        entity_ids: Vec<String>,
        lease_seconds: i64,
    ) -> Self {
        let now = Utc::now();
        Self {
            lock_id: new_id("lock"),
            scene_id: scene_id.into(),
            branch_id: branch_id.into(),
            owner_agent_id: owner_agent_id.into(),
            entity_ids,
            acquired_at: now,
            expires_at: now + chrono::Duration::seconds(lease_seconds.clamp(5, 3_600)),
        }
    }

    pub fn is_expired(&self, now: DateTime<Utc>) -> bool {
        now >= self.expires_at
    }
}

/// Verify that `caller_agent_id` does not violate any active lease held by another agent on `target_entities`.
pub fn check_locks_for_entities(
    active_locks: &[SceneLock],
    branch_id: &str,
    target_entities: &[String],
    caller_agent_id: Option<&str>,
) -> Result<(), SplendorError> {
    let now = Utc::now();
    for lock in active_locks {
        if lock.branch_id != branch_id || lock.is_expired(now) {
            continue;
        }
        if caller_agent_id.is_some_and(|caller| caller == lock.owner_agent_id) {
            continue;
        }
        for target in target_entities {
            if lock.entity_ids.iter().any(|locked| locked == target) {
                return Err(SplendorError::new(
                    ErrorCode::LockConflict,
                    format!(
                        "Entity '{target}' on branch '{branch_id}' is locked by agent '{}' until {}.",
                        lock.owner_agent_id, lock.expires_at
                    ),
                )
                .with_details(serde_json::json!({
                    "lock_id": lock.lock_id,
                    "owner_agent_id": lock.owner_agent_id,
                    "entity_id": target,
                    "expires_at": lock.expires_at,
                })));
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_way_merge_combines_disjoint_agent_edits_and_flags_conflicts() {
        let mut base = SceneDocument::new_empty(
            "scene_01",
            "Test",
            UnitSystem::default(),
            CoordinateConvention::default(),
        );
        base.entities.insert(
            "part_a".into(),
            SceneEntity {
                id: "part_a".into(),
                name: "Part A".into(),
                kind: EntityKind::Part,
                parent_id: None,
                child_ids: vec![],
                tags: vec![],
                local_transform: Transform3D::identity(),
                local_bounds: Some(BoundingBox3D::new([0.0; 3], [10.0; 3])),
                geometry_refs: vec![],
                material_refs: vec![],
                feature_history: vec![],
                connectors: vec![],
                provenance_refs: vec![],
                validation_state: EntityValidationState::NotRun,
                visible: true,
                metadata: BTreeMap::new(),
            },
        );
        let mut part_b = base.entities["part_a"].clone();
        part_b.id = "part_b".into();
        part_b.name = "Part B".into();
        base.entities.insert("part_b".into(), part_b);

        let mut branch_1 = base.clone();
        branch_1.version_id = "scene_v00002".into();
        branch_1.entities.get_mut("part_a").unwrap().local_transform =
            Transform3D::from_translation(25.0, 0.0, 0.0);

        let mut branch_2 = base.clone();
        branch_2.version_id = "scene_v00003".into();
        branch_2.entities.get_mut("part_b").unwrap().local_transform =
            Transform3D::from_translation(0.0, 40.0, 0.0);

        let merged = three_way_merge(&base, &branch_1, &branch_2, "scene_v00004".into());
        assert!(merged.conflicts.is_empty());
        let doc = merged.merged_document.unwrap();
        assert_eq!(doc.entities["part_a"].local_transform.translation[0], 25.0);
        assert_eq!(doc.entities["part_b"].local_transform.translation[1], 40.0);

        // Conflicting edit on part_a
        let mut branch_conflict = base.clone();
        branch_conflict.version_id = "scene_v00005".into();
        branch_conflict
            .entities
            .get_mut("part_a")
            .unwrap()
            .local_transform = Transform3D::from_translation(-10.0, 0.0, 0.0);

        let conflict_res =
            three_way_merge(&base, &branch_1, &branch_conflict, "scene_v00006".into());
        assert_eq!(conflict_res.conflicts.len(), 1);
        assert_eq!(conflict_res.conflicts[0].entity_id, "part_a");
    }

    #[test]
    fn merge_keeps_visibility_and_material_edits_and_flags_clashing_materials() {
        let mut base = SceneDocument::new_empty(
            "scene_01",
            "Test",
            UnitSystem::default(),
            CoordinateConvention::default(),
        );
        base.materials.insert(
            "paint".into(),
            MaterialDef::preset("steel", Some("paint".into())),
        );
        base.entities.insert(
            "part".into(),
            SceneEntity {
                id: "part".into(),
                name: "Part".into(),
                kind: EntityKind::Part,
                parent_id: None,
                child_ids: vec![],
                tags: vec![],
                local_transform: Transform3D::identity(),
                local_bounds: None,
                geometry_refs: vec![],
                material_refs: vec!["paint".into()],
                feature_history: vec![],
                connectors: vec![],
                provenance_refs: vec![],
                validation_state: EntityValidationState::NotRun,
                visible: true,
                metadata: BTreeMap::new(),
            },
        );

        let mut source = base.clone();
        source.version_id = "scene_v00002".into();
        source.entities.get_mut("part").unwrap().visible = false;
        source.materials.get_mut("paint").unwrap().roughness = 0.9;

        let merged = three_way_merge(&base, &base, &source, "scene_v00003".into())
            .merged_document
            .unwrap();
        assert!(!merged.entities["part"].visible);
        assert_eq!(merged.materials["paint"].roughness, 0.9);
        assert!(diff_scenes(&base, &source).modified_entities[0].visibility_changed);

        let mut target = base.clone();
        target.version_id = "scene_v00004".into();
        target.materials.get_mut("paint").unwrap().roughness = 0.1;
        let outcome = three_way_merge(&base, &target, &source, "scene_v00005".into());
        assert!(outcome.merged_document.is_none());
        assert_eq!(
            outcome.conflicts[0].domain,
            "concurrent_material_definition"
        );
    }
}
