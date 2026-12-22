//! Automated Geometric & Spatial Quality Assurance Subsystem (`Section 11`, `docs/QA_AND_EXPORT.md`).
//!
//! Serializes findings strictly conforming to `schemas/qa-finding.schema.json`
//! (`additionalProperties: false`).

use std::cell::OnceCell;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::new_id;
use splendor_kernel::MeshData;
use splendor_kernel_mesh::analyze_mesh_topology;
use splendor_scene::SceneDocument;
use splendor_spatial::SolidBody;

/// Allowed QA result states (`docs/QA_AND_EXPORT.md` §1, `schemas/qa-finding.schema.json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[allow(non_camel_case_types)]
pub enum QaStatus {
    PASS,
    WARN,
    FAIL,
    NOT_RUN,
    NOT_APPLICABLE,
    INCONCLUSIVE,
}

/// Allowed severity levels (`schemas/qa-finding.schema.json`).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub enum QaSeverity {
    Info,
    Low,
    Medium,
    High,
    Critical,
}

/// Structured QA finding strictly matching `schemas/qa-finding.schema.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct QaFinding {
    pub finding_id: String,
    pub scene_version: String,
    pub check_id: String,
    pub status: QaStatus,
    pub severity: QaSeverity,
    pub message: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entity_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub location: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_value: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_value: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limitations: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repair_hints: Vec<String>,
}

/// Validation summary counts matching `schemas/review-manifest.schema.json`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ValidationSummary {
    pub pass: u64,
    pub warn: u64,
    pub fail: u64,
    pub not_run: u64,
    pub inconclusive: u64,
}

impl ValidationSummary {
    pub fn from_findings(findings: &[QaFinding]) -> Self {
        let mut s = Self::default();
        for f in findings {
            match f.status {
                QaStatus::PASS => s.pass += 1,
                QaStatus::WARN => s.warn += 1,
                QaStatus::FAIL => s.fail += 1,
                QaStatus::NOT_RUN | QaStatus::NOT_APPLICABLE => s.not_run += 1,
                QaStatus::INCONCLUSIVE => s.inconclusive += 1,
            }
        }
        s
    }
}

/// Complete QA report persisted per scene version (`docs/QA_AND_EXPORT.md`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QaReport {
    pub report_id: String,
    pub scene_id: String,
    pub scene_version: String,
    pub created_at: DateTime<Utc>,
    pub policy: QaPolicy,
    pub summary: ValidationSummary,
    pub ready_for_review: bool,
    pub findings: Vec<QaFinding>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct QaPolicy {
    pub min_thickness_mm: f64,
    pub overlap_tolerance_mm3: f64,
    pub support_contact_tolerance_mm: f64,
    pub check_inter_part_overlap: bool,
    pub check_floating_parts: bool,
}

impl Default for QaPolicy {
    fn default() -> Self {
        Self {
            min_thickness_mm: 0.5,
            overlap_tolerance_mm3: 1e-3,
            support_contact_tolerance_mm: 1.5,
            check_inter_part_overlap: true,
            check_floating_parts: true,
        }
    }
}

/// Proposed bounded repair candidate (`Section 11`, `docs/QA_AND_EXPORT.md` §7).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct RepairProposal {
    pub proposal_id: String,
    pub finding_id: String,
    pub check_id: String,
    pub target_entity_ids: Vec<String>,
    pub action: RepairAction,
    pub rationale: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "repair_kind", rename_all = "snake_case")]
pub enum RepairAction {
    MeshAutoRepair { entity_id: String },
    ResolveOverlapByTranslation { entity_id: String, delta: [f64; 3] },
    GroundFloatingEntity { entity_id: String, delta_z: f64 },
}

