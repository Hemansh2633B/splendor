//! Format-Independent Export Pipeline & Independent Artifact Verification (`Section 13`, `docs/QA_AND_EXPORT.md`).
//!
//! Supports:
//! - **GLB (Binary glTF 2.0)**: Preserves semantic part hierarchy (`node.name` + `node.extras.entity_id`),
//!   PBR materials (`pbrMetallicRoughness`), sharp CAD normals, UVs, transforms, and Splendor scene metadata.
//! - **STL (Binary)**: Triangle mesh fabrication export.
//! - **OBJ**: Interchange mesh export with named object groups (`o <entity_id>`).
//!
//! STEP faceted solids, IGES triangle polylines, ASCII FBX/USDA, and 3MF Core mesh subsets.
//!
//! Analytic CAD exchange and USDZ/binary USD are not implemented; conversion losses are explicit.

mod exchange;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::{sha256_hex, RepresentationFamily, SplendorError};
use splendor_kernel::MeshData;
use splendor_scene::{MaterialDef, SceneDocument};

pub const EXPORTER_VERSION: &str = "0.1.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ExportFormat {
    Glb,
    Stl,
    Obj,
    Step,
    #[serde(alias = "usda")]
    Usd,
    Iges,
    Fbx,
    #[serde(rename = "3mf")]
    ThreeMf,
}

impl ExportFormat {
    pub fn parse_str(s: &str) -> Result<Self, SplendorError> {
        match s.trim().to_ascii_lowercase().as_str() {
            "glb" | "gltf" => Ok(Self::Glb),
            "stl" => Ok(Self::Stl),
            "obj" => Ok(Self::Obj),
            "step" | "stp" => Ok(Self::Step),
            "usd" | "usda" => Ok(Self::Usd),
            "3mf" => Ok(Self::ThreeMf),
            "iges" | "igs" => Ok(Self::Iges),
            "fbx" => Ok(Self::Fbx),
            other => Err(SplendorError::unsupported(format!(
                "Export format '{other}' is not recognized."
            ))),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Glb => "glb",
            Self::Stl => "stl",
            Self::Obj => "obj",
            Self::Step => "step",
            Self::Usd => "usda",
            Self::ThreeMf => "3mf",
            Self::Iges => "iges",
            Self::Fbx => "fbx",
        }
    }

    pub fn media_type(self) -> &'static str {
        match self {
            Self::Glb => "model/gltf-binary",
            Self::Stl => "model/stl",
            Self::Obj => "model/obj",
            Self::Step => "application/step",
            Self::Usd => "model/vnd.usda",
            Self::ThreeMf => "model/3mf",
            Self::Iges => "model/iges",
            Self::Fbx => "application/octet-stream",
        }
    }

    pub fn is_supported(self) -> bool {
        matches!(
            self,
            Self::Glb
                | Self::Stl
                | Self::Obj
                | Self::Step
                | Self::Iges
                | Self::Fbx
                | Self::Usd
                | Self::ThreeMf
        )
    }
}

/// Input part payload for scene export.
pub struct ExportablePart {
    pub entity_id: String,
    pub name: String,
    pub parent_id: Option<String>,
    pub tags: Vec<String>,
    pub local_mesh: Option<MeshData>,
    pub world_mesh: Option<MeshData>,
    pub source_representation: Option<RepresentationFamily>,
    pub material_id: Option<String>,
}

/// Persisted metadata for an exported artifact (`Section 13`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExportArtifactMetadata {
    pub export_id: String,
    pub scene_id: String,
    pub scene_version: String,
    pub format: ExportFormat,
    pub exporter_version: String,
    pub created_at: DateTime<Utc>,
    pub relative_path: String,
    pub media_type: String,
    pub size_bytes: u64,
    pub sha256: String,
    pub length_unit: String,
    pub coordinate_up_axis: String,
    pub preserved_features: Vec<String>,
    pub conversion_limitations: Vec<String>,
    pub verified: bool,
}

/// Verification report produced by independently parsing & inspecting exported bytes (`export.verify`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ExportVerificationReport {
    pub export_id: String,
    pub format: ExportFormat,
    pub valid: bool,
    pub sha256_matches: bool,
    pub computed_sha256: String,
    pub size_bytes: u64,
    pub parsed_node_or_solid_count: usize,
    pub parsed_triangle_count: usize,
    pub preserved_entity_ids: Vec<String>,
    pub diagnostics: Vec<String>,
}

