//! Shared version-aware dispatcher for CLI, MCP, and HTTP clients.
use chrono::Utc;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};
use splendor_core::{new_id, sha256_hex, SplendorError, Transform3D};
use splendor_kernel::{
    BooleanOperation, GeometryHandle, GeometryKernel, GeometryPayload, MeshData, PrimitiveSpec,
};
use splendor_kernel_brep::{
    TopologyReference, TopologyScope, TopologySelector, TruckBrepKernel, TRUCK_BACKEND,
    TRUCK_VERSION,
};
use splendor_kernel_mesh::ManifoldMeshKernel;
use splendor_protocol::{normalize_tool_invocation, ToolRequestEnvelope, ToolResponseEnvelope};
use splendor_scene::*;
use splendor_security::ResourceLimits;
use splendor_storage::*;
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

pub struct Engine {
    pub store: Arc<SplendorStore>,
    pub limits: ResourceLimits,
    gate: Mutex<()>,
    pub jobs: splendor_jobs::JobScheduler,
    kernel: ManifoldMeshKernel,
    brep: TruckBrepKernel,
}
fn arg<T: DeserializeOwned>(p: &Value, key: &str) -> Result<T, SplendorError> {
    serde_json::from_value(
        p.get(key)
            .cloned()
            .ok_or_else(|| SplendorError::invalid_argument(format!("Missing '{key}'")))?,
    )
    .map_err(|e| SplendorError::invalid_argument(format!("{key}: {e}")))
}
fn encode<T: serde::Serialize>(v: T) -> Result<Value, SplendorError> {
    serde_json::to_value(v).map_err(|e| SplendorError::internal(e.to_string()))
}
impl Engine {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, SplendorError> {
        let store = Arc::new(SplendorStore::open(root)?);
        let limits = ResourceLimits::default();
        let jobs = splendor_jobs::JobScheduler::new(store.clone(), limits.clone());
        Ok(Self {
            store,
            limits,
            jobs,
            gate: Mutex::new(()),
            kernel: ManifoldMeshKernel::new(),
            brep: TruckBrepKernel,
        })
    }
    pub fn invoke(&self, name: &str, args: Value) -> ToolResponseEnvelope {
        let env = args
            .as_object()
            .cloned()
            .ok_or_else(|| SplendorError::invalid_argument("Arguments must be an object"))
            .and_then(|a| normalize_tool_invocation(name, a));
        match env {
            Err(e) => ToolResponseEnvelope::from_error("invalid_request", e),
            Ok(env) => self
                .execute(&env)
                .unwrap_or_else(|e| ToolResponseEnvelope::from_error(env.request_id, e)),
        }
    }
    pub fn scene(&self, id: &str, branch: &str) -> Result<SceneDocument, SplendorError> {
        let b = self.store.get_branch(id, branch)?;
        self.store.load_scene_version(id, &b.head_version_id)
    }
    fn geometry(&self, doc: &SceneDocument, id: &str) -> Result<GeometryHandle, SplendorError> {
        let e = doc
            .entities
            .get(id)
            .ok_or_else(|| SplendorError::entity_not_found(id))?;
        let r = e
            .authoritative_geometry()
            .ok_or_else(|| SplendorError::invalid_argument("Entity has no geometry"))?;
        self.store
            .load_geometry(&r.resource_id)?
            .ok_or_else(|| SplendorError::internal("Missing geometry"))
    }
    fn kernel_for(&self, h: &GeometryHandle) -> Result<&dyn GeometryKernel, SplendorError> {
        match &h.payload {
            GeometryPayload::Mesh { .. }
                if h.backend_name == splendor_kernel_mesh::MESH_BACKEND_NAME =>
            {
                Ok(&self.kernel)
            }
            GeometryPayload::BrepSolid { .. } if h.backend_name == TRUCK_BACKEND => Ok(&self.brep),
            _ => Err(SplendorError::unsupported(
                "No exposed adapter for this payload/backend; legacy recipe is not genuine B-Rep",
            )),
        }
    }
    pub fn parts(
        &self,
        doc: &SceneDocument,
    ) -> Result<Vec<splendor_export::ExportablePart>, SplendorError> {
        let mut parts = vec![];
        for (id, e) in &doc.entities {
            if !e.visible {
                continue;
            }
            let local = if e.authoritative_geometry().is_some() {
                Some(
                    self.kernel_for(&self.geometry(doc, id)?)?
                        .tessellate(&self.geometry(doc, id)?, Default::default())
                        .map_err(|e| e.into_splendor_error("mesh"))?,
                )
            } else {
                None
            };
            let world = local
                .as_ref()
                .map(|m| doc.world_transform(id).map(|tf| m.transformed(&tf)))
                .transpose()?;
            parts.push(splendor_export::ExportablePart {
                entity_id: id.clone(),
                name: e.name.clone(),
                parent_id: e.parent_id.clone(),
                tags: e.tags.clone(),
                local_mesh: local,
                world_mesh: world,
                source_representation: e.authoritative_geometry().map(|r| r.representation),
                material_id: e.material_refs.first().cloned(),
            });
        }
        Ok(parts)
    }
    fn meshes(&self, doc: &SceneDocument) -> Result<Vec<(String, MeshData)>, SplendorError> {
        Ok(self
            .parts(doc)?
            .into_iter()
            .filter_map(|p| p.world_mesh.map(|m| (p.entity_id, m)))
            .collect())
    }
    fn attach(
        &self,
        doc: &mut SceneDocument,
        id: &str,
        g: &GeometryHandle,
        persist: bool,
    ) -> Result<(), SplendorError> {
        let info = self
            .kernel_for(g)?
            .inspect(g)
            .map_err(|e| e.into_splendor_error("mesh"))?;
        self.limits
            .check_mesh_budget(info.vertex_count, info.triangle_count)?;
        if persist {
            self.store.store_geometry(g)?;
        }
        let e = doc
            .entities
            .get_mut(id)
            .ok_or_else(|| SplendorError::entity_not_found(id))?;
        e.local_bounds = Some(info.bounds);
        e.geometry_refs = vec![GeometryRef {
            resource_id: g.resource_id.clone(),
            content_hash: g.content_hash.clone(),
            representation: g.representation(),
            backend: g.backend_name.clone(),
            backend_version: g.backend_version.clone(),
            authoritative: true,
            conversion_lossy: false,
        }];
        Ok(())
    }
    fn execute(&self, env: &ToolRequestEnvelope) -> Result<ToolResponseEnvelope, SplendorError> {
        env.validate()?;
        let _gate = self
            .gate
            .lock()
            .map_err(|_| SplendorError::internal("Poisoned engine lock"))?;
        let hash = sha256_hex(
            &serde_json::to_vec(env).map_err(|e| SplendorError::internal(e.to_string()))?,
        );
        if let Some(cached) = self.store.check_idempotency(&env.request_id, &hash)? {
            return serde_json::from_value(cached)
                .map_err(|e| SplendorError::storage(e.to_string()));
        }
        let name = env.operation.tool_name.as_str();
        let p = Value::Object(env.operation.parameters.clone());
        let persist = env.dry_run != Some(true);
        let mut response = ToolResponseEnvelope::ok(&env.request_id, Value::Null);
        let data = match name {
            "system.capabilities" => {
                json!({"kernels": [self.kernel.capabilities(), self.brep.capabilities()], "unexposed_experimental_kernels": [splendor_kernel_sdf::ImplicitSdfKernel::new().capabilities()], "export_formats": ["glb", "stl", "obj", "step", "iges", "fbx", "usda", "3mf"], "experimental_representations": ["brep", "sdf"], "limits": self.limits})
            }
            "scene.list" => encode(self.store.list_scenes()?)?,
            "jobs.list" => encode(
                self.store
                    .list_jobs(p.get("scene_id").and_then(Value::as_str))?,
            )?,
            "jobs.get" => encode(self.store.get_job(&arg::<String>(&p, "job_id")?)?)?,
            "jobs.cancel" => encode(self.jobs.request_cancel(&arg::<String>(&p, "job_id")?)?)?,
            "export.verify" => {
                let (meta, bytes) = self
                    .store
                    .get_export_metadata(&arg::<String>(&p, "export_id")?)?;
                if meta.exporter_version == TRUCK_VERSION {
                    return Err(SplendorError::unsupported("Native B-Rep STEP requires independent CAD validation; faceted mesh verifier is not applicable"));
                }
                encode(splendor_export::verify_exported_bytes(
                    &meta.export_id,
                    meta.format,
                    &bytes,
                    &meta.sha256,
                ))?
            }
            "scene.create" => {
                let id = p
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .unwrap_or_else(|| new_id("scene"));
                let doc = SceneDocument::new_empty(
                    id,
                    p.get("name").and_then(Value::as_str).unwrap_or("Untitled"),
                    Default::default(),
                    Default::default(),
                );
                if persist {
                    self.store.create_scene(&doc)?;
                }
                response.resulting_scene_version = Some(doc.version_id.clone());
                response.scene_id = Some(doc.scene_id.clone());
                encode(doc)?
            }
            "viewer.bundle.list" => encode(self.store.list_review_bundles()?)?,
            "viewer.annotation.list" => encode(self.store.list_annotations(
                p.get("asset_id").and_then(Value::as_str),
                p.get("scene_version").and_then(Value::as_str),
                None,
            )?)?,
            "viewer.annotation.create" => {
                let ann: ReviewAnnotation = arg(&p, "annotation")?;
                let manifest = self.store.get_review_manifest(&ann.asset_id)?;
                if manifest.scene_version != ann.scene_version
                    || !ann.position.value.iter().all(|v| v.is_finite())
                    || ann.text.is_empty()
                    || ann.text.chars().count() > 4000
                    || ann.position.frame != "world"
                    || ann
                        .entity_id
                        .as_ref()
                        .is_some_and(|id| !manifest.parts.iter().any(|p| &p.entity_id == id))
                {
                    return Err(SplendorError::invalid_argument("Annotation must reference this asset's exact version, world frame, and entity"));
                }
                if let Some(unit) = ann.position.unit.as_deref() {
                    if unit != manifest.units.length.as_str() {
                        return Err(SplendorError::invalid_argument(
                            "Annotation position unit must match the pinned asset length unit",
                        ));
                    }
                }
                if ann.normal.is_some_and(|n| {
                    !n.iter().all(|v| v.is_finite()) || n.iter().map(|v| v * v).sum::<f64>() < 1e-20
                }) {
                    return Err(SplendorError::invalid_argument(
                        "Annotation normal must be finite and nonzero",
                    ));
                }
                if persist {
                    self.store.save_annotation(&ann)?;
                }
                encode(ann)?
            }
            _ => {
                let mut doc = self.scene(&env.scene_id, env.effective_branch())?;
                let old = doc.version_id.clone();
                if name.starts_with("geometry.brep.")
                    && doc.units.length != splendor_core::LengthUnit::Mm
                {
                    return Err(SplendorError::unsupported("Initial B-Rep tools require a millimeter scene; no implicit unit reinterpretation"));
                }
                let original_doc = doc.clone();
                let mutates = matches!(
                    name,
                    "geometry.primitive.create"
                        | "geometry.transform"
                        | "geometry.boolean"
                        | "material.assign"
                        | "geometry.brep.primitive.create"
                        | "geometry.brep.extrude"
                        | "geometry.brep.revolve"
                        | "geometry.brep.boolean"
                        | "geometry.brep.feature.rebuild"
                );
                if mutates {
                    let expected = env.expected_scene_version.as_deref().ok_or_else(|| {
                        SplendorError::invalid_argument("Mutation requires expected_scene_version")
                    })?;
                    if expected != old {
                        return Err(SplendorError::version_conflict(
                            expected,
                            &old,
                            env.effective_branch(),
                        ));
                    }
                }
                let result = match name {
                    "scene.inspect" => encode(&doc)?,
                    "scene.bounds" => json!({"bounds": doc.overall_bounds(), "units": doc.units}),
                    "scene.snapshot" => {
                        let snap = SnapshotRecord {
                            snapshot_id: new_id("snapshot"),
                            scene_id: doc.scene_id.clone(),
                            version_id: old.clone(),
                            label: arg(&p, "label")?,
                            created_at: Utc::now(),
                        };
                        if persist {
                            self.store.save_snapshot(&snap)?;
                        }
                        encode(snap)?
                    }
                    "geometry.primitive.create"
                    | "geometry.brep.primitive.create"
                    | "geometry.brep.extrude"
                    | "geometry.brep.revolve" => {
                        let g = match name {
                            "geometry.brep.extrude" => self.brep.extrude(
                                &arg::<Vec<[f64; 2]>>(&p, "points_mm")?,
                                arg(&p, "height_mm")?,
                            ),
                            "geometry.brep.revolve" => {
                                self.brep.revolve(&arg::<Vec<[f64; 2]>>(&p, "points_mm")?)
                            }
                            "geometry.brep.primitive.create" => {
                                self.brep.create_primitive(arg(&p, "spec")?)
                            }
                            _ => self.kernel.create_primitive(arg(&p, "spec")?),
                        }
                        .map_err(|e| e.into_splendor_error(name))?;
                        let id = p
                            .get("entity_id")
                            .and_then(Value::as_str)
                            .map(str::to_owned)
                            .unwrap_or_else(|| new_id("part"));
                        splendor_security::validate_safe_identifier(&id, "entity_id")?;
                        if doc.entities.contains_key(&id) {
                            return Err(SplendorError::invalid_argument("Duplicate entity ID"));
                        }
                        self.limits.check_entity_count(doc.entities.len() + 1)?;
                        let e = SceneEntity {
                            id: id.clone(),
                            name: p.get("name").and_then(Value::as_str).unwrap_or(&id).into(),
                            kind: EntityKind::Part,
                            parent_id: None,
                            child_ids: vec![],
                            tags: p
                                .get("tags")
                                .cloned()
                                .map(serde_json::from_value)
                                .transpose()
                                .map_err(|e| SplendorError::invalid_argument(e.to_string()))?
                                .unwrap_or_default(),
                            local_transform: Transform3D::identity(),
                            local_bounds: None,
                            geometry_refs: vec![],
                            material_refs: vec![],
                            feature_history: vec![FeatureHistoryNode {
                                feature_id: new_id("feature"),
                                operation_type: name.into(),
                                operation_id: env.operation.operation_id.clone(),
                                input_entity_ids: vec![],
                                input_resource_ids: vec![],
                                parameters: p.clone(),
                                backend: g.backend_name.clone(),
                                backend_version: g.backend_version.clone(),
                                output_resource_id: Some(g.resource_id.clone()),
                                valid: true,
                            }],
                            connectors: vec![],
                            provenance_refs: vec![],
                            validation_state: EntityValidationState::NotRun,
                            visible: true,
                            metadata: Default::default(),
                        };
                        doc.entities.insert(id.clone(), e);
                        self.attach(&mut doc, &id, &g, persist)?;
                        response.created_entities.push(id.clone());
                        json!({"entity_id": id})
                    }
                    "geometry.transform" => {
                        let id: String = arg(&p, "entity_id")?;
                        let tf: Transform3D = arg(&p, "transform")?;
                        tf.validate()?;
                        doc.entities
                            .get_mut(&id)
                            .ok_or_else(|| SplendorError::entity_not_found(&id))?
                            .local_transform = tf;
                        response.modified_entities.push(id);
                        json!({})
                    }
                    "geometry.boolean" | "geometry.brep.boolean" => {
                        let lhs: String = arg(&p, "lhs")?;
                        let rhs: String = arg(&p, "rhs")?;
                        if lhs == rhs {
                            return Err(SplendorError::invalid_argument(
                                "Boolean operands must differ",
                            ));
                        }
                        let op: BooleanOperation = arg(&p, "operation")?;
                        let ga = self.geometry(&doc, &lhs)?;
                        let gb = self.geometry(&doc, &rhs)?;
                        let wants_brep = name == "geometry.brep.boolean";
                        if matches!(ga.payload, GeometryPayload::BrepSolid { .. }) != wants_brep
                            || matches!(gb.payload, GeometryPayload::BrepSolid { .. }) != wants_brep
                        {
                            return Err(SplendorError::unsupported("Boolean tool and both operand representations must match; no implicit conversion"));
                        }
                        let kernel = self.kernel_for(&ga)?;
                        let ta = doc.world_transform(&lhs)?;
                        let tb = doc.world_transform(&rhs)?;
                        let a = if ta == Transform3D::identity() {
                            ga.clone()
                        } else {
                            kernel
                                .apply_transform(&ga, &ta)
                                .map_err(|e| e.into_splendor_error(name))?
                        };
                        let b = if tb == Transform3D::identity() {
                            gb.clone()
                        } else {
                            kernel
                                .apply_transform(&gb, &tb)
                                .map_err(|e| e.into_splendor_error(name))?
                        };
                        // Transformed boundary operands are immutable provenance parents,
                        // even if not directly referenced by the final visible entity.
                        if wants_brep && persist {
                            self.store.store_geometry(&a)?;
                            self.store.store_geometry(&b)?;
                        }
                        let tol = if wants_brep {
                            p.get("tolerance_mm")
                                .and_then(Value::as_f64)
                                .unwrap_or(0.05)
                        } else {
                            1e-5
                        };
                        let g = kernel
                            .boolean_operation(op, &a, &b, tol)
                            .map_err(|e| e.into_splendor_error(name))?;
                        self.attach(&mut doc, &lhs, &g, persist)?;
                        doc.entities.get_mut(&lhs).unwrap().local_transform =
                            Transform3D::identity();
                        doc.entities.get_mut(&rhs).unwrap().visible = false;
                        response.modified_entities.extend([lhs, rhs]);
                        json!({"resource_id": g.resource_id})
                    }
                    "geometry.inspect" => {
                        let id: String = arg(&p, "entity_id")?;
                        let g = self.geometry(&doc, &id)?;
                        let inspection = self
                            .kernel_for(&g)?
                            .inspect(&g)
                            .map_err(|e| e.into_splendor_error("inspect"))?;
                        if matches!(g.payload, GeometryPayload::BrepSolid { .. }) {
                            json!({"inspection":inspection,"measurement_method":"tessellated boundary ESTIMATE, not exact CAD integration","validation":self.brep.validate(&g).map_err(|e|e.into_splendor_error("inspect"))?})
                        } else {
                            encode(inspection)?
                        }
                    }
                    "geometry.brep.feature.rebuild" => {
                        let id: String = arg(&p, "entity_id")?;
                        let plan: splendor_kernel_brep::BrepFeaturePlan = arg(&p, "plan")?;
                        let entity = doc
                            .entities
                            .get(&id)
                            .ok_or_else(|| SplendorError::entity_not_found(&id))?;
                        let accepted: Option<splendor_kernel_brep::BrepFeatureHistory> = entity
                            .metadata
                            .get("splendor:brep_feature_history")
                            .cloned()
                            .map(serde_json::from_value)
                            .transpose()
                            .map_err(|e| SplendorError::invalid_argument(e.to_string()))?;
                        let mut stored = std::collections::BTreeMap::new();
                        if let Some(history) = &accepted {
                            for record in history.cache.values() {
                                if let Some(h) = self.store.load_geometry(&record.resource_id)? {
                                    stored.insert(h.resource_id.clone(), h);
                                }
                            }
                        }
                        let candidate = plan
                            .reconstruct(accepted.as_ref(), &stored)
                            .map_err(|e| e.into_splendor_error(name))?;
                        if persist {
                            for h in candidate.geometry.values() {
                                self.store.store_geometry(h)?;
                            }
                        }
                        let output = &candidate.geometry[&plan.output];
                        self.attach(&mut doc, &id, output, persist)?;
                        doc.entities.get_mut(&id).unwrap().metadata.insert(
                            "splendor:brep_feature_history".into(),
                            encode(&candidate.history)?,
                        );
                        response.modified_entities.push(id);
                        json!({"resource_id":output.resource_id,"rebuilt_features":candidate.rebuilt,"reused_features":candidate.reused,"validation":"STRUCTURAL_PASS_GEOMETRIC_PARTIAL"})
                    }
                    "geometry.brep.inspect"
                    | "geometry.brep.validate"
                    | "geometry.brep.mass_properties"
                    | "geometry.brep.topology.query"
                    | "geometry.brep.topology.resolve"
                    | "geometry.brep.topology.lineage"
                    | "geometry.brep.face.inspect"
                    | "geometry.brep.edge.inspect"
                    | "geometry.brep.tessellate"
                    | "geometry.brep.export.step" => {
                        let id: String = arg(&p, "entity_id")?;
                        let g = self.geometry(&doc, &id)?;
                        let tol = p
                            .get("tolerance_mm")
                            .and_then(Value::as_f64)
                            .unwrap_or(0.05);
                        match name {
                            "geometry.brep.validate" => self
                                .brep
                                .validate(&g)
                                .map_err(|e| e.into_splendor_error(name))?,
                            "geometry.brep.topology.query"
                            | "geometry.brep.topology.resolve"
                            | "geometry.brep.topology.lineage" => {
                                let scope = TopologyScope {
                                    scene_id: doc.scene_id.clone(),
                                    entity_id: id.clone(),
                                    scene_version: doc.version_id.clone(),
                                };
                                let topology_operation_id = doc.entities[&id]
                                    .feature_history
                                    .iter()
                                    .rev()
                                    .find(|node| {
                                        node.output_resource_id.as_deref()
                                            == Some(g.resource_id.as_str())
                                    })
                                    .map(|node| node.operation_id.clone())
                                    .unwrap_or_else(|| {
                                        format!("resource-operation:{}", g.resource_id)
                                    });
                                if env
                                    .expected_scene_version
                                    .as_ref()
                                    .is_some_and(|v| v != &doc.version_id)
                                {
                                    return Err(SplendorError::version_conflict(
                                        env.expected_scene_version.as_deref().unwrap(),
                                        &doc.version_id,
                                        env.effective_branch(),
                                    ));
                                }
                                if p.get("expected_resource_id")
                                    .and_then(Value::as_str)
                                    .is_some_and(|r| r != g.resource_id)
                                {
                                    return Err(SplendorError::new(
                                        splendor_core::ErrorCode::StaleTopologyReference,
                                        "Current geometry resource differs from precondition",
                                    ));
                                }
                                let selector: Option<TopologySelector> = p
                                    .get("selector")
                                    .map(|v| {
                                        serde_json::from_value(v.clone()).map_err(|e| {
                                            SplendorError::invalid_argument(e.to_string())
                                        })
                                    })
                                    .transpose()?;
                                if name == "geometry.brep.topology.query" {
                                    if let Some(selector) = selector {
                                        encode(self.brep.select_topology(&g, &scope, &selector)?)?
                                    } else {
                                        let mut raw = self
                                            .brep
                                            .topology_query(&g)
                                            .map_err(|e| e.into_splendor_error(name))?;
                                        raw["descriptors"] = encode(
                                            self.brep.topology_descriptors(&g, &scope, 0.05)?,
                                        )?;
                                        raw["scope"] = encode(scope)?;
                                        raw
                                    }
                                } else if name == "geometry.brep.topology.resolve" {
                                    let reference: TopologyReference = arg(&p, "reference")?;
                                    // Check historical entity binding, not merely existence of a blob.
                                    if reference.scene_id != scope.scene_id
                                        || reference.entity_id != scope.entity_id
                                    {
                                        return Err(SplendorError::new(
                                            splendor_core::ErrorCode::InvalidTopologyReference,
                                            "Reference scene/entity differs",
                                        ));
                                    }
                                    let origin = if reference.resolved_scene_version
                                        == format!("resource:{}", reference.resource_id)
                                    {
                                        self.store.load_geometry(&reference.resource_id)?.ok_or_else(||SplendorError::new(splendor_core::ErrorCode::InvalidTopologyReference,"Origin resource missing"))?
                                    } else {
                                        let historical = self.store.load_scene_version(
                                            &reference.scene_id,
                                            &reference.resolved_scene_version,
                                        )?;
                                        self.geometry(&historical, &reference.entity_id)?
                                    };
                                    let mut resolved = self.brep.resolve_topology(
                                        &origin,
                                        &g,
                                        &scope,
                                        &reference,
                                        selector.as_ref(),
                                    )?;
                                    resolved.lineage.operation_id = topology_operation_id.clone();
                                    encode(resolved)?
                                } else {
                                    let source_id: Option<String> = p
                                        .get("source_resource_id")
                                        .map(|v| {
                                            serde_json::from_value(v.clone()).map_err(|e| {
                                                SplendorError::invalid_argument(e.to_string())
                                            })
                                        })
                                        .transpose()?;
                                    let raw = self
                                        .brep
                                        .topology_query(&g)
                                        .map_err(|e| e.into_splendor_error(name))?;
                                    let parents = raw["parent_resources"].as_array().unwrap();
                                    let ids: Vec<String> = if let Some(source) = source_id {
                                        if source != g.resource_id
                                            && !parents.iter().any(|p| p.as_str() == Some(&source))
                                        {
                                            return Err(SplendorError::new(splendor_core::ErrorCode::InvalidTopologyReference,"Lineage source is not this resource or a direct parent"));
                                        }
                                        vec![source]
                                    } else {
                                        parents
                                            .iter()
                                            .filter_map(|v| v.as_str().map(str::to_owned))
                                            .collect()
                                    };
                                    let mut records = vec![];
                                    for source in ids {
                                        let origin=self.store.load_geometry(&source)?.ok_or_else(||SplendorError::new(splendor_core::ErrorCode::InvalidTopologyReference,"Lineage parent resource missing"))?;
                                        // Parent resource references are resource-scoped records, not falsely issued historical scene bindings.
                                        let parent_scope = TopologyScope {
                                            scene_id: scope.scene_id.clone(),
                                            entity_id: scope.entity_id.clone(),
                                            scene_version: format!(
                                                "resource:{}",
                                                origin.resource_id
                                            ),
                                        };
                                        for descriptor in self.brep.topology_descriptors(
                                            &origin,
                                            &parent_scope,
                                            0.05,
                                        )? {
                                            records.push(self.brep.reference_lineage(
                                                &origin,
                                                &g,
                                                &scope,
                                                &descriptor.reference,
                                            )?);
                                        }
                                    }
                                    let operation_id = topology_operation_id;
                                    for record in &mut records {
                                        record.operation_id = operation_id.clone();
                                    }
                                    if p.get("operation_id")
                                        .and_then(Value::as_str)
                                        .is_some_and(|o| o != operation_id)
                                    {
                                        return Err(SplendorError::invalid_argument(
                                            "Operation ID does not match destination resource",
                                        ));
                                    }
                                    json!({"schema_version":1,"operation_id":operation_id,"destination_resource_id":g.resource_id,"records":records,"history":"No kernel split/merge map; immutable parent provenance only"})
                                }
                            }
                            "geometry.brep.face.inspect" => self
                                .brep
                                .face_inspect(&g, &arg::<String>(&p, "face_id")?)
                                .map_err(|e| e.into_splendor_error(name))?,
                            "geometry.brep.edge.inspect" => self
                                .brep
                                .edge_inspect(&g, &arg::<String>(&p, "edge_id")?)
                                .map_err(|e| e.into_splendor_error(name))?,
                            "geometry.brep.mass_properties" => {
                                self.brep
                                    .mass_properties(&g, tol)
                                    .map_err(|e| e.into_splendor_error(name))?
                            }
                            "geometry.brep.tessellate" => {
                                json!({"mesh":self.brep.tessellate(&g,splendor_kernel::TessellationOptions {chord_tolerance_mm:tol,..Default::default()}).map_err(|e|e.into_splendor_error(name))?,"conversion":self.brep.conversion_report(tol).map_err(|e|e.into_splendor_error(name))?})
                            }
                            "geometry.brep.export.step" => {
                                if !persist {
                                    return Err(SplendorError::unsupported(
                                        "STEP dry-run does not create artifacts",
                                    ));
                                }
                                let world = self
                                    .brep
                                    .apply_transform(&g, &doc.world_transform(&id)?)
                                    .map_err(|e| e.into_splendor_error(name))?;
                                let bytes = self
                                    .brep
                                    .export_step(&world)
                                    .map_err(|e| e.into_splendor_error(name))?;
                                if bytes.len() as u64 > self.limits.max_artifact_bytes {
                                    return Err(SplendorError::invalid_argument(
                                        "STEP exceeds artifact budget",
                                    ));
                                }
                                let export_id = new_id("export");
                                let meta=splendor_export::ExportArtifactMetadata {export_id:export_id.clone(),scene_id:doc.scene_id.clone(),scene_version:doc.version_id.clone(),format:splendor_export::ExportFormat::Step,exporter_version:TRUCK_VERSION.into(),created_at:Utc::now(),relative_path:format!("exports/{export_id}/model.step"),media_type:"model/step".into(),size_bytes:bytes.len() as u64,sha256:sha256_hex(&bytes),length_unit:"mm".into(),coordinate_up_axis:"+Z".into(),preserved_features:vec!["boundary_topology".into(),"parametric_surfaces".into(),format!("source_entity:{id}"),format!("source_resource:{}",g.resource_id)],conversion_limitations:vec!["EXPERIMENTAL native Truck STEP; structural reference audit passed; planar enclosure independently checked in OCCT, not universal solid certification".into(),"Single entity in world coordinates; no materials, assembly or feature history".into()],verified:false};
                                self.store.save_export_artifact(&meta, &bytes)?;
                                encode(meta)?
                            }
                            _ => {
                                json!({"inspection":self.brep.inspect(&g).map_err(|e|e.into_splendor_error(name))?,"validation":self.brep.validate(&g).map_err(|e|e.into_splendor_error(name))?,"measurement_method":"tessellated estimate, not exact CAD integration"})
                            }
                        }
                    }
                    "material.assign" => {
                        let id: String = arg(&p, "entity_id")?;
                        let mat: MaterialDef = arg(&p, "material")?;
                        if !mat
                            .base_color
                            .iter()
                            .chain([&mat.metallic, &mat.roughness])
                            .all(|v| v.is_finite() && (0.0..=1.0).contains(v))
                        {
                            return Err(SplendorError::invalid_argument(
                                "Invalid material factors",
                            ));
                        }
                        doc.entities
                            .get_mut(&id)
                            .ok_or_else(|| SplendorError::entity_not_found(&id))?
                            .material_refs = vec![mat.id.clone()];
                        doc.materials.insert(mat.id.clone(), mat);
                        response.modified_entities.push(id);
                        json!({})
                    }
                    "qa.run" => {
                        let report = splendor_qa::run_qa_suite(
                            &doc,
                            &self.meshes(&doc)?,
                            &Default::default(),
                        );
                        if persist {
                            self.store.save_qa_report(&report)?;
                        }
                        encode(report)?
                    }
                    "qa.submit" if persist => {
                        let meshes = self.meshes(&doc)?;
                        let scene_id = doc.scene_id.clone();
                        let version = doc.version_id.clone();
                        let qa_doc = doc.clone();
                        encode(self.jobs.submit(
                            "qa",
                            scene_id,
                            Some(env.effective_branch().into()),
                            version,
                            env.timeout_ms,
                            move |flag| {
                                if flag.is_cancelled() {
                                    return Err(SplendorError::invalid_argument(
                                        "Cancelled before QA",
                                    ));
                                }
                                encode(splendor_qa::run_qa_suite(
                                    &qa_doc,
                                    &meshes,
                                    &Default::default(),
                                ))
                            },
                        )?)?
                    }
                    "export.create" if persist => {
                        let format = splendor_export::ExportFormat::parse_str(&arg::<String>(
                            &p, "format",
                        )?)?;
                        let has_brep = doc.entities.values().any(|e| {
                            e.authoritative_geometry()
                                .is_some_and(|r| r.backend == TRUCK_BACKEND)
                        });
                        if has_brep
                            && matches!(
                                format,
                                splendor_export::ExportFormat::Step
                                    | splendor_export::ExportFormat::Iges
                            )
                        {
                            return Err(SplendorError::unsupported("Use geometry.brep.export.step for native B-Rep; implicit faceted STEP/IGES from B-Rep is refused"));
                        }
                        let (bytes, preserved_features, mut conversion_limitations) =
                            splendor_export::serialize_export(&doc, &self.parts(&doc)?, format)?;
                        if has_brep {
                            conversion_limitations.push("B-Rep display/export triangulation: Truck, requested 0.05 mm deflection, lossy; angular/UV guarantees unavailable".into());
                        }
                        if bytes.len() as u64 > self.limits.max_artifact_bytes {
                            return Err(SplendorError::invalid_argument(
                                "Export exceeds artifact budget",
                            ));
                        }
                        let id = new_id("export");
                        let hash = sha256_hex(&bytes);
                        let verification =
                            splendor_export::verify_exported_bytes(&id, format, &bytes, &hash);
                        let meta = splendor_export::ExportArtifactMetadata {
                            export_id: id.clone(),
                            scene_id: doc.scene_id.clone(),
                            scene_version: doc.version_id.clone(),
                            format,
                            exporter_version: splendor_export::EXPORTER_VERSION.into(),
                            created_at: Utc::now(),
                            relative_path: format!("exports/{id}/model.{}", format.extension()),
                            media_type: format.media_type().into(),
                            size_bytes: bytes.len() as u64,
                            sha256: hash,
                            length_unit: doc.units.length.as_str().into(),
                            coordinate_up_axis: "+Z".into(),
                            preserved_features,
                            conversion_limitations,
                            verified: verification.valid,
                        };
                        self.store.save_export_artifact(&meta, &bytes)?;
                        encode(meta)?
                    }
                    "viewer.bundle.create" if persist => self.bundle(&doc)?,
                    "scene.diff" => encode(diff_scenes(
                        &self.store.load_scene_version(
                            &doc.scene_id,
                            &arg::<String>(&p, "from_version")?,
                        )?,
                        &doc,
                    ))?,
                    other => {
                        return Err(SplendorError::unsupported(format!(
                            "Tool '{other}' is not implemented"
                        )))
                    }
                };
                response.scene_id = Some(doc.scene_id.clone());
                response.branch_id = Some(env.effective_branch().into());
                response.resulting_scene_version = Some(old.clone());
                if mutates && !response.modified_entities.is_empty() {
                    for id in &response.modified_entities {
                        let Some(e) = doc.entities.get_mut(id) else {
                            continue;
                        };
                        let old = original_doc.entities.get(id);
                        let current = e.authoritative_geometry().cloned();
                        e.feature_history.push(FeatureHistoryNode {
                            feature_id: new_id("feature"),
                            operation_type: name.into(),
                            operation_id: env.operation.operation_id.clone(),
                            input_entity_ids: response.modified_entities.clone(),
                            input_resource_ids: old
                                .and_then(|e| e.authoritative_geometry())
                                .map(|r| vec![r.resource_id.clone()])
                                .unwrap_or_default(),
                            parameters: p.clone(),
                            backend: current
                                .as_ref()
                                .map(|r| r.backend.clone())
                                .unwrap_or_default(),
                            backend_version: current
                                .as_ref()
                                .map(|r| r.backend_version.clone())
                                .unwrap_or_default(),
                            output_resource_id: current.map(|r| r.resource_id),
                            valid: true,
                        });
                    }
                }
                if mutates && persist {
                    doc.version_id = self.store.allocate_next_version_id(&doc.scene_id)?;
                    doc.parent_version_ids = vec![old.clone()];
                    response.resulting_scene_version = Some(doc.version_id.clone());
                    response.data = Some(result);
                    let record = OperationLogRecord {
                        sequence_id: 0,
                        operation_id: env.operation.operation_id.clone(),
                        request_id: env.request_id.clone(),
                        scene_id: doc.scene_id.clone(),
                        branch_id: env.effective_branch().into(),
                        tool_name: name.into(),
                        expected_scene_version: old.clone(),
                        resulting_scene_version: doc.version_id.clone(),
                        seed: env.operation.seed,
                        agent_id: env.agent_id.clone(),
                        parameters: p,
                        backend: "splendor-manifold-mesh".into(),
                        backend_version: "0.19.6".into(),
                        duration_ms: 0,
                        created_at: Utc::now(),
                    };
                    self.store.commit_branch_mutation(
                        env.effective_branch(),
                        &old,
                        &doc,
                        &record,
                        &hash,
                        &encode(&response)?,
                    )?;
                    return Ok(response);
                }
                result
            }
        };
        response.data = Some(data);
        if persist {
            self.store
                .save_idempotency(&env.request_id, &hash, &encode(&response)?)?;
        }
        Ok(response)
    }
    fn bundle(&self, doc: &SceneDocument) -> Result<Value, SplendorError> {
        use splendor_render::*;
        let parts = self.parts(doc)?;
        let (glb, _, _) =
            splendor_export::serialize_export(doc, &parts, splendor_export::ExportFormat::Glb)?;
        let report = splendor_qa::run_qa_suite(doc, &self.meshes(doc)?, &Default::default());
        let render: Vec<_> = parts
            .iter()
            .filter_map(|p| {
                p.world_mesh.as_ref().map(|m| RenderablePart {
                    entity_id: &p.entity_id,
                    name: &p.name,
                    mesh_world: m,
                    base_color: p
                        .material_id
                        .as_ref()
                        .and_then(|id| doc.materials.get(id))
                        .map(|m| m.base_color)
                        .unwrap_or([0.5, 0.6, 0.7, 1.0]),
                })
            })
            .collect();
        let svg = render_contact_sheet_svg(&doc.scene_id, &doc.version_id, &render, 1200, 900);
        let id = new_id("asset");
        let manifest = ReviewManifest {
            manifest_version: "1.0.0".into(),
            asset_id: id.clone(),
            scene_id: doc.scene_id.clone(),
            scene_version: doc.version_id.clone(),
            created_at: Some(Utc::now()),
            units: doc.units.clone(),
            coordinates: doc.coordinates.clone(),
            files: vec![],
            parts: parts
                .iter()
                .map(|p| ManifestPartEntry {
                    entity_id: p.entity_id.clone(),
                    name: p.name.clone(),
                    parent_id: p.parent_id.clone(),
                    tags: p.tags.clone(),
                    bounds: p.world_mesh.as_ref().and_then(|m| m.bounds()),
                    material_ids: p.material_id.iter().cloned().collect(),
                    representation: Some("mesh".into()),
                    dimensions: p
                        .world_mesh
                        .as_ref()
                        .and_then(|m| m.bounds())
                        .map(|b| b.dimensions()),
                    validation_state: None,
                })
                .collect(),
            validation_summary: Some(report.summary),
        };
        let (manifest, _) = self
            .store
            .save_review_bundle(&id, &glb, &report, &svg, manifest)?;
        encode(manifest)
    }
}