/// Run the full geometric and spatial QA suite against a scene and its world-space entity meshes.
pub fn run_qa_suite(
    scene: &SceneDocument,
    world_meshes: &[(String, MeshData)],
    policy: &QaPolicy,
) -> QaReport {
    let mut findings = Vec::new();
    let mut counter = 0usize;
    let mut next_fid = || {
        counter += 1;
        format!("finding_{counter:03}")
    };

    let length_to_mm = scene.units.length.to_mm_factor();

    // 1. Per-entity geometric & topological checks
    let mut closed = Vec::with_capacity(world_meshes.len());
    for (eid, mesh) in world_meshes {
        let stats = analyze_mesh_topology(mesh);
        closed.push(stats.is_watertight && stats.non_manifold_edges == 0);
        let (signed_vol, _area) = mesh.signed_volume_and_area();
        let bounds = mesh.bounds();

        // Check 1a: Manifoldness
        if stats.non_manifold_edges == 0 {
            findings.push(QaFinding {
                finding_id: next_fid(),
                scene_version: scene.version_id.clone(),
                check_id: "mesh.manifold".to_string(),
                status: QaStatus::PASS,
                severity: QaSeverity::Info,
                message: format!("Entity '{eid}' has valid 2-manifold edge connectivity."),
                entity_ids: vec![eid.clone()],
                location: None,
                measured_value: Some(serde_json::json!({ "non_manifold_edges": 0 })),
                expected_value: Some(serde_json::json!({ "non_manifold_edges": 0 })),
                tolerance: None,
                method: Some("halfedge_incidence_audit".into()),
                backend: Some("splendor-qa".into()),
                backend_version: Some("0.1.0".into()),
                confidence: Some(1.0),
                limitations: vec![],
                repair_hints: vec![],
            });
        } else {
            findings.push(QaFinding {
                finding_id: next_fid(),
                scene_version: scene.version_id.clone(),
                check_id: "mesh.manifold".to_string(),
                status: QaStatus::FAIL,
                severity: QaSeverity::High,
                message: format!(
                    "Entity '{eid}' failed manifoldness check ({} non-manifold edges).",
                    stats.non_manifold_edges
                ),
                entity_ids: vec![eid.clone()],
                location: None,
                measured_value: Some(
                    serde_json::json!({ "non_manifold_edges": stats.non_manifold_edges }),
                ),
                expected_value: Some(serde_json::json!({ "non_manifold_edges": 0 })),
                tolerance: None,
                method: Some("halfedge_incidence_audit".into()),
                backend: Some("splendor-qa".into()),
                backend_version: Some("0.1.0".into()),
                confidence: Some(1.0),
                limitations: vec![],
                repair_hints: vec![
                    "Inspect affected topology".into(),
                    "Run mesh.repair on a candidate branch".into(),
                ],
            });
        }

        // Check 1b: Watertightness / Open Boundaries
        if stats.open_boundary_edges == 0 {
            findings.push(QaFinding {
                finding_id: next_fid(),
                scene_version: scene.version_id.clone(),
                check_id: "mesh.watertight".to_string(),
                status: QaStatus::PASS,
                severity: QaSeverity::Info,
                message: format!(
                    "Entity '{eid}' is closed and watertight (0 open boundary edges)."
                ),
                entity_ids: vec![eid.clone()],
                location: None,
                measured_value: Some(serde_json::json!({ "open_boundary_edges": 0 })),
                expected_value: Some(serde_json::json!({ "open_boundary_edges": 0 })),
                tolerance: None,
                method: Some("boundary_loop_detection".into()),
                backend: Some("splendor-qa".into()),
                backend_version: Some("0.1.0".into()),
                confidence: Some(1.0),
                limitations: vec![],
                repair_hints: vec![],
            });
        } else {
            findings.push(QaFinding {
                finding_id: next_fid(),
                scene_version: scene.version_id.clone(),
                check_id: "mesh.watertight".to_string(),
                status: QaStatus::FAIL,
                severity: QaSeverity::High,
                message: format!(
                    "Entity '{eid}' has {} open boundary edges.",
                    stats.open_boundary_edges
                ),
                entity_ids: vec![eid.clone()],
                location: None,
                measured_value: Some(
                    serde_json::json!({ "open_boundary_edges": stats.open_boundary_edges }),
                ),
                expected_value: Some(serde_json::json!({ "open_boundary_edges": 0 })),
                tolerance: None,
                method: Some("boundary_loop_detection".into()),
                backend: Some("splendor-qa".into()),
                backend_version: Some("0.1.0".into()),
                confidence: Some(1.0),
                limitations: vec![],
                repair_hints: vec![
                    "Weld duplicate seam vertices or cap open boundary loops".into(),
                ],
            });
        }

        // Check 1c: Normal / Winding Orientation
        if !stats.is_watertight {
            findings.push(QaFinding {
                finding_id: next_fid(),
                scene_version: scene.version_id.clone(),
                check_id: "mesh.normals_orientation".to_string(),
                status: QaStatus::INCONCLUSIVE,
                severity: QaSeverity::Low,
                message: format!(
                    "Entity '{eid}' is open, so signed volume cannot establish its orientation."
                ),
                entity_ids: vec![eid.clone()],
                location: None,
                measured_value: None,
                expected_value: Some(serde_json::json!("> 0")),
                tolerance: None,
                method: Some("divergence_theorem_signed_volume".into()),
                backend: Some("splendor-qa".into()),
                backend_version: Some("0.1.0".into()),
                confidence: None,
                limitations: vec!["Orientation is only evaluated for closed meshes.".into()],
                repair_hints: vec![],
            });
        } else if signed_vol < -1e-9 {
            findings.push(QaFinding {
                finding_id: next_fid(),
                scene_version: scene.version_id.clone(),
                check_id: "mesh.normals_orientation".to_string(),
                status: QaStatus::FAIL,
                severity: QaSeverity::Medium,
                message: format!(
                    "Entity '{eid}' has inverted triangle winding (negative signed volume {:.4}).",
                    signed_vol
                ),
                entity_ids: vec![eid.clone()],
                location: None,
                measured_value: Some(serde_json::json!({ "signed_volume": signed_vol })),
                expected_value: Some(serde_json::json!("> 0")),
                tolerance: None,
                method: Some("divergence_theorem_signed_volume".into()),
                backend: Some("splendor-qa".into()),
                backend_version: Some("0.1.0".into()),
                confidence: Some(1.0),
                limitations: vec![],
                repair_hints: vec!["Reverse triangle winding and recompute normals".into()],
            });
        } else {
            findings.push(QaFinding {
                finding_id: next_fid(),
                scene_version: scene.version_id.clone(),
                check_id: "mesh.normals_orientation".to_string(),
                status: QaStatus::PASS,
                severity: QaSeverity::Info,
                message: format!("Entity '{eid}' signed volume is nonnegative; this is not a per-face orientation proof."),
                entity_ids: vec![eid.clone()],
                location: None,
                measured_value: Some(serde_json::json!({ "signed_volume": signed_vol })),
                expected_value: Some(serde_json::json!("> 0")),
                tolerance: None,
                method: Some("divergence_theorem_signed_volume".into()),
                backend: Some("splendor-qa".into()),
                backend_version: Some("0.1.0".into()),
                confidence: Some(1.0),
                limitations: vec![],
                repair_hints: vec![],
            });
        }

        // Check 1d: Degenerate / Sliver Faces
        if stats.degenerate_triangles > 0 {
            findings.push(QaFinding {
                finding_id: next_fid(),
                scene_version: scene.version_id.clone(),
                check_id: "mesh.degenerate_faces".to_string(),
                status: QaStatus::WARN,
                severity: QaSeverity::Low,
                message: format!(
                    "Entity '{eid}' contains {} zero-area/degenerate triangles.",
                    stats.degenerate_triangles
                ),
                entity_ids: vec![eid.clone()],
                location: None,
                measured_value: Some(
                    serde_json::json!({ "degenerate_triangles": stats.degenerate_triangles }),
                ),
                expected_value: Some(serde_json::json!(0)),
                tolerance: Some(serde_json::json!(1e-12)),
                method: Some("triangle_cross_product_area".into()),
                backend: Some("splendor-qa".into()),
                backend_version: Some("0.1.0".into()),
                confidence: Some(1.0),
                limitations: vec![],
                repair_hints: vec!["Run mesh.repair to eliminate degenerate triangles".into()],
            });
        } else {
            findings.push(QaFinding {
                finding_id: next_fid(),
                scene_version: scene.version_id.clone(),
                check_id: "mesh.degenerate_faces".to_string(),
                status: QaStatus::PASS,
                severity: QaSeverity::Info,
                message: format!("Entity '{eid}' has zero degenerate triangles."),
                entity_ids: vec![eid.clone()],
                location: None,
                measured_value: Some(serde_json::json!(0)),
                expected_value: Some(serde_json::json!(0)),
                tolerance: Some(serde_json::json!(1e-12)),
                method: Some("triangle_cross_product_area".into()),
                backend: Some("splendor-qa".into()),
                backend_version: Some("0.1.0".into()),
                confidence: Some(1.0),
                limitations: vec![],
                repair_hints: vec![],
            });
        }

        // Check 1e: Zero-thickness / minimum dimension sanity
        if let Some(bb) = bounds {
            let dims = bb.dimensions();
            let min_dim_mm = dims[0].min(dims[1]).min(dims[2]) * length_to_mm;
            if min_dim_mm < policy.min_thickness_mm {
                findings.push(QaFinding {
                    finding_id: next_fid(),
                    scene_version: scene.version_id.clone(),
                    check_id: "geometry.bounding_extent".to_string(),
                    status: if min_dim_mm <= 1e-6 {
                        QaStatus::FAIL
                    } else {
                        QaStatus::WARN
                    },
                    severity: if min_dim_mm <= 1e-6 {
                        QaSeverity::High
                    } else {
                        QaSeverity::Medium
                    },
                    message: format!(
                        "Entity '{eid}' minimum bounding dimension ({min_dim_mm:.3} mm) is below policy threshold ({:.3} mm).",
                        policy.min_thickness_mm
                    ),
                    entity_ids: vec![eid.clone()],
                    location: Some(serde_json::json!({ "center": bb.center() })),
                    measured_value: Some(serde_json::json!(min_dim_mm)),
                    expected_value: Some(serde_json::json!(policy.min_thickness_mm)),
                    tolerance: None,
                    method: Some("aabb_minimum_extent".into()),
                    backend: Some("splendor-qa".into()),
                    backend_version: Some("0.1.0".into()),
                    confidence: Some(0.9),
                    limitations: vec![
                        "Bounding-extent check catches thin plates/zero-thickness parts; localized internal thin walls require volumetric ray-thickness sampling.".into()
                    ],
                    repair_hints: vec!["Increase wall/plate thickness to meet manufacturing threshold".into()],
                });
            } else {
                findings.push(QaFinding {
                    finding_id: next_fid(),
                    scene_version: scene.version_id.clone(),
                    check_id: "geometry.bounding_extent".to_string(),
                    status: QaStatus::PASS,
                    severity: QaSeverity::Info,
                    message: format!(
                        "Entity '{eid}' meets minimum bounding extent ({min_dim_mm:.2} mm >= {:.2} mm).",
                        policy.min_thickness_mm
                    ),
                    entity_ids: vec![eid.clone()],
                    location: None,
                    measured_value: Some(serde_json::json!(min_dim_mm)),
                    expected_value: Some(serde_json::json!(policy.min_thickness_mm)),
                    tolerance: None,
                    method: Some("aabb_minimum_extent".into()),
                    backend: Some("splendor-qa".into()),
                    backend_version: Some("0.1.0".into()),
                    confidence: Some(0.9),
                    limitations: vec![],
                    repair_hints: vec![],
                });
            }
        }
    }

    // 2. Inter-part volumetric overlap check
    if policy.check_inter_part_overlap && world_meshes.len() >= 2 {
        let mut any_overlap = false;
        let mut any_inconclusive = false;
        let vol_scale = length_to_mm.powi(3);
        // Convert each mesh at most once, and only when its bounds meet another part's.
        let bodies: Vec<OnceCell<SolidBody>> =
            world_meshes.iter().map(|_| OnceCell::new()).collect();
        for i in 0..world_meshes.len() {
            for j in (i + 1)..world_meshes.len() {
                let (id_a, mesh_a) = &world_meshes[i];
                let (id_b, mesh_b) = &world_meshes[j];
                if let (Some(ba), Some(bb)) = (mesh_a.bounds(), mesh_b.bounds()) {
                    if !ba.intersects(&bb, -1e-5) {
                        continue;
                    }
                }
                let volume = if closed[i] && closed[j] {
                    bodies[i]
                        .get_or_init(|| SolidBody::new(mesh_a))
                        .overlap_volume(bodies[j].get_or_init(|| SolidBody::new(mesh_b)))
                } else {
                    None
                };
                let Some(volume) = volume else {
                    any_inconclusive = true;
                    findings.push(QaFinding {
                        finding_id: next_fid(),
                        scene_version: scene.version_id.clone(),
                        check_id: "spatial.unexpected_overlap".to_string(),
                        status: QaStatus::INCONCLUSIVE,
                        severity: QaSeverity::Medium,
                        message: format!(
                            "Bounds of '{id_a}' and '{id_b}' overlap, but volumetric overlap needs two closed solids."
                        ),
                        entity_ids: vec![id_a.clone(), id_b.clone()],
                        location: None,
                        measured_value: None,
                        expected_value: Some(serde_json::json!(0.0)),
                        tolerance: Some(serde_json::json!(policy.overlap_tolerance_mm3)),
                        method: Some("aabb_overlap_only".into()),
                        backend: Some("splendor-qa".into()),
                        backend_version: Some("0.1.0".into()),
                        confidence: None,
                        limitations: vec!["At least one mesh is open or not a valid solid.".into()],
                        repair_hints: vec![
                            "Give sheets a thickness or close the mesh, then re-run QA.".into(),
                        ],
                    });
                    continue;
                };
                let overlap_mm3 = volume * vol_scale;
                if volume > 1e-6 && overlap_mm3 > policy.overlap_tolerance_mm3 {
                    any_overlap = true;
                    findings.push(QaFinding {
                        finding_id: next_fid(),
                        scene_version: scene.version_id.clone(),
                        check_id: "spatial.unexpected_overlap".to_string(),
                        status: QaStatus::WARN,
                        severity: QaSeverity::Medium,
                        message: format!(
                            "Entities '{id_a}' and '{id_b}' intersect volumetrically ({overlap_mm3:.3} mm^3).",
                            ),
                        entity_ids: vec![id_a.clone(), id_b.clone()],
                        location: None,
                        measured_value: Some(serde_json::json!({ "overlap_volume_mm3": overlap_mm3 })),
                        expected_value: Some(serde_json::json!(0.0)),
                        tolerance: Some(serde_json::json!(policy.overlap_tolerance_mm3)),
                        method: Some("manifold_exact_bvh_boolean".into()),
                        backend: Some("splendor-qa".into()),
                        backend_version: Some("0.1.0".into()),
                        confidence: Some(1.0),
                        limitations: vec![],
                        repair_hints: vec![
                            "Boolean-union integrated features into one part, or adjust placement clearance.".into(),
                        ],
                    });
                }
            }
        }
        if !any_overlap && !any_inconclusive {
            findings.push(QaFinding {
                finding_id: next_fid(),
                scene_version: scene.version_id.clone(),
                check_id: "spatial.unexpected_overlap".to_string(),
                status: QaStatus::PASS,
                severity: QaSeverity::Info,
                message: "No unintended volumetric overlaps detected across assembly parts.".into(),
                entity_ids: world_meshes.iter().map(|(id, _)| id.clone()).collect(),
                location: None,
                measured_value: Some(serde_json::json!(0.0)),
                expected_value: Some(serde_json::json!(0.0)),
                tolerance: Some(serde_json::json!(policy.overlap_tolerance_mm3)),
                method: Some("manifold_mesh_boolean".into()),
                backend: Some("splendor-qa".into()),
                backend_version: Some("0.1.0".into()),
                confidence: Some(1.0),
                limitations: vec![],
                repair_hints: vec![],
            });
        }
    }

    // 3. Floating component check
    if policy.check_floating_parts && world_meshes.len() >= 2 {
        let tol_scene = policy.support_contact_tolerance_mm / length_to_mm;
        let ground_z = world_meshes
            .iter()
            .filter_map(|(_, m)| m.bounds().map(|b| b.min[2]))
            .fold(f64::INFINITY, f64::min);

        let mut any_floating = false;
        for (i, (id_a, mesh_a)) in world_meshes.iter().enumerate() {
            let Some(ba) = mesh_a.bounds() else {
                continue;
            };
            // Grounded if resting on overall ground plane or tagged `removable` / `floating_allowed`
            let tags_allow = scene
                .entities
                .get(id_a)
                .is_some_and(|e| e.tags.iter().any(|t| t == "floating_allowed"));
            if tags_allow || (ba.min[2] - ground_z).abs() <= tol_scene {
                continue;
            }
            // Otherwise check if within support_contact_tolerance_mm of at least one other component
            let mut supported = false;
            for (j, (_, mesh_b)) in world_meshes.iter().enumerate() {
                if i == j {
                    continue;
                }
                if let Some(bb) = mesh_b.bounds() {
                    if ba.distance_to(&bb) <= tol_scene {
                        supported = true;
                        break;
                    }
                }
            }
            if !supported {
                any_floating = true;
                findings.push(QaFinding {
                    finding_id: next_fid(),
                    scene_version: scene.version_id.clone(),
                    check_id: "spatial.floating_components".to_string(),
                    status: QaStatus::WARN,
                    severity: QaSeverity::Medium,
                    message: format!(
                        "Component '{id_a}' is disconnected and floating above ground/neighbors beyond {:.2} mm tolerance.",
                        policy.support_contact_tolerance_mm
                    ),
                    entity_ids: vec![id_a.clone()],
                    location: Some(serde_json::json!({ "min_z": ba.min[2], "ground_z": ground_z })),
                    measured_value: Some(serde_json::json!(ba.min[2] - ground_z)),
                    expected_value: Some(serde_json::json!(0.0)),
                    tolerance: Some(serde_json::json!(tol_scene)),
                    method: Some("aabb_support_graph".into()),
                    backend: Some("splendor-qa".into()),
                    backend_version: Some("0.1.0".into()),
                    confidence: Some(0.95),
                    limitations: vec![],
                    repair_hints: vec![
                        "Use spatial.place (place_on_top / mount_against) to seat the component on its support.".into()
                    ],
                });
            }
        }
        if !any_floating {
            findings.push(QaFinding {
                finding_id: next_fid(),
                scene_version: scene.version_id.clone(),
                check_id: "spatial.floating_components".to_string(),
                status: QaStatus::PASS,
                severity: QaSeverity::Info,
                message: "All components are grounded or seated within support tolerance.".into(),
                entity_ids: world_meshes.iter().map(|(id, _)| id.clone()).collect(),
                location: None,
                measured_value: Some(serde_json::json!(0)),
                expected_value: Some(serde_json::json!(0)),
                tolerance: Some(serde_json::json!(tol_scene)),
                method: Some("aabb_support_graph".into()),
                backend: Some("splendor-qa".into()),
                backend_version: Some("0.1.0".into()),
                confidence: Some(0.95),
                limitations: vec![],
                repair_hints: vec![],
            });
        }
    }

    findings.push(QaFinding {
        finding_id: next_fid(),
        scene_version: scene.version_id.clone(),
        check_id: "manufacturing.local_wall_thickness".into(),
        status: QaStatus::NOT_RUN,
        severity: QaSeverity::Info,
        message:
            "Local wall-thickness sampling and process-specific printability have not been run."
                .into(),
        entity_ids: vec![],
        location: None,
        measured_value: None,
        expected_value: None,
        tolerance: None,
        method: None,
        backend: None,
        backend_version: None,
        confidence: None,
        limitations: vec!["Bounding extents do not prove minimum internal wall thickness.".into()],
        repair_hints: vec![],
    });
    let summary = ValidationSummary::from_findings(&findings);
    let ready_for_review = summary.fail == 0;

    QaReport {
        report_id: new_id("qa"),
        scene_id: scene.scene_id.clone(),
        scene_version: scene.version_id.clone(),
        created_at: Utc::now(),
        policy: policy.clone(),
        summary,
        ready_for_review,
        findings,
    }
}