/// Export a scene and its tessellated parts into raw bytes + metadata, then run round-trip verification.
pub fn serialize_export(
    scene: &SceneDocument,
    parts: &[ExportablePart],
    format: ExportFormat,
) -> Result<(Vec<u8>, Vec<String>, Vec<String>), SplendorError> {
    if !format.is_supported() {
        return Err(SplendorError::unsupported(format!(
            "Export format '{}' is not implemented in Splendor exporter v{EXPORTER_VERSION}. Supported formats: glb, stl, obj, step, iges, fbx, usda, 3mf.",
            format.extension()
        )));
    }

    for part in parts {
        for mesh in [part.local_mesh.as_ref(), part.world_mesh.as_ref()]
            .into_iter()
            .flatten()
        {
            if mesh.positions.len() > 500_000
                || mesh.indices.len() > 1_000_000
                || mesh
                    .positions
                    .iter()
                    .flatten()
                    .any(|x| !x.is_finite() || x.abs() > f32::MAX as f64)
                || mesh
                    .indices
                    .iter()
                    .flatten()
                    .any(|i| *i as usize >= mesh.positions.len())
            {
                return Err(SplendorError::invalid_argument("Export mesh has invalid indices, nonfinite positions, or exceeds the supported per-part budget"));
            }
        }
    }
    match format {
        ExportFormat::Glb => serialize_glb(scene, parts),
        ExportFormat::Stl => serialize_binary_stl(scene, parts),
        ExportFormat::Obj => serialize_obj(scene, parts),
        ExportFormat::Step
        | ExportFormat::Usd
        | ExportFormat::ThreeMf
        | ExportFormat::Iges
        | ExportFormat::Fbx => exchange::serialize(scene, parts, format),
    }
}