/// Flat tool schemas used by MCP discovery. `$defs` from domain types are lifted into the root.
pub fn tool_schema(name: &str) -> Value {
    let mut props = json!({
        "request_id":{"type":"string","minLength":8,"pattern":"^[A-Za-z0-9_-]+$"},
        "scene_id":{"type":"string"}, "branch_id":{"type":"string"},
        "expected_scene_version":{"type":"string"},"dry_run":{"type":"boolean"}
    });
    let mut required: Vec<&str> = vec![];
    let mut defs = serde_json::Map::new();
    let mut put = |key: &'static str, mut schema: Value, needed: bool| {
        if let Some(d) = schema.get_mut("$defs").and_then(Value::as_object_mut) {
            defs.extend(std::mem::take(d));
        }
        props[key] = schema;
        if needed {
            required.push(key);
        }
    };
    let string = || json!({"type":"string","minLength":1});
    match name {
        "jobs.get" | "jobs.cancel" => put("job_id", string(), true),
        "export.verify" => put("export_id", string(), true),
        "export.create" => put(
            "format",
            json!({"enum":["glb","stl","obj","step","iges","fbx","usd","usda","3mf"]}),
            true,
        ),
        "scene.create" => {
            put("id", string(), false);
            put("name", string(), false);
        }
        "scene.snapshot" => put("label", string(), true),
        "scene.diff" => put("from_version", string(), true),
        "geometry.primitive.create" | "geometry.brep.primitive.create" => {
            put("entity_id", string(), false);
            put("name", string(), false);
            put(
                "spec",
                serde_json::to_value(schemars::schema_for!(PrimitiveSpec)).unwrap(),
                true,
            );
        }
        "geometry.transform" => {
            put("entity_id", string(), true);
            put(
                "transform",
                serde_json::to_value(schemars::schema_for!(Transform3D)).unwrap(),
                true,
            );
        }
        "geometry.inspect" => put("entity_id", string(), true),
        "geometry.boolean" | "geometry.brep.boolean" => {
            if name == "geometry.brep.boolean" {
                put(
                    "tolerance_mm",
                    json!({"type":"number","minimum":0.01,"maximum":1.0,"default":0.05}),
                    false,
                );
            }
            put("lhs", string(), true);
            put("rhs", string(), true);
            put(
                "operation",
                json!({"enum":["union","difference","intersection"]}),
                true,
            );
        }
        "geometry.brep.feature.rebuild" => {
            put("entity_id", string(), true);
            put(
                "plan",
                serde_json::to_value(schemars::schema_for!(splendor_kernel_brep::BrepFeaturePlan))
                    .unwrap(),
                true,
            );
        }
        "geometry.brep.extrude" | "geometry.brep.revolve" => {
            put(
                "points_mm",
                json!({"type":"array","minItems":3,"maxItems":256,"items":{"type":"array","items":{"type":"number"},"minItems":2,"maxItems":2}}),
                true,
            );
            if name.ends_with("extrude") {
                put(
                    "height_mm",
                    json!({"type":"number","minimum":0.01,"maximum":10000}),
                    true,
                );
            }
            put("entity_id", string(), false);
            put("name", string(), false);
        }
        "geometry.brep.inspect"
        | "geometry.brep.validate"
        | "geometry.brep.mass_properties"
        | "geometry.brep.topology.query"
        | "geometry.brep.topology.resolve"
        | "geometry.brep.topology.lineage"
        | "geometry.brep.face.inspect"
        | "geometry.brep.edge.inspect"
        | "geometry.brep.tessellate"
        | "geometry.brep.export.step" => {
            put("entity_id", string(), true);
            if name.starts_with("geometry.brep.topology.") {
                put("expected_resource_id", string(), false);
                if name != "geometry.brep.topology.lineage" {
                    put(
                        "selector",
                        serde_json::to_value(schemars::schema_for!(TopologySelector)).unwrap(),
                        false,
                    );
                }
                if name == "geometry.brep.topology.resolve" {
                    put(
                        "reference",
                        serde_json::to_value(schemars::schema_for!(TopologyReference)).unwrap(),
                        true,
                    );
                }
                if name == "geometry.brep.topology.lineage" {
                    put("source_resource_id", string(), false);
                    put("operation_id", string(), false);
                }
            }
            if name == "geometry.brep.face.inspect" {
                put("face_id", string(), true);
            }
            if name == "geometry.brep.edge.inspect" {
                put("edge_id", string(), true);
            }
            if matches!(
                name,
                "geometry.brep.mass_properties" | "geometry.brep.tessellate"
            ) {
                put(
                    "tolerance_mm",
                    json!({"type":"number","minimum":0.01,"maximum":1.0,"default":0.05}),
                    false,
                );
            }
        }
        "material.assign" => {
            put("entity_id", string(), true);
            put(
                "material",
                serde_json::to_value(schemars::schema_for!(MaterialDef)).unwrap(),
                true,
            );
        }
        "viewer.annotation.create" => put(
            "annotation",
            serde_json::to_value(schemars::schema_for!(ReviewAnnotation)).unwrap(),
            true,
        ),
        "viewer.annotation.list" => {
            put("asset_id", string(), false);
            put("scene_version", string(), false);
        }
        _ => (),
    }
    if matches!(
        name,
        "geometry.primitive.create"
            | "geometry.boolean"
            | "geometry.transform"
            | "geometry.brep.primitive.create"
            | "geometry.brep.extrude"
            | "geometry.brep.revolve"
            | "geometry.brep.boolean"
            | "geometry.brep.feature.rebuild"
            | "material.assign"
    ) {
        required.push("expected_scene_version");
    }
    if name.starts_with("geometry.")
        || name.starts_with("material.")
        || matches!(
            name,
            "scene.inspect"
                | "scene.bounds"
                | "scene.snapshot"
                | "scene.diff"
                | "qa.run"
                | "qa.submit"
                | "export.create"
                | "viewer.bundle.create"
        )
    {
        required.push("scene_id");
    }
    json!({"type":"object","properties":props,"required":required,"$defs":defs,"additionalProperties":true})
}