/// Generate bounded repair proposals for failing or warning findings (`qa.repair.propose`).
pub fn propose_repairs(
    report: &QaReport,
    world_meshes: &[(String, MeshData)],
) -> Vec<RepairProposal> {
    let mut proposals = Vec::new();
    let ground_z = world_meshes
        .iter()
        .filter_map(|(_, m)| m.bounds().map(|b| b.min[2]))
        .fold(0.0_f64, f64::min);

    for f in &report.findings {
        if !matches!(f.status, QaStatus::FAIL | QaStatus::WARN) {
            continue;
        }
        match f.check_id.as_str() {
            "mesh.manifold"
            | "mesh.watertight"
            | "mesh.normals_orientation"
            | "mesh.degenerate_faces" => {
                if let Some(eid) = f.entity_ids.first() {
                    proposals.push(RepairProposal {
                        proposal_id: new_id("repair"),
                        finding_id: f.finding_id.clone(),
                        check_id: f.check_id.clone(),
                        target_entity_ids: vec![eid.clone()],
                        action: RepairAction::MeshAutoRepair {
                            entity_id: eid.clone(),
                        },
                        rationale: format!(
                            "Weld coincident vertices, eliminate degenerate triangles, and rebuild closed 2-manifold orientation on '{eid}'."
                        ),
                    });
                }
            }
            "spatial.unexpected_overlap" if f.entity_ids.len() == 2 => {
                let id_a = &f.entity_ids[0];
                let id_b = &f.entity_ids[1];
                let ba = world_meshes
                    .iter()
                    .find(|(id, _)| id == id_a)
                    .and_then(|(_, m)| m.bounds());
                let bb = world_meshes
                    .iter()
                    .find(|(id, _)| id == id_b)
                    .and_then(|(_, m)| m.bounds());
                if let (Some(ba), Some(bb)) = (ba, bb) {
                    if let Some(ext) = ba.overlap_extents(&bb) {
                        // Separate along minimum penetration axis (prefer +Z for stacked parts)
                        let mut axis = 2usize;
                        if ext[0] < ext[axis] {
                            axis = 0;
                        }
                        if ext[1] < ext[axis] {
                            axis = 1;
                        }
                        let mut delta = [0.0; 3];
                        let dir = if bb.center()[axis] >= ba.center()[axis] {
                            1.0
                        } else {
                            -1.0
                        };
                        delta[axis] = dir * (ext[axis] + 0.1);
                        proposals.push(RepairProposal {
                            proposal_id: new_id("repair"),
                            finding_id: f.finding_id.clone(),
                            check_id: f.check_id.clone(),
                            target_entity_ids: vec![id_b.clone()],
                            action: RepairAction::ResolveOverlapByTranslation {
                                entity_id: id_b.clone(),
                                delta,
                            },
                            rationale: format!(
                                "Translate '{id_b}' by {delta:?} along minimum penetration axis to eliminate overlap with '{id_a}'."
                            ),
                        });
                    }
                }
            }
            "spatial.floating_components" => {
                if let Some(eid) = f.entity_ids.first() {
                    if let Some(bb) = world_meshes
                        .iter()
                        .find(|(id, _)| id == eid)
                        .and_then(|(_, m)| m.bounds())
                    {
                        let dz = ground_z - bb.min[2];
                        proposals.push(RepairProposal {
                            proposal_id: new_id("repair"),
                            finding_id: f.finding_id.clone(),
                            check_id: f.check_id.clone(),
                            target_entity_ids: vec![eid.clone()],
                            action: RepairAction::GroundFloatingEntity {
                                entity_id: eid.clone(),
                                delta_z: dz,
                            },
                            rationale: format!(
                                "Translate '{eid}' by delta_z={dz:.3} to seat on ground plane."
                            ),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    proposals
}