/// Binary glTF 2.0 (`.glb`) serializer preserving node hierarchy, stable `entity_id` in `extras`,
/// local transforms, crisp crease-split normals, UVs, and PBR metallic-roughness materials.
fn serialize_glb(
    scene: &SceneDocument,
    parts: &[ExportablePart],
) -> Result<(Vec<u8>, Vec<String>, Vec<String>), SplendorError> {
    let mut bin_buf: Vec<u8> = Vec::new();
    let mut buffer_views = Vec::new();
    let mut accessors = Vec::new();
    let mut meshes_json = Vec::new();
    let mut materials_json = Vec::new();
    let mut mat_index_map = std::collections::HashMap::new();

    for (idx, (mid, mat)) in scene.materials.iter().enumerate() {
        mat_index_map.insert(mid.clone(), idx);
        materials_json.push(material_to_gltf_json(mat));
    }
    if materials_json.is_empty() {
        let def = MaterialDef::default_neutral();
        mat_index_map.insert(def.id.clone(), 0);
        materials_json.push(material_to_gltf_json(&def));
    }

    // Map entity_id -> node index
    let mut id_to_node_idx = std::collections::HashMap::new();
    for (idx, p) in parts.iter().enumerate() {
        id_to_node_idx.insert(p.entity_id.clone(), idx);
    }

    let mut nodes_json = Vec::with_capacity(parts.len());
    let mut root_nodes = Vec::new();
    let mut any_lossy = false;

    for (idx, p) in parts.iter().enumerate() {
        if p.parent_id
            .as_ref()
            .is_none_or(|pid| !id_to_node_idx.contains_key(pid))
        {
            root_nodes.push(idx);
        }

        let ent = scene.entities.get(&p.entity_id);
        let tf = ent.map(|e| e.local_transform).unwrap_or_default();

        // Child indices
        let children: Vec<usize> = parts
            .iter()
            .enumerate()
            .filter_map(|(c_idx, cp)| {
                if cp.parent_id.as_deref() == Some(p.entity_id.as_str()) {
                    Some(c_idx)
                } else {
                    None
                }
            })
            .collect();

        let mut mesh_idx_opt: Option<usize> = None;
        if let Some(ref raw_mesh) = p.local_mesh {
            if !raw_mesh.positions.is_empty() && !raw_mesh.indices.is_empty() {
                if raw_mesh.conversion_lossy {
                    any_lossy = true;
                }
                let shaded = raw_mesh.with_split_sharp_normals(32.0);
                let n_verts = shaded.positions.len();

                // 1. Positions (VEC3 FLOAT = 5126)
                pad_align4(&mut bin_buf);
                let pos_offset = bin_buf.len();
                let mut min_v = [f32::INFINITY; 3];
                let mut max_v = [f32::NEG_INFINITY; 3];
                for pos in &shaded.positions {
                    let fx = pos[0] as f32;
                    let fy = pos[1] as f32;
                    let fz = pos[2] as f32;
                    min_v[0] = min_v[0].min(fx);
                    min_v[1] = min_v[1].min(fy);
                    min_v[2] = min_v[2].min(fz);
                    max_v[0] = max_v[0].max(fx);
                    max_v[1] = max_v[1].max(fy);
                    max_v[2] = max_v[2].max(fz);
                    bin_buf.extend_from_slice(&fx.to_le_bytes());
                    bin_buf.extend_from_slice(&fy.to_le_bytes());
                    bin_buf.extend_from_slice(&fz.to_le_bytes());
                }
                let pos_len = bin_buf.len() - pos_offset;
                let pos_bv = buffer_views.len();
                buffer_views.push(serde_json::json!({
                    "buffer": 0,
                    "byteOffset": pos_offset,
                    "byteLength": pos_len,
                    "target": 34962
                }));
                let pos_acc = accessors.len();
                accessors.push(serde_json::json!({
                    "bufferView": pos_bv,
                    "componentType": 5126,
                    "count": n_verts,
                    "type": "VEC3",
                    "min": min_v,
                    "max": max_v
                }));

                // 2. Normals (VEC3 FLOAT = 5126)
                pad_align4(&mut bin_buf);
                let norm_offset = bin_buf.len();
                for nrm in &shaded.normals {
                    bin_buf.extend_from_slice(&(nrm[0] as f32).to_le_bytes());
                    bin_buf.extend_from_slice(&(nrm[1] as f32).to_le_bytes());
                    bin_buf.extend_from_slice(&(nrm[2] as f32).to_le_bytes());
                }
                let norm_len = bin_buf.len() - norm_offset;
                let norm_bv = buffer_views.len();
                buffer_views.push(serde_json::json!({
                    "buffer": 0,
                    "byteOffset": norm_offset,
                    "byteLength": norm_len,
                    "target": 34962
                }));
                let norm_acc = accessors.len();
                accessors.push(serde_json::json!({
                    "bufferView": norm_bv,
                    "componentType": 5126,
                    "count": n_verts,
                    "type": "VEC3"
                }));

                // 3. TEXCOORD_0 (VEC2 FLOAT = 5126)
                pad_align4(&mut bin_buf);
                let uv_offset = bin_buf.len();
                for uv in &shaded.uvs {
                    bin_buf.extend_from_slice(&(uv[0] as f32).to_le_bytes());
                    bin_buf.extend_from_slice(&(uv[1] as f32).to_le_bytes());
                }
                let uv_len = bin_buf.len() - uv_offset;
                let uv_bv = buffer_views.len();
                buffer_views.push(serde_json::json!({
                    "buffer": 0,
                    "byteOffset": uv_offset,
                    "byteLength": uv_len,
                    "target": 34962
                }));
                let uv_acc = accessors.len();
                accessors.push(serde_json::json!({
                    "bufferView": uv_bv,
                    "componentType": 5126,
                    "count": n_verts,
                    "type": "VEC2"
                }));

                // 4. Indices (SCALAR UNSIGNED_INT = 5125)
                pad_align4(&mut bin_buf);
                let idx_offset = bin_buf.len();
                let n_indices = shaded.indices.len() * 3;
                for tri in &shaded.indices {
                    bin_buf.extend_from_slice(&tri[0].to_le_bytes());
                    bin_buf.extend_from_slice(&tri[1].to_le_bytes());
                    bin_buf.extend_from_slice(&tri[2].to_le_bytes());
                }
                let idx_len = bin_buf.len() - idx_offset;
                let idx_bv = buffer_views.len();
                buffer_views.push(serde_json::json!({
                    "buffer": 0,
                    "byteOffset": idx_offset,
                    "byteLength": idx_len,
                    "target": 34963
                }));
                let idx_acc = accessors.len();
                accessors.push(serde_json::json!({
                    "bufferView": idx_bv,
                    "componentType": 5125,
                    "count": n_indices,
                    "type": "SCALAR"
                }));

                let mat_idx = p
                    .material_id
                    .as_ref()
                    .and_then(|m| mat_index_map.get(m).copied())
                    .unwrap_or(0);

                let m_idx = meshes_json.len();
                meshes_json.push(serde_json::json!({
                    "name": p.name,
                    "primitives": [{
                        "attributes": {
                            "POSITION": pos_acc,
                            "NORMAL": norm_acc,
                            "TEXCOORD_0": uv_acc
                        },
                        "indices": idx_acc,
                        "material": mat_idx,
                        "mode": 4
                    }]
                }));
                mesh_idx_opt = Some(m_idx);
            }
        }

        let mut node_obj = serde_json::Map::new();
        node_obj.insert("name".into(), serde_json::json!(p.entity_id));
        node_obj.insert("translation".into(), serde_json::json!(tf.translation));
        node_obj.insert("rotation".into(), serde_json::json!(tf.rotation));
        node_obj.insert("scale".into(), serde_json::json!(tf.scale));
        if let Some(mi) = mesh_idx_opt {
            node_obj.insert("mesh".into(), serde_json::json!(mi));
        }
        if !children.is_empty() {
            node_obj.insert("children".into(), serde_json::json!(children));
        }
        node_obj.insert(
            "extras".into(),
            serde_json::json!({
                "entity_id": p.entity_id,
                "display_name": p.name,
                "tags": p.tags,
                "source_representation": p.source_representation,
            }),
        );
        nodes_json.push(serde_json::Value::Object(node_obj));
    }

    // glTF mandates meters and +Y up; canonical Splendor documents stay in their declared frame.
    if scene.coordinates.up_axis.as_str() != "+Z" {
        return Err(SplendorError::unsupported(
            "GLB export currently requires canonical +Z-up coordinates",
        ));
    }
    let basis_node = nodes_json.len();
    let q = std::f64::consts::FRAC_1_SQRT_2;
    let meters_per_unit = scene.units.length.to_mm_factor() * 1e-3;
    nodes_json.push(serde_json::json!({
        "name": "Splendor_coordinate_basis",
        "rotation": [-q, 0.0, 0.0, q],
        "scale": [meters_per_unit, meters_per_unit, meters_per_unit],
        "children": root_nodes
    }));
    root_nodes = vec![basis_node];

    // Pad binary buffer to 4-byte boundary per glTF 2.0 spec
    pad_align4(&mut bin_buf);

    let mut gltf_root = serde_json::Map::new();
    gltf_root.insert(
        "asset".into(),
        serde_json::json!({
            "version": "2.0",
            "generator": format!("Splendor Headless Exporter v{EXPORTER_VERSION}"),
            "extras": {
                "scene_id": scene.scene_id,
                "scene_version": scene.version_id,
                "units": scene.units,
                "coordinates": scene.coordinates,
            }
        }),
    );
    gltf_root.insert("scene".into(), serde_json::json!(0));
    gltf_root.insert(
        "scenes".into(),
        serde_json::json!([{
            "name": scene.name,
            "nodes": root_nodes
        }]),
    );
    gltf_root.insert("nodes".into(), serde_json::Value::Array(nodes_json));
    gltf_root.insert("materials".into(), serde_json::Value::Array(materials_json));
    if !meshes_json.is_empty() {
        gltf_root.insert("meshes".into(), serde_json::Value::Array(meshes_json));
        gltf_root.insert("accessors".into(), serde_json::Value::Array(accessors));
        gltf_root.insert("bufferViews".into(), serde_json::Value::Array(buffer_views));
        gltf_root.insert(
            "buffers".into(),
            serde_json::json!([{ "byteLength": bin_buf.len() }]),
        );
    }

    let mut json_bytes = serde_json::to_vec(&serde_json::Value::Object(gltf_root))
        .map_err(|e| SplendorError::internal(format!("GLB JSON serialization failed: {e}")))?;
    while json_bytes.len() % 4 != 0 {
        json_bytes.push(b' ');
    }

    let has_bin = !bin_buf.is_empty();
    let total_len = 12 + 8 + json_bytes.len() + if has_bin { 8 + bin_buf.len() } else { 0 };

    let mut glb = Vec::with_capacity(total_len);
    glb.extend_from_slice(b"glTF"); // magic 0x46546C67
    glb.extend_from_slice(&2u32.to_le_bytes()); // version 2
    glb.extend_from_slice(&(total_len as u32).to_le_bytes());

    // Chunk 0: JSON (0x4E4F534A)
    glb.extend_from_slice(&(json_bytes.len() as u32).to_le_bytes());
    glb.extend_from_slice(&0x4E4F534Au32.to_le_bytes());
    glb.extend_from_slice(&json_bytes);

    // Chunk 1: BIN (0x004E4942)
    if has_bin {
        glb.extend_from_slice(&(bin_buf.len() as u32).to_le_bytes());
        glb.extend_from_slice(&0x004E4942u32.to_le_bytes());
        glb.extend_from_slice(&bin_buf);
    }

    let preserved = vec![
        "entity_hierarchy".to_string(),
        "stable_entity_ids".to_string(),
        "local_transforms".to_string(),
        "pbr_materials".to_string(),
        "normals_and_uvs".to_string(),
    ];
    let mut limitations = vec![
        "GLB stores tessellated f32 triangle meshes; exact parametric CAD feature history remains in the canonical Splendor scene.".to_string(),
    ];
    if any_lossy {
        limitations.push(
            "One or more B-Rep or SDF solids were tessellated into triangles within configured chord/grid tolerances.".to_string(),
        );
    }

    Ok((glb, preserved, limitations))
}

