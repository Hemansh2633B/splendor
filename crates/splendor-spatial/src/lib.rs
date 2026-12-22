//! Spatial reasoning, semantic topological queries, measurements, placement verbs,
//! clearance computation, and contact analysis (`Section 6`, `Section 7`, `docs/AI_PROTOCOL.md`).

use glam::DVec3;
use manifold_rust::manifold::Manifold;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::{AxisDirection, BoundingBox3D, LengthUnit, SplendorError, Transform3D};
use splendor_kernel::{AnalyticSurfaceKind, GeometryHandle, MeshData, TopologicalFaceDescriptor};
use splendor_kernel_mesh::ManifoldMeshKernel;
use splendor_scene::{ConstraintKind, SceneConstraint, SceneDocument};

/// Structured semantic selector over parts and topological faces (`Section 6`, `docs/AI_PROTOCOL.md` §6).
#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct SemanticQuery {
    /// Optional substring or exact match on entity ID or name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_filter: Option<String>,
    /// Optional descendant scope: only inspect entities under `parent_id` (inclusive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within_entity_id: Option<String>,
    /// Required entity tags (all must match).
    #[serde(default)]
    pub required_tags: Vec<String>,
    /// Filter topological faces by analytic surface kind (`plane`, `cylinder`, `cone`, `sphere`, `torus`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub surface_kind: Option<AnalyticSurfaceKind>,
    /// Filter only internal cavities / holes (`true`) or external faces (`false`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_hole_or_cavity: Option<bool>,
    /// Minimum diameter in `unit` (defaults to scene length unit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_diameter: Option<f64>,
    /// Maximum diameter in `unit` (defaults to scene length unit).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_diameter: Option<f64>,
    /// Minimum face area in square scene units.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_area: Option<f64>,
    /// Filter faces whose world normal/axis aligns with `normal_axis` (`dot >= 0.95`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_axis: Option<AxisDirection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<LengthUnit>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SemanticQueryResult {
    pub scene_version: String,
    pub matched_entities: Vec<MatchedEntityRef>,
    pub matched_faces: Vec<MatchedFaceRef>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MatchedEntityRef {
    pub entity_id: String,
    pub name: String,
    pub tags: Vec<String>,
    pub world_bounds: Option<BoundingBox3D>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct MatchedFaceRef {
    pub entity_id: String,
    pub entity_name: String,
    pub persistent_face_id: String,
    pub surface_kind: AnalyticSurfaceKind,
    pub world_origin: [f64; 3],
    pub world_direction: [f64; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diameter: Option<f64>,
    pub is_internal_cavity_or_hole: bool,
    pub area: f64,
    pub tags: Vec<String>,
}

/// Execute a semantic & topological query over the scene and its loaded geometry handles.
/// Directly supports queries such as:
/// *"Find all cylindrical holes in the chassis whose diameter is between 4 mm and 8 mm."*
pub fn execute_semantic_query(
    scene: &SceneDocument,
    geometries: &dyn Fn(&str) -> Option<GeometryHandle>,
    query: &SemanticQuery,
) -> Result<SemanticQueryResult, SplendorError> {
    let query_unit = query.unit.unwrap_or(scene.units.length);
    let min_diam_scene = query
        .min_diameter
        .map(|d| query_unit.convert_to(d, scene.units.length));
    let max_diam_scene = query
        .max_diameter
        .map(|d| query_unit.convert_to(d, scene.units.length));

    let face_level_requested = query.surface_kind.is_some()
        || query.is_hole_or_cavity.is_some()
        || min_diam_scene.is_some()
        || max_diam_scene.is_some()
        || query.min_area.is_some()
        || query.normal_axis.is_some();

    let mut matched_entities = Vec::new();
    let mut matched_faces = Vec::new();

    for (id, ent) in &scene.entities {
        if let Some(ref root_id) = query.within_entity_id {
            if !is_entity_or_descendant(scene, id, root_id) {
                continue;
            }
        }
        if let Some(ref pat) = query.entity_filter {
            let pat_low = pat.to_ascii_lowercase();
            if !id.to_ascii_lowercase().contains(&pat_low)
                && !ent.name.to_ascii_lowercase().contains(&pat_low)
            {
                continue;
            }
        }
        if !query
            .required_tags
            .iter()
            .all(|rt| ent.tags.iter().any(|et| et.eq_ignore_ascii_case(rt)))
        {
            continue;
        }

        let world_tf = scene.world_transform(id)?;
        let world_bounds = scene.world_bounds(id)?;

        let mut entity_face_hit = false;
        if let Some(gref) = ent.authoritative_geometry() {
            if let Some(handle) = geometries(&gref.resource_id) {
                for face in handle.payload.faces() {
                    if matches_face(face, &world_tf, query, min_diam_scene, max_diam_scene) {
                        entity_face_hit = true;
                        let w_orig = world_tf.transform_point(face.origin);
                        let w_dir = DVec3::from_array(world_tf.transform_vector(face.direction))
                            .normalize_or_zero()
                            .to_array();
                        matched_faces.push(MatchedFaceRef {
                            entity_id: id.clone(),
                            entity_name: ent.name.clone(),
                            persistent_face_id: face.persistent_id.clone(),
                            surface_kind: face.surface_kind,
                            world_origin: w_orig,
                            world_direction: w_dir,
                            diameter: face.diameter,
                            is_internal_cavity_or_hole: face.is_internal_cavity_or_hole,
                            area: face.area,
                            tags: face.tags.clone(),
                        });
                    }
                }
            }
        }

        if !face_level_requested || entity_face_hit {
            matched_entities.push(MatchedEntityRef {
                entity_id: id.clone(),
                name: ent.name.clone(),
                tags: ent.tags.clone(),
                world_bounds,
            });
        }
    }

    Ok(SemanticQueryResult {
        scene_version: scene.version_id.clone(),
        matched_entities,
        matched_faces,
    })
}

fn is_entity_or_descendant(scene: &SceneDocument, candidate: &str, ancestor: &str) -> bool {
    let mut cur = Some(candidate);
    while let Some(id) = cur {
        if id == ancestor {
            return true;
        }
        cur = scene.entities.get(id).and_then(|e| e.parent_id.as_deref());
    }
    false
}

fn matches_face(
    face: &TopologicalFaceDescriptor,
    world_tf: &Transform3D,
    query: &SemanticQuery,
    min_diam: Option<f64>,
    max_diam: Option<f64>,
) -> bool {
    if let Some(sk) = query.surface_kind {
        if face.surface_kind != sk {
            return false;
        }
    }
    if let Some(hole_flag) = query.is_hole_or_cavity {
        if face.is_internal_cavity_or_hole != hole_flag {
            return false;
        }
    }
    if let Some(min_d) = min_diam {
        let Some(d) = face.diameter else {
            return false;
        };
        if d + 1e-6 < min_d {
            return false;
        }
    }
    if let Some(max_d) = max_diam {
        let Some(d) = face.diameter else {
            return false;
        };
        if d - 1e-6 > max_d {
            return false;
        }
    }
    if let Some(min_a) = query.min_area {
        if face.area + 1e-6 < min_a {
            return false;
        }
    }
    if let Some(axis) = query.normal_axis {
        let target = DVec3::from_array(axis.unit_vector());
        let w_dir =
            DVec3::from_array(world_tf.transform_vector(face.direction)).normalize_or_zero();
        let dot = if face.surface_kind == AnalyticSurfaceKind::Cylinder {
            // Cylindrical axis is unsigned (+/- axis)
            w_dir.dot(target).abs()
        } else {
            w_dir.dot(target)
        };
        if dot < 0.95 {
            return false;
        }
    }
    true
}

/// Intent-bearing relative placement verbs (`docs/AI_PROTOCOL.md` §7, `Phase 2`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "verb", rename_all = "snake_case")]
pub enum PlacementVerb {
    /// Place `target` directly on top of `reference` along `+Z` with optional `clearance`.
    PlaceOnTop {
        reference_entity_id: String,
        #[serde(default)]
        clearance: f64,
        #[serde(default = "default_true")]
        align_xy_center: bool,
    },
    /// Center `target` inside `container` along selected axes `[x, y, z]`.
    CenterInside {
        container_entity_id: String,
        #[serde(default = "default_all_axes")]
        axes: [bool; 3],
    },
    /// Flush-align an extreme face of `target` with the matching extreme face of `reference` along `axis`.
    FlushAlign {
        reference_entity_id: String,
        axis: AxisDirection,
        #[serde(default)]
        offset: f64,
    },
    /// Mount `target` against the exterior face of `support` normal to `face` with `offset`.
    MountAgainst {
        support_entity_id: String,
        face: AxisDirection,
        #[serde(default)]
        offset: f64,
    },
    /// Translate `target`'s center relative to `reference`'s center by `vector`.
    OffsetFrom {
        reference_entity_id: String,
        vector: [f64; 3],
    },
}

fn default_true() -> bool {
    true
}
fn default_all_axes() -> [bool; 3] {
    [true, true, true]
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ResolvedPlacement {
    pub target_entity_id: String,
    pub resolved_local_transform: Transform3D,
    pub resolved_world_bounds: BoundingBox3D,
    pub residual_error: f64,
    pub recorded_constraint: SceneConstraint,
}

/// Resolve a semantic `PlacementVerb` into an exact `Transform3D` and verifiable `SceneConstraint`.
pub fn resolve_placement(
    scene: &SceneDocument,
    target_id: &str,
    verb: &PlacementVerb,
    constraint_id: String,
) -> Result<ResolvedPlacement, SplendorError> {
    let target = scene
        .entities
        .get(target_id)
        .ok_or_else(|| SplendorError::entity_not_found(target_id))?;
    let cur_world_bounds = scene.world_bounds(target_id)?.ok_or_else(|| {
        SplendorError::invalid_argument(format!(
            "Target entity '{target_id}' has no geometry bounds to place."
        ))
    })?;

    let mut delta_world = [0.0, 0.0, 0.0];
    let (kind, ref_id) = match verb {
        PlacementVerb::PlaceOnTop {
            reference_entity_id,
            clearance,
            align_xy_center,
        } => {
            let ref_bounds = require_bounds(scene, reference_entity_id)?;
            if *align_xy_center {
                let rc = ref_bounds.center();
                let tc = cur_world_bounds.center();
                delta_world[0] = rc[0] - tc[0];
                delta_world[1] = rc[1] - tc[1];
            }
            // Move target min.z to ref max.z + clearance
            delta_world[2] = (ref_bounds.max[2] + *clearance) - cur_world_bounds.min[2];
            (ConstraintKind::PlaceOnTop, reference_entity_id.clone())
        }
        PlacementVerb::CenterInside {
            container_entity_id,
            axes,
        } => {
            let ref_bounds = require_bounds(scene, container_entity_id)?;
            let rc = ref_bounds.center();
            let tc = cur_world_bounds.center();
            for i in 0..3 {
                if axes[i] {
                    delta_world[i] = rc[i] - tc[i];
                }
            }
            (ConstraintKind::CenterInside, container_entity_id.clone())
        }
        PlacementVerb::FlushAlign {
            reference_entity_id,
            axis,
            offset,
        } => {
            let ref_bounds = require_bounds(scene, reference_entity_id)?;
            match axis {
                AxisDirection::PosX => {
                    delta_world[0] = (ref_bounds.max[0] + *offset) - cur_world_bounds.max[0];
                }
                AxisDirection::NegX => {
                    delta_world[0] = (ref_bounds.min[0] - *offset) - cur_world_bounds.min[0];
                }
                AxisDirection::PosY => {
                    delta_world[1] = (ref_bounds.max[1] + *offset) - cur_world_bounds.max[1];
                }
                AxisDirection::NegY => {
                    delta_world[1] = (ref_bounds.min[1] - *offset) - cur_world_bounds.min[1];
                }
                AxisDirection::PosZ => {
                    delta_world[2] = (ref_bounds.max[2] + *offset) - cur_world_bounds.max[2];
                }
                AxisDirection::NegZ => {
                    delta_world[2] = (ref_bounds.min[2] - *offset) - cur_world_bounds.min[2];
                }
            }
            (ConstraintKind::FlushAlign, reference_entity_id.clone())
        }
        PlacementVerb::MountAgainst {
            support_entity_id,
            face,
            offset,
        } => {
            let ref_bounds = require_bounds(scene, support_entity_id)?;
            match face {
                AxisDirection::PosX => {
                    delta_world[0] = (ref_bounds.max[0] + *offset) - cur_world_bounds.min[0];
                }
                AxisDirection::NegX => {
                    delta_world[0] = (ref_bounds.min[0] - *offset) - cur_world_bounds.max[0];
                }
                AxisDirection::PosY => {
                    delta_world[1] = (ref_bounds.max[1] + *offset) - cur_world_bounds.min[1];
                }
                AxisDirection::NegY => {
                    delta_world[1] = (ref_bounds.min[1] - *offset) - cur_world_bounds.max[1];
                }
                AxisDirection::PosZ => {
                    delta_world[2] = (ref_bounds.max[2] + *offset) - cur_world_bounds.min[2];
                }
                AxisDirection::NegZ => {
                    delta_world[2] = (ref_bounds.min[2] - *offset) - cur_world_bounds.max[2];
                }
            }
            (ConstraintKind::MountAgainst, support_entity_id.clone())
        }
        PlacementVerb::OffsetFrom {
            reference_entity_id,
            vector,
        } => {
            let ref_bounds = require_bounds(scene, reference_entity_id)?;
            let rc = ref_bounds.center();
            let tc = cur_world_bounds.center();
            for i in 0..3 {
                delta_world[i] = (rc[i] + vector[i]) - tc[i];
            }
            (ConstraintKind::FixedDistance, reference_entity_id.clone())
        }
    };

    // Map world translation delta back into parent's local coordinate frame if parented
    let parent_world = match &target.parent_id {
        Some(pid) => scene.world_transform(pid)?,
        None => Transform3D::identity(),
    };
    let parent_inv = parent_world.to_matrix().inverse();
    let local_delta = parent_inv
        .transform_vector3(DVec3::from_array(delta_world))
        .to_array();

    let mut next_local = target.local_transform;
    for (value, delta) in next_local.translation.iter_mut().zip(local_delta) {
        *value += delta;
    }

    let resolved_world_bounds = BoundingBox3D::new(
        [
            cur_world_bounds.min[0] + delta_world[0],
            cur_world_bounds.min[1] + delta_world[1],
            cur_world_bounds.min[2] + delta_world[2],
        ],
        [
            cur_world_bounds.max[0] + delta_world[0],
            cur_world_bounds.max[1] + delta_world[1],
            cur_world_bounds.max[2] + delta_world[2],
        ],
    );

    let recorded_constraint = SceneConstraint {
        constraint_id,
        kind,
        target_entity_id: target_id.to_string(),
        reference_entity_id: Some(ref_id),
        parameters: serde_json::to_value(verb).unwrap_or(serde_json::Value::Null),
        satisfied: true,
        residual: 0.0,
    };

    Ok(ResolvedPlacement {
        target_entity_id: target_id.to_string(),
        resolved_local_transform: next_local,
        resolved_world_bounds,
        residual_error: 0.0,
        recorded_constraint,
    })
}

fn require_bounds(scene: &SceneDocument, entity_id: &str) -> Result<BoundingBox3D, SplendorError> {
    scene.world_bounds(entity_id)?.ok_or_else(|| {
        SplendorError::invalid_argument(format!(
            "Reference entity '{entity_id}' has no geometry bounds."
        ))
    })
}

/// Clearance & proximity result between two entities (`spatial.clearance`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ClearanceReport {
    pub entity_a: String,
    pub entity_b: String,
    pub unit: String,
    pub aabb_distance: f64,
    /// Exact mesh-to-mesh minimum gap from Manifold's BVH collider when both meshes are closed (`0.0` if touching/penetrating).
    pub minimum_surface_gap: f64,
    pub is_intersecting: bool,
    pub overlap_volume: f64,
    pub method: String,
}

/// A world-space mesh converted once for repeated overlap queries.
pub struct SolidBody(Option<Manifold>);

impl SolidBody {
    pub fn new(mesh: &MeshData) -> Self {
        Self(ManifoldMeshKernel::mesh_data_to_manifold(mesh).ok())
    }

    /// Volume of the intersection in scene units cubed, or `None` if either mesh could not be
    /// built into a solid.
    pub fn overlap_volume(&self, other: &Self) -> Option<f64> {
        let intersection = self.0.as_ref()?.intersection(other.0.as_ref()?);
        Some(if intersection.is_empty() {
            0.0
        } else {
            intersection.volume().abs()
        })
    }
}

/// Compute exact surface-to-surface clearance and volumetric intersection between two world-space meshes.
pub fn compute_clearance(
    entity_a: &str,
    mesh_a_world: &MeshData,
    entity_b: &str,
    mesh_b_world: &MeshData,
    unit: LengthUnit,
) -> ClearanceReport {
    let ba = mesh_a_world
        .bounds()
        .unwrap_or_else(|| BoundingBox3D::new([0.0; 3], [0.0; 3]));
    let bb = mesh_b_world
        .bounds()
        .unwrap_or_else(|| BoundingBox3D::new([0.0; 3], [0.0; 3]));
    let aabb_dist = ba.distance_to(&bb);

    let ma_res = ManifoldMeshKernel::mesh_data_to_manifold(mesh_a_world);
    let mb_res = ManifoldMeshKernel::mesh_data_to_manifold(mesh_b_world);

    if let (Ok(ma), Ok(mb)) = (ma_res, mb_res) {
        let inter = ma.intersection(&mb);
        let overlap_vol = if !inter.is_empty() {
            inter.volume().abs()
        } else {
            0.0
        };
        if overlap_vol > 1e-6 {
            return ClearanceReport {
                entity_a: entity_a.to_string(),
                entity_b: entity_b.to_string(),
                unit: unit.as_str().to_string(),
                aabb_distance: aabb_dist,
                minimum_surface_gap: 0.0,
                is_intersecting: true,
                overlap_volume: overlap_vol,
                method: "manifold_exact_bvh_boolean".to_string(),
            };
        }
        let search_len = (aabb_dist + ba.dimensions()[0].max(bb.dimensions()[0]) + 100.0).max(10.0);
        let gap = ma.min_gap(&mb, search_len);
        return ClearanceReport {
            entity_a: entity_a.to_string(),
            entity_b: entity_b.to_string(),
            unit: unit.as_str().to_string(),
            aabb_distance: aabb_dist,
            minimum_surface_gap: gap.max(0.0),
            is_intersecting: false,
            overlap_volume: 0.0,
            method: "manifold_exact_min_gap".to_string(),
        };
    }

    // Fallback to vertex/AABB distance for open sheet meshes
    ClearanceReport {
        entity_a: entity_a.to_string(),
        entity_b: entity_b.to_string(),
        unit: unit.as_str().to_string(),
        aabb_distance: aabb_dist,
        minimum_surface_gap: aabb_dist,
        is_intersecting: ba.overlap_extents(&bb).is_some(),
        overlap_volume: 0.0,
        method: "aabb_fallback".to_string(),
    }
}

/// Contact evaluation between two entities (`spatial.contact`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ContactReport {
    pub entity_a: String,
    pub entity_b: String,
    pub in_contact: bool,
    pub penetrating: bool,
    pub gap: f64,
    pub contact_tolerance: f64,
    pub overlap_volume: f64,
    pub estimated_contact_point: Option<[f64; 3]>,
}

pub fn evaluate_contact(
    entity_a: &str,
    mesh_a_world: &MeshData,
    entity_b: &str,
    mesh_b_world: &MeshData,
    contact_tolerance: f64,
    unit: LengthUnit,
) -> ContactReport {
    let clr = compute_clearance(entity_a, mesh_a_world, entity_b, mesh_b_world, unit);
    let tol = contact_tolerance.max(1e-3);
    let in_contact = !clr.is_intersecting && clr.minimum_surface_gap <= tol;

    let estimated_contact_point =
        if let (Some(ba), Some(bb)) = (mesh_a_world.bounds(), mesh_b_world.bounds()) {
            if ba.intersects(&bb, tol) {
                Some([
                    0.5 * (ba.min[0].max(bb.min[0]) + ba.max[0].min(bb.max[0])),
                    0.5 * (ba.min[1].max(bb.min[1]) + ba.max[1].min(bb.max[1])),
                    0.5 * (ba.min[2].max(bb.min[2]) + ba.max[2].min(bb.max[2])),
                ])
            } else {
                None
            }
        } else {
            None
        };

    ContactReport {
        entity_a: entity_a.to_string(),
        entity_b: entity_b.to_string(),
        in_contact,
        penetrating: clr.is_intersecting,
        gap: clr.minimum_surface_gap,
        contact_tolerance: tol,
        overlap_volume: clr.overlap_volume,
        estimated_contact_point,
    }
}

/// Measurement summary for an entity or between two entities (`spatial.measure`, `geometry.measure`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SpatialMeasurement {
    pub entity_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub target_entity_id: Option<String>,
    pub unit: String,
    pub world_bounds: BoundingBox3D,
    pub dimensions: [f64; 3],
    pub center: [f64; 3],
    pub volume: f64,
    pub surface_area: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub estimated_mass_kg: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub center_to_center_distance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub surface_clearance: Option<f64>,
}