fn material_to_gltf_json(mat: &MaterialDef) -> serde_json::Value {
    serde_json::json!({
        "name": mat.name,
        "pbrMetallicRoughness": {
            "baseColorFactor": mat.base_color,
            "metallicFactor": mat.metallic.clamp(0.0, 1.0),
            "roughnessFactor": mat.roughness.clamp(0.0, 1.0)
        },
        "emissiveFactor": mat.emissive,
        "alphaMode": mat.alpha_mode,
        "doubleSided": mat.alpha_mode == "BLEND",
        "extras": {
            "material_id": mat.id,
            "density_kg_m3": mat.density_kg_m3
        }
    })
}

fn pad_align4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

/// Binary STL serializer (`80-byte header + u32 tri_count + 50 bytes/tri`).
fn serialize_binary_stl(
    scene: &SceneDocument,
    parts: &[ExportablePart],
) -> Result<(Vec<u8>, Vec<String>, Vec<String>), SplendorError> {
    let total_tris: usize = parts
        .iter()
        .filter_map(|p| p.world_mesh.as_ref().map(|m| m.indices.len()))
        .sum();
    let mut out = Vec::with_capacity(84 + total_tris * 50);

    let header_str = format!(
        "Splendor STL | {} @ {} | unit={}",
        scene.scene_id,
        scene.version_id,
        scene.units.length.as_str()
    );
    let mut header = [0u8; 80];
    let copy_len = header_str.len().min(80);
    header[..copy_len].copy_from_slice(&header_str.as_bytes()[..copy_len]);
    out.extend_from_slice(&header);
    out.extend_from_slice(&(total_tris as u32).to_le_bytes());

    for p in parts {
        if let Some(ref m) = p.world_mesh {
            for tri in &m.indices {
                let p0 = glam::DVec3::from_array(m.positions[tri[0] as usize]);
                let p1 = glam::DVec3::from_array(m.positions[tri[1] as usize]);
                let p2 = glam::DVec3::from_array(m.positions[tri[2] as usize]);
                let n = (p1 - p0).cross(p2 - p0).normalize_or_zero();
                for v in [n, p0, p1, p2] {
                    out.extend_from_slice(&(v.x as f32).to_le_bytes());
                    out.extend_from_slice(&(v.y as f32).to_le_bytes());
                    out.extend_from_slice(&(v.z as f32).to_le_bytes());
                }
                out.extend_from_slice(&0u16.to_le_bytes());
            }
        }
    }

    Ok((
        out,
        vec!["world_space_triangle_soup".into()],
        vec![
            "Binary STL does not preserve part hierarchy, stable entity IDs, materials, or standardized physical units.".into(),
        ],
    ))
}

/// Wavefront OBJ serializer preserving named objects (`o <entity_id>`).
fn serialize_obj(
    scene: &SceneDocument,
    parts: &[ExportablePart],
) -> Result<(Vec<u8>, Vec<String>, Vec<String>), SplendorError> {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(
        &mut out,
        "# Splendor OBJ Export | scene={} version={} unit={}",
        scene.scene_id,
        scene.version_id,
        scene.units.length.as_str()
    );
    let mut v_offset = 1u32;
    for p in parts {
        if let Some(ref m) = p.world_mesh {
            if m.positions.is_empty() {
                continue;
            }
            let _ = writeln!(&mut out, "o {}", p.entity_id);
            for pos in &m.positions {
                let _ = writeln!(&mut out, "v {:.6} {:.6} {:.6}", pos[0], pos[1], pos[2]);
            }
            for nrm in &m.normals {
                let _ = writeln!(&mut out, "vn {:.6} {:.6} {:.6}", nrm[0], nrm[1], nrm[2]);
            }
            for tri in &m.indices {
                let (a, b, c) = (tri[0] + v_offset, tri[1] + v_offset, tri[2] + v_offset);
                let _ = writeln!(&mut out, "f {a}//{a} {b}//{b} {c}//{c}");
            }
            v_offset += m.positions.len() as u32;
        }
    }
    Ok((
        out.into_bytes(),
        vec!["named_part_groups".into(), "normals".into()],
        vec!["OBJ stores tessellated polygon meshes without parametric CAD history.".into()],
    ))
}

/// Independently reopen and validate exported artifact bytes (`Section 13`, `export.verify`).
pub fn verify_exported_bytes(
    export_id: &str,
    format: ExportFormat,
    bytes: &[u8],
    expected_sha256: &str,
) -> ExportVerificationReport {
    let computed_sha256 = sha256_hex(bytes);
    let sha256_matches = computed_sha256.eq_ignore_ascii_case(expected_sha256);
    let mut diagnostics = Vec::new();
    let mut valid = sha256_matches && !bytes.is_empty();
    let mut parsed_nodes = 0usize;
    let mut parsed_tris = 0usize;
    let mut preserved_ids = Vec::new();

    match format {
        ExportFormat::Glb => {
            if bytes.len() < 20 || &bytes[0..4] != b"glTF" {
                valid = false;
                diagnostics.push("Invalid GLB magic header.".into());
            } else {
                let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
                let declared_len = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
                let json_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
                let chunk_type = u32::from_le_bytes(bytes[16..20].try_into().unwrap());
                if version != 2 || declared_len != bytes.len() || chunk_type != 0x4E4F534A {
                    valid = false;
                    diagnostics.push("GLB header length or JSON chunk tag mismatch.".into());
                } else if 20 + json_len <= bytes.len() {
                    match serde_json::from_slice::<serde_json::Value>(&bytes[20..20 + json_len]) {
                        Ok(doc) => {
                            if let Err(reason) = validate_glb_buffers(&doc, bytes, 20 + json_len) {
                                valid = false;
                                diagnostics.push(reason);
                            }
                            if let Some(nodes) = doc.get("nodes").and_then(|n| n.as_array()) {
                                parsed_nodes = nodes.len();
                                for n in nodes {
                                    if let Some(eid) = n
                                        .get("extras")
                                        .and_then(|e| e.get("entity_id"))
                                        .and_then(|s| s.as_str())
                                    {
                                        preserved_ids.push(eid.to_string());
                                    }
                                }
                            }
                            if let Some(accs) = doc.get("accessors").and_then(|a| a.as_array()) {
                                for acc in accs {
                                    if acc.get("type").and_then(|t| t.as_str()) == Some("SCALAR") {
                                        if let Some(c) = acc.get("count").and_then(|c| c.as_u64()) {
                                            parsed_tris += (c as usize) / 3;
                                        }
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            valid = false;
                            diagnostics.push(format!("GLB JSON parse error: {e}"));
                        }
                    }
                } else {
                    valid = false;
                    diagnostics.push("GLB JSON chunk overflows file length.".into());
                }
            }
        }
        ExportFormat::Stl => {
            if bytes.len() < 84 {
                valid = false;
                diagnostics.push("Binary STL shorter than 84-byte minimum header.".into());
            } else {
                let tri_cnt = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
                if bytes.len() != 84 + tri_cnt * 50 {
                    valid = false;
                    diagnostics
                        .push("Binary STL byte length does not match 84 + 50 * tri_count.".into());
                } else {
                    parsed_nodes = 1;
                    parsed_tris = tri_cnt;
                }
            }
        }
        ExportFormat::Obj => {
            if let Ok(text) = std::str::from_utf8(bytes) {
                for line in text.lines() {
                    if let Some(rest) = line.strip_prefix("o ") {
                        parsed_nodes += 1;
                        preserved_ids.push(rest.trim().to_string());
                    } else if line.starts_with("f ") {
                        parsed_tris += 1;
                    }
                }
            } else {
                valid = false;
                diagnostics.push("OBJ is not valid UTF-8.".into());
            }
        }
        ExportFormat::Step
        | ExportFormat::Usd
        | ExportFormat::ThreeMf
        | ExportFormat::Iges
        | ExportFormat::Fbx => match exchange::verify(format, bytes) {
            Ok((nodes, triangles)) => {
                parsed_nodes = nodes;
                parsed_tris = triangles;
            }
            Err(reason) => {
                valid = false;
                diagnostics.push(reason);
            }
        },
    }

    ExportVerificationReport {
        export_id: export_id.to_string(),
        format,
        valid,
        sha256_matches,
        computed_sha256,
        size_bytes: bytes.len() as u64,
        parsed_node_or_solid_count: parsed_nodes,
        parsed_triangle_count: parsed_tris,
        preserved_entity_ids: preserved_ids,
        diagnostics,
    }
}

// A separate parser checks the generated binary buffer/accessor relationships.
fn validate_glb_buffers(
    doc: &serde_json::Value,
    bytes: &[u8],
    bin_header: usize,
) -> Result<(), String> {
    let buffers = doc.get("buffers").and_then(|v| v.as_array());
    if buffers.is_none() {
        return Ok(());
    }
    if bin_header
        .checked_add(8)
        .is_none_or(|end| end > bytes.len())
    {
        return Err("Missing binary chunk".into());
    }
    let len = u32::from_le_bytes(bytes[bin_header..bin_header + 4].try_into().unwrap()) as usize;
    let tag = u32::from_le_bytes(bytes[bin_header + 4..bin_header + 8].try_into().unwrap());
    if tag != 0x004e4942 || bin_header + 8 + len != bytes.len() || !len.is_multiple_of(4) {
        return Err("Invalid BIN chunk length/tag/alignment".into());
    }
    let declared = doc["buffers"][0]["byteLength"]
        .as_u64()
        .ok_or("Missing buffer length")? as usize;
    if declared > len {
        return Err("Declared buffer exceeds BIN chunk".into());
    }
    let views = doc["bufferViews"]
        .as_array()
        .ok_or("Missing buffer views")?;
    for view in views {
        if view["buffer"].as_u64() != Some(0) {
            return Err("Invalid buffer reference".into());
        }
        let offset = view["byteOffset"].as_u64().unwrap_or(0) as usize;
        let length = view["byteLength"]
            .as_u64()
            .ok_or("Missing bufferView length")? as usize;
        if offset.checked_add(length).is_none_or(|end| end > declared) || !offset.is_multiple_of(4)
        {
            return Err("Buffer view overflow or alignment error".into());
        }
    }
    let accs = doc["accessors"].as_array().ok_or("Missing accessors")?;
    for acc in accs {
        let view = views
            .get(acc["bufferView"].as_u64().ok_or("Missing accessor view")? as usize)
            .ok_or("Invalid accessor view")?;
        let component_size: usize = match acc["componentType"].as_u64() {
            Some(5126) | Some(5125) => 4,
            _ => return Err("Unsupported accessor component type".into()),
        };
        let dimensions: usize = match acc["type"].as_str() {
            Some("VEC3") => 3,
            Some("VEC2") => 2,
            Some("SCALAR") => 1,
            _ => return Err("Invalid accessor type".into()),
        };
        let count = acc["count"].as_u64().ok_or("Missing accessor count")? as usize;
        let size = count
            .checked_mul(component_size * dimensions)
            .ok_or("Accessor count overflow")?;
        if size > view["byteLength"].as_u64().unwrap_or(0) as usize {
            return Err("Accessor exceeds buffer view".into());
        }
    }
    for mesh in doc["meshes"].as_array().ok_or("Missing meshes")? {
        for primitive in mesh["primitives"].as_array().ok_or("Missing primitives")? {
            let pos = accs
                .get(
                    primitive["attributes"]["POSITION"]
                        .as_u64()
                        .ok_or("Missing positions")? as usize,
                )
                .ok_or("Invalid positions accessor")?;
            let idx = accs
                .get(primitive["indices"].as_u64().ok_or("Missing indices")? as usize)
                .ok_or("Invalid indices accessor")?;
            let vertex_count = pos["count"].as_u64().unwrap_or(0);
            let view = &views[idx["bufferView"].as_u64().unwrap() as usize];
            let base = bin_header + 8 + view["byteOffset"].as_u64().unwrap_or(0) as usize;
            let count = idx["count"].as_u64().unwrap_or(0) as usize;
            if !count.is_multiple_of(3) {
                return Err("Triangle index count is not divisible by three".into());
            }
            for k in 0..count {
                let offset = base + k * 4;
                let value = u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap());
                if value as u64 >= vertex_count {
                    return Err("Index exceeds POSITION accessor".into());
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use splendor_core::{CoordinateConvention, UnitSystem};

    #[test]
    fn glb_and_stl_round_trip_verification_succeeds() {
        let scene = SceneDocument::new_empty(
            "scene_exp",
            "Export Test",
            UnitSystem::default(),
            CoordinateConvention::default(),
        );
        let mesh = MeshData {
            positions: vec![
                [0.0, 0.0, 0.0],
                [10.0, 0.0, 0.0],
                [10.0, 10.0, 0.0],
                [0.0, 10.0, 0.0],
            ],
            normals: vec![[0.0, 0.0, 1.0]; 4],
            uvs: vec![[0.0, 0.0]; 4],
            indices: vec![[0, 1, 2], [0, 2, 3]],
            face_groups: vec![1, 1],
            conversion_lossy: false,
            source_representation: Some(RepresentationFamily::Mesh),
        };
        let parts = vec![ExportablePart {
            entity_id: "part_plate".into(),
            name: "Base Plate".into(),
            parent_id: None,
            tags: vec!["plate".into()],
            local_mesh: Some(mesh.clone()),
            world_mesh: Some(mesh),
            source_representation: Some(RepresentationFamily::Mesh),
            material_id: None,
        }];

        let (glb, _, _) = serialize_export(&scene, &parts, ExportFormat::Glb).unwrap();
        let hash = sha256_hex(&glb);
        let rep = verify_exported_bytes("exp_1", ExportFormat::Glb, &glb, &hash);
        assert!(rep.valid);
        assert_eq!(rep.parsed_node_or_solid_count, 2);
        assert_eq!(rep.parsed_triangle_count, 2);
        assert_eq!(rep.preserved_entity_ids, vec!["part_plate".to_string()]);
        for format in [ExportFormat::Stl, ExportFormat::Obj] {
            let (bytes, _, _) = serialize_export(&scene, &parts, format).unwrap();
            let report = verify_exported_bytes("roundtrip", format, &bytes, &sha256_hex(&bytes));
            assert!(report.valid);
            assert_eq!(report.parsed_triangle_count, 2);
        }
        for format in [ExportFormat::Usd, ExportFormat::Fbx, ExportFormat::Iges] {
            let (bytes, _, _) = serialize_export(&scene, &parts, format).unwrap();
            let report = verify_exported_bytes("mesh", format, &bytes, &sha256_hex(&bytes));
            assert!(report.valid, "{format:?}: {:?}", report.diagnostics);
        }
        // Open plates must not be mislabeled as solid STEP/3MF model objects.
        for format in [ExportFormat::Step, ExportFormat::ThreeMf] {
            assert!(serialize_export(&scene, &parts, format).is_err());
        }
        let mut corrupted = glb;
        let last = corrupted.len() - 1;
        corrupted[last] = 255;
        let report = verify_exported_bytes(
            "corrupt",
            ExportFormat::Glb,
            &corrupted,
            &sha256_hex(&corrupted),
        );
        assert!(report.sha256_matches);
        assert!(
            !report.valid,
            "Structural verification must reject invalid indices even when the file hash matches"
        );
    }
}
