//! Tools that persist records or artifacts. Each computes its result without holding a lock;
//! [`Engine::commit`] then applies it together with the request's idempotency record.

use std::collections::BTreeMap;
use std::time::Instant;

use chrono::Utc;
use serde_json::{json, Value};
use splendor_core::{new_id, sha256_hex, ErrorCode, SplendorError, Transform3D};
use splendor_export::{ExportArtifactMetadata, ExportFormat};
use splendor_jobs::{CancellationFlag, PreparedJob};
use splendor_kernel::{BooleanOperation, GeometryHandle, GeometryKernel, GeometryPayload};
use splendor_kernel_brep::{BrepFeatureHistory, TRUCK_BACKEND, TRUCK_VERSION};
use splendor_kernel_mesh::Loft;
use splendor_protocol::{ToolInvocation, ToolResponseEnvelope};
use splendor_qa::{run_qa_suite, QaReport};
use splendor_scene::*;
use splendor_security::validate_safe_identifier;
use splendor_storage::{
    JobRecord, ManifestPartEntry, OperationLogRecord, RequestKey, ReviewAnnotation, ReviewManifest,
    StagedGeometry, WriteTx,
};

use crate::catalog::{self, Command, ToolDef};
use crate::reads::require_millimetres;
use crate::{encode, world_meshes, Engine};

const HISTORY_KEY: &str = "splendor:brep_feature_history";

type Worker = Box<dyn FnOnce(CancellationFlag) -> Result<Value, SplendorError> + Send>;

/// The computed result of a write, before anything is committed.
struct Plan {
    response: ToolResponseEnvelope,
    effect: Effect,
    /// Started only after the job record is committed.
    job: Option<(PreparedJob, Worker)>,
}

impl Plan {
    fn new(call: &ToolInvocation, data: Value) -> Self {
        Self {
            response: ToolResponseEnvelope::ok(&call.request_id, data),
            effect: Effect::None,
            job: None,
        }
    }

    /// A plan for a tool that ran against `doc` without changing it.
    fn on_scene(call: &ToolInvocation, doc: &SceneDocument, data: Value, effect: Effect) -> Self {
        let mut plan = Self::new(call, data);
        plan.response.scene_id = Some(doc.scene_id.clone());
        plan.response.branch_id = Some(call.effective_branch().into());
        plan.response.resulting_scene_version = Some(doc.version_id.clone());
        plan.effect = effect;
        plan
    }

    /// The `dry_run` response: what would happen, with nothing persisted.
    fn preview(mut self) -> ToolResponseEnvelope {
        if let Some(Value::Object(data)) = &mut self.response.data {
            data.insert("dry_run".into(), json!(true));
        }
        self.response
    }
}

enum Effect {
    None,
    Scene(Box<SceneDocument>),
    Version(Box<NewVersion>),
    Snapshot(SnapshotRecord),
    QaReport(Box<QaReport>),
    Export(Box<ExportArtifactMetadata>),
    Bundle(Box<ReviewManifest>),
    Annotation(Box<ReviewAnnotation>),
    Job(Box<JobRecord>),
}

struct NewVersion {
    document: SceneDocument,
    record: OperationLogRecord,
    geometry: Vec<StagedGeometry>,
}

impl Effect {
    /// Artifact files written while planning, removed again if this effect is not committed.
    fn artifact(&self) -> Option<(&'static str, String)> {
        match self {
            Self::Export(meta) => Some(("exports", meta.export_id.clone())),
            Self::Bundle(manifest) => Some(("bundles", manifest.asset_id.clone())),
            _ => None,
        }
    }

    fn apply(
        self,
        w: &WriteTx<'_>,
        response: &mut ToolResponseEnvelope,
    ) -> Result<(), SplendorError> {
        match self {
            Self::None => Ok(()),
            Self::Scene(doc) => w.create_scene(&doc).map(drop),
            Self::Version(version) => {
                let NewVersion {
                    mut document,
                    mut record,
                    geometry,
                } = *version;
                for staged in &geometry {
                    w.insert_geometry(staged)?;
                }
                w.commit_scene_version(
                    &record.branch_id,
                    &record.expected_scene_version,
                    &mut document,
                )?;
                record.resulting_scene_version = document.version_id.clone();
                w.log_operation(&record)?;
                response.resulting_scene_version = Some(document.version_id);
                Ok(())
            }
            Self::Snapshot(snapshot) => w.insert_snapshot(&snapshot),
            Self::QaReport(report) => w.save_qa_report(&report),
            Self::Export(meta) => w.insert_export(&meta),
            Self::Bundle(manifest) => w.insert_review_bundle(&manifest),
            Self::Annotation(annotation) => w.insert_annotation(&annotation),
            Self::Job(record) => w.upsert_job(&record),
        }
    }
}

impl Engine {
    pub(crate) fn write(
        &self,
        call: &ToolInvocation,
        tool: ToolDef,
        command: Command,
    ) -> Result<ToolResponseEnvelope, SplendorError> {
        if call.dry_run {
            let _slot = tool.heavy.then(|| self.compute.acquire());
            return Ok(self.plan(call, command, false)?.preview());
        }
        if let Some(recorded) = self.recorded(call)? {
            return Ok(recorded);
        }
        let plan = {
            let _slot = tool.heavy.then(|| self.compute.acquire());
            self.plan(call, command, true)
        };
        plan.and_then(|plan| self.commit(call, plan))
            // A concurrent retry of this request may have committed while this one ran.
            .or_else(|error| self.recorded(call)?.ok_or(error))
    }

    fn recorded(
        &self,
        call: &ToolInvocation,
    ) -> Result<Option<ToolResponseEnvelope>, SplendorError> {
        self.store
            .check_idempotency(&call.request_id, &call.fingerprint)?
            .map(decode)
            .transpose()
    }

    fn commit(
        &self,
        call: &ToolInvocation,
        plan: Plan,
    ) -> Result<ToolResponseEnvelope, SplendorError> {
        let Plan {
            mut response,
            effect,
            job,
        } = plan;
        let artifact = effect.artifact();
        let key = RequestKey {
            request_id: &call.request_id,
            payload_hash: &call.fingerprint,
        };
        let committed = self.store.commit_once(key, |w| {
            // `gc` cannot run while this transaction holds the write lock, so artifacts
            // present now stay present once their row is committed.
            if let Some((area, id)) = &artifact {
                if !self.store.artifact_exists(area, id) {
                    return Err(SplendorError::storage(
                        "Artifact files were removed before commit; retry the request",
                    ));
                }
            }
            effect.apply(w, &mut response)?;
            encode(&response)
        });
        let applied = matches!(&committed, Ok(c) if !c.replayed);
        if let (false, Some((area, id))) = (applied, &artifact) {
            self.store.discard_uncommitted(area, id);
        }
        let committed = committed?;
        if let (true, Some((job, worker))) = (applied, job) {
            self.jobs.start(job, call.timeout_ms, worker);
        }
        decode(committed.response)
    }

    /// Compute a write. Files, geometry blobs and job slots are only claimed when `persist`.
    fn plan(
        &self,
        call: &ToolInvocation,
        command: Command,
        persist: bool,
    ) -> Result<Plan, SplendorError> {
        match command {
            Command::CreateScene(args) => self.create_scene(call, args, persist),
            Command::Snapshot(args) => self.snapshot(call, args),
            Command::RunQa(_) => self.run_qa(call),
            Command::SubmitQa(_) => self.submit_qa(call, persist),
            Command::CreateExport(args) => self.create_export(call, args, persist),
            Command::ExportStep(args) => self.export_step(call, args, persist),
            Command::CreateBundle(_) => self.create_bundle(call, persist),
            Command::CreateAnnotation(args) => {
                self.create_annotation(call, args.annotation, persist)
            }
            command => self.mutate(call, command, persist),
        }
    }

    fn create_scene(
        &self,
        call: &ToolInvocation,
        args: catalog::CreateScene,
        persist: bool,
    ) -> Result<Plan, SplendorError> {
        let id = match (args.id, &call.scene_id) {
            (Some(id), Some(alias)) if &id != alias => {
                return Err(SplendorError::invalid_fields(
                    &call.tool_name,
                    vec![("scene_id".into(), "differs from id".into())],
                ))
            }
            (Some(id), _) => id,
            (None, Some(alias)) => alias.clone(),
            (None, None) => new_id("scene"),
        };
        validate_safe_identifier(&id, "scene_id")?;
        if !persist && self.store.scene_exists(&id)? {
            return Err(SplendorError::invalid_argument(format!(
                "Scene '{id}' already exists."
            )));
        }
        let doc = SceneDocument::new_empty(
            id,
            args.name.as_deref().unwrap_or("Untitled"),
            Default::default(),
            Default::default(),
        );
        let mut plan = Plan::new(call, encode(&doc)?);
        plan.response.scene_id = Some(doc.scene_id.clone());
        plan.response.resulting_scene_version = Some(doc.version_id.clone());
        plan.effect = Effect::Scene(Box::new(doc));
        Ok(plan)
    }

    fn snapshot(
        &self,
        call: &ToolInvocation,
        args: catalog::Snapshot,
    ) -> Result<Plan, SplendorError> {
        let doc = self.head(call)?;
        let snapshot = SnapshotRecord {
            snapshot_id: new_id("snapshot"),
            scene_id: doc.scene_id.clone(),
            version_id: doc.version_id.clone(),
            label: args.label,
            created_at: Utc::now(),
        };
        let data = encode(&snapshot)?;
        Ok(Plan::on_scene(call, &doc, data, Effect::Snapshot(snapshot)))
    }

    fn run_qa(&self, call: &ToolInvocation) -> Result<Plan, SplendorError> {
        let doc = self.head(call)?;
        let meshes = world_meshes(&self.parts(&doc)?);
        let report = run_qa_suite(&doc, &meshes, &Default::default());
        let data = encode(&report)?;
        Ok(Plan::on_scene(
            call,
            &doc,
            data,
            Effect::QaReport(Box::new(report)),
        ))
    }

    fn submit_qa(&self, call: &ToolInvocation, persist: bool) -> Result<Plan, SplendorError> {
        let doc = self.head(call)?;
        let meshes = world_meshes(&self.parts(&doc)?);
        if !persist {
            let data =
                json!({"job_type": "qa", "scene_version": doc.version_id, "parts": meshes.len()});
            return Ok(Plan::on_scene(call, &doc, data, Effect::None));
        }
        let job = self.jobs.prepare(
            "qa",
            doc.scene_id.clone(),
            Some(call.effective_branch().into()),
            doc.version_id.clone(),
        )?;
        let record = job.record.clone();
        let data = encode(&record)?;
        let mut plan = Plan::on_scene(call, &doc, data, Effect::Job(Box::new(record)));
        let worker: Worker = Box::new(move |flag| {
            if flag.is_cancelled() {
                return Err(SplendorError::new(
                    ErrorCode::JobCancelled,
                    "Cancelled before QA",
                ));
            }
            encode(run_qa_suite(&doc, &meshes, &Default::default()))
        });
        plan.job = Some((job, worker));
        Ok(plan)
    }

    fn check_artifact_size(&self, what: &str, size: usize) -> Result<(), SplendorError> {
        if size as u64 > self.limits.max_artifact_bytes {
            return Err(SplendorError::new(
                ErrorCode::ResourceLimitExceeded,
                format!(
                    "{what} is {size} bytes, over the artifact budget of {}.",
                    self.limits.max_artifact_bytes
                ),
            ));
        }
        Ok(())
    }

    fn create_export(
        &self,
        call: &ToolInvocation,
        args: catalog::CreateExport,
        persist: bool,
    ) -> Result<Plan, SplendorError> {
        let doc = self.head(call)?;
        let format = ExportFormat::parse_str(&args.format)?;
        let has_brep = doc.entities.values().any(|e| {
            e.authoritative_geometry()
                .is_some_and(|r| r.backend == TRUCK_BACKEND)
        });
        if has_brep && matches!(format, ExportFormat::Step | ExportFormat::Iges) {
            return Err(SplendorError::unsupported("Use geometry.brep.export.step for native B-Rep; implicit faceted STEP/IGES from B-Rep is refused"));
        }
        let (bytes, preserved_features, mut conversion_limitations) =
            splendor_export::serialize_export(&doc, &self.parts(&doc)?, format)?;
        if has_brep {
            conversion_limitations.push("B-Rep display/export triangulation: Truck, requested 0.05 mm deflection, lossy; angular/UV guarantees unavailable".into());
        }
        self.check_artifact_size("Export", bytes.len())?;
        let id = new_id("export");
        let hash = sha256_hex(&bytes);
        let verification = splendor_export::verify_exported_bytes(&id, format, &bytes, &hash);
        if !verification.valid {
            return Err(SplendorError::new(
                ErrorCode::ExportValidationFailed,
                format!("The {} export failed verification.", format.extension()),
            )
            .with_details(json!({"diagnostics": verification.diagnostics})));
        }
        let meta = ExportArtifactMetadata {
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
            verified: true,
        };
        self.export_plan(call, &doc, meta, &bytes, persist)
    }

    fn export_step(
        &self,
        call: &ToolInvocation,
        args: catalog::Entity,
        persist: bool,
    ) -> Result<Plan, SplendorError> {
        let doc = self.head(call)?;
        require_millimetres(&doc)?;
        let id = args.entity_id;
        let kernel = |e: splendor_kernel::GeometryError| e.into_splendor_error(&call.tool_name);
        let g = self.geometry(&doc, &id)?;
        let world = self
            .brep
            .apply_transform(&g, &doc.world_transform(&id)?)
            .map_err(kernel)?;
        let bytes = self.brep.export_step(&world).map_err(kernel)?;
        self.check_artifact_size("STEP", bytes.len())?;
        let export_id = new_id("export");
        let meta = ExportArtifactMetadata {
            export_id: export_id.clone(),
            scene_id: doc.scene_id.clone(),
            scene_version: doc.version_id.clone(),
            format: ExportFormat::Step,
            exporter_version: TRUCK_VERSION.into(),
            created_at: Utc::now(),
            relative_path: format!("exports/{export_id}/model.step"),
            media_type: "model/step".into(),
            size_bytes: bytes.len() as u64,
            sha256: sha256_hex(&bytes),
            length_unit: "mm".into(),
            coordinate_up_axis: "+Z".into(),
            preserved_features: vec![
                "boundary_topology".into(),
                "parametric_surfaces".into(),
                format!("source_entity:{id}"),
                format!("source_resource:{}", g.resource_id),
            ],
            conversion_limitations: vec![
                "EXPERIMENTAL native Truck STEP; structural reference audit passed; planar enclosure independently checked in OCCT, not universal solid certification".into(),
                "Single entity in world coordinates; no materials, assembly or feature history".into(),
            ],
            verified: false,
        };
        self.export_plan(call, &doc, meta, &bytes, persist)
    }

    fn export_plan(
        &self,
        call: &ToolInvocation,
        doc: &SceneDocument,
        meta: ExportArtifactMetadata,
        bytes: &[u8],
        persist: bool,
    ) -> Result<Plan, SplendorError> {
        let mut data = encode(&meta)?;
        let effect = if persist {
            self.store.write_export_file(&meta, bytes)?;
            Effect::Export(Box::new(meta))
        } else {
            // A preview has no artifact to refer to.
            if let Some(map) = data.as_object_mut() {
                map.remove("export_id");
                map.remove("relative_path");
            }
            Effect::None
        };
        Ok(Plan::on_scene(call, doc, data, effect))
    }

    fn create_bundle(&self, call: &ToolInvocation, persist: bool) -> Result<Plan, SplendorError> {
        use splendor_render::{render_contact_sheet_svg, RenderablePart};
        let doc = self.head(call)?;
        let parts = self.parts(&doc)?;
        let (glb, _, _) = splendor_export::serialize_export(&doc, &parts, ExportFormat::Glb)?;
        self.check_artifact_size("Review model", glb.len())?;
        let report = run_qa_suite(&doc, &world_meshes(&parts), &Default::default());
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
        let manifest = ReviewManifest {
            manifest_version: "1.0.0".into(),
            asset_id: new_id("asset"),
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
                    representation: p.source_representation.map(|r| r.as_str().into()),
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
        if !persist {
            let data = json!({
                "scene_version": doc.version_id,
                "parts": manifest.parts,
                "validation_summary": manifest.validation_summary,
                "model_bytes": glb.len(),
            });
            return Ok(Plan::on_scene(call, &doc, data, Effect::None));
        }
        let manifest = self
            .store
            .write_bundle_files(&glb, &report, &svg, manifest)?;
        let data = encode(&manifest)?;
        Ok(Plan::on_scene(
            call,
            &doc,
            data,
            Effect::Bundle(Box::new(manifest)),
        ))
    }

    fn create_annotation(
        &self,
        call: &ToolInvocation,
        ann: ReviewAnnotation,
        persist: bool,
    ) -> Result<Plan, SplendorError> {
        let manifest = self.store.get_review_manifest(&ann.asset_id)?;
        if manifest.scene_version != ann.scene_version
            || !ann.position.value.iter().all(|v| v.is_finite())
            || ann.text.is_empty()
            || ann.text.chars().count() > self.limits.max_annotation_text_chars
            || ann.position.frame != "world"
            || ann
                .entity_id
                .as_ref()
                .is_some_and(|id| !manifest.parts.iter().any(|p| &p.entity_id == id))
        {
            return Err(SplendorError::invalid_argument(
                "Annotation must reference this asset's exact version, world frame, and entity",
            ));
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
        if !persist && self.store.get_annotation(&ann.annotation_id).is_ok() {
            return Err(SplendorError::invalid_argument(format!(
                "Annotation '{}' already exists; annotation IDs are immutable.",
                ann.annotation_id
            )));
        }
        let mut plan = Plan::new(call, encode(&ann)?);
        plan.effect = Effect::Annotation(Box::new(ann));
        Ok(plan)
    }

    fn mutate(
        &self,
        call: &ToolInvocation,
        command: Command,
        persist: bool,
    ) -> Result<Plan, SplendorError> {
        let started = Instant::now();
        let original = self.head(call)?;
        if call.tool_name.starts_with("geometry.brep.") {
            require_millimetres(&original)?;
        }
        let mut draft = Draft {
            engine: self,
            call,
            doc: original.clone(),
            persist,
            geometry: Vec::new(),
            created: Vec::new(),
            modified: Vec::new(),
            warnings: Vec::new(),
            backend: None,
        };
        let data = match command {
            Command::CreatePrimitive(args) => draft.create_primitive(args, &self.kernel)?,
            Command::CreateBrepPrimitive(args) => draft.create_primitive(args, &self.brep)?,
            Command::Loft(args) => {
                let part = NewPart {
                    entity_id: args.entity_id,
                    name: args.name,
                    tags: args.tags,
                };
                draft.add_part(part, || {
                    self.kernel.loft(&Loft {
                        sections: &args.sections,
                        closed: args.closed.unwrap_or(false),
                        subdivisions: args.subdivisions.unwrap_or([1, 1]),
                        sharp_points: args.sharp_points.as_deref().unwrap_or_default(),
                        sharp_sections: args.sharp_sections.as_deref().unwrap_or_default(),
                    })
                })?
            }
            Command::Extrude(args) => {
                let part = NewPart {
                    entity_id: args.entity_id,
                    name: args.name,
                    tags: args.tags,
                };
                draft.add_part(part, || self.brep.extrude(&args.points_mm, args.height_mm))?
            }
            Command::Revolve(args) => {
                let part = NewPart {
                    entity_id: args.entity_id,
                    name: args.name,
                    tags: args.tags,
                };
                draft.add_part(part, || self.brep.revolve(&args.points_mm))?
            }
            Command::Transform(args) => draft.transform(args)?,
            Command::Boolean(args) => draft.boolean(args.lhs, args.rhs, args.operation, None)?,
            Command::BrepBoolean(args) => draft.boolean(
                args.lhs,
                args.rhs,
                args.operation,
                Some(args.tolerance_mm.unwrap_or(0.05)),
            )?,
            Command::Rebuild(args) => draft.rebuild(args)?,
            Command::AssignMaterial(args) => draft.assign_material(args)?,
            _ => {
                return Err(SplendorError::internal(format!(
                    "Tool '{}' has no write handler",
                    call.tool_name
                )))
            }
        };
        draft.finish(&original, data, started)
    }
}

fn decode(value: Value) -> Result<ToolResponseEnvelope, SplendorError> {
    serde_json::from_value(value).map_err(|e| SplendorError::storage(e.to_string()))
}

struct NewPart {
    entity_id: Option<String>,
    name: Option<String>,
    tags: Option<Vec<String>>,
}

/// A scene mutation being built against the current head.
struct Draft<'a> {
    engine: &'a Engine,
    call: &'a ToolInvocation,
    doc: SceneDocument,
    persist: bool,
    geometry: Vec<StagedGeometry>,
    created: Vec<String>,
    modified: Vec<String>,
    warnings: Vec<String>,
    /// Kernel that produced the new geometry, recorded in the operation log.
    backend: Option<(String, String)>,
}

impl Draft<'_> {
    fn kernel_error(&self, e: splendor_kernel::GeometryError) -> SplendorError {
        e.into_splendor_error(&self.call.tool_name)
    }

    fn entity_mut(&mut self, id: &str) -> Result<&mut SceneEntity, SplendorError> {
        self.doc
            .entities
            .get_mut(id)
            .ok_or_else(|| SplendorError::entity_not_found(id))
    }

    fn stage(&mut self, g: &GeometryHandle) -> Result<(), SplendorError> {
        if self.persist {
            self.geometry.push(self.engine.store.stage_geometry(g)?);
        }
        Ok(())
    }

    /// Make `g` the authoritative geometry of entity `id`.
    fn attach(&mut self, id: &str, g: &GeometryHandle) -> Result<(), SplendorError> {
        let info = self
            .engine
            .kernel_for(g)?
            .inspect(g)
            .map_err(|e| self.kernel_error(e))?;
        self.engine
            .limits
            .check_mesh_budget(info.vertex_count, info.triangle_count)?;
        self.stage(g)?;
        let entity = self.entity_mut(id)?;
        entity.local_bounds = Some(info.bounds);
        entity.geometry_refs = vec![GeometryRef {
            resource_id: g.resource_id.clone(),
            content_hash: g.content_hash.clone(),
            representation: g.representation(),
            backend: g.backend_name.clone(),
            backend_version: g.backend_version.clone(),
            authoritative: true,
            conversion_lossy: false,
        }];
        self.backend = Some((g.backend_name.clone(), g.backend_version.clone()));
        Ok(())
    }

    fn create_primitive(
        &mut self,
        args: catalog::CreatePrimitive,
        kernel: &dyn GeometryKernel,
    ) -> Result<Value, SplendorError> {
        let part = NewPart {
            entity_id: args.entity_id,
            name: args.name,
            tags: args.tags,
        };
        self.add_part(part, || kernel.create_primitive(args.spec))
    }

    /// Add a new part whose geometry `build` creates, checking its ID and budget first.
    fn add_part(
        &mut self,
        part: NewPart,
        build: impl FnOnce() -> Result<GeometryHandle, splendor_kernel::GeometryError>,
    ) -> Result<Value, SplendorError> {
        let id = part.entity_id.unwrap_or_else(|| new_id("part"));
        validate_safe_identifier(&id, "entity_id")?;
        if self.doc.entities.contains_key(&id) {
            return Err(SplendorError::invalid_argument("Duplicate entity ID"));
        }
        self.engine
            .limits
            .check_entity_count(self.doc.entities.len() + 1)?;
        let g = build().map_err(|e| self.kernel_error(e))?;
        let entity = SceneEntity {
            id: id.clone(),
            name: part.name.unwrap_or_else(|| id.clone()),
            kind: EntityKind::Part,
            parent_id: None,
            child_ids: vec![],
            tags: part.tags.unwrap_or_default(),
            local_transform: Transform3D::identity(),
            local_bounds: None,
            geometry_refs: vec![],
            material_refs: vec![],
            feature_history: vec![FeatureHistoryNode {
                feature_id: new_id("feature"),
                operation_type: self.call.tool_name.clone(),
                operation_id: self.call.operation_id.clone(),
                input_entity_ids: vec![],
                input_resource_ids: vec![],
                parameters: history_parameters(self.call),
                backend: g.backend_name.clone(),
                backend_version: g.backend_version.clone(),
                output_resource_id: Some(g.resource_id.clone()),
                valid: true,
            }],
            connectors: vec![],
            provenance_refs: vec![],
            validation_state: EntityValidationState::NotRun,
            visible: true,
            metadata: BTreeMap::new(),
        };
        self.doc.entities.insert(id.clone(), entity);
        self.attach(&id, &g)?;
        self.created.push(id.clone());
        Ok(json!({"entity_id": id}))
    }

    fn transform(&mut self, args: catalog::SetTransform) -> Result<Value, SplendorError> {
        args.transform.validate()?;
        self.entity_mut(&args.entity_id)?.local_transform = args.transform;
        self.modified.push(args.entity_id);
        Ok(json!({}))
    }

    /// Boolean `lhs` with `rhs`; `brep_tolerance` selects the B-Rep tool.
    fn boolean(
        &mut self,
        lhs: String,
        rhs: String,
        operation: BooleanOperation,
        brep_tolerance: Option<f64>,
    ) -> Result<Value, SplendorError> {
        if lhs == rhs {
            return Err(SplendorError::invalid_argument(
                "Boolean operands must differ",
            ));
        }
        let engine = self.engine;
        let ga = engine.geometry(&self.doc, &lhs)?;
        let gb = engine.geometry(&self.doc, &rhs)?;
        let wants_brep = brep_tolerance.is_some();
        if matches!(ga.payload, GeometryPayload::BrepSolid { .. }) != wants_brep
            || matches!(gb.payload, GeometryPayload::BrepSolid { .. }) != wants_brep
        {
            return Err(SplendorError::unsupported(
                "Boolean tool and both operand representations must match; no implicit conversion",
            ));
        }
        let kernel = engine.kernel_for(&ga)?;
        // Evaluate in the coordinates of lhs's parent, so that the parent transform is not
        // applied to the result a second time.
        let entity = self.entity_mut(&lhs)?;
        let lhs_local = entity.local_transform;
        let children = entity.child_ids.clone();
        let parent = match entity.parent_id.clone() {
            Some(parent) => self.doc.world_transform(&parent)?,
            None => Transform3D::identity(),
        };
        let rhs_local = self
            .doc
            .world_transform(&rhs)?
            .relative_to(&parent)
            .ok_or_else(|| {
                SplendorError::unsupported(
                    "Operand placement needs shear relative to the non-uniformly scaled parent",
                )
            })?;
        let place = |g: &GeometryHandle, tf: &Transform3D| {
            if *tf == Transform3D::identity() {
                Ok(g.clone())
            } else {
                kernel.apply_transform(g, tf)
            }
        };
        let a = place(&ga, &lhs_local).map_err(|e| self.kernel_error(e))?;
        let b = place(&gb, &rhs_local).map_err(|e| self.kernel_error(e))?;
        // Transformed boundary operands are immutable provenance parents, even if not
        // directly referenced by the final visible entity.
        if wants_brep {
            self.stage(&a)?;
            self.stage(&b)?;
        }
        let g = kernel
            .boolean_operation(operation, &a, &b, brep_tolerance.unwrap_or(1e-5))
            .map_err(|e| self.kernel_error(e))?;
        self.attach(&lhs, &g)?;
        if lhs_local != Transform3D::identity() {
            // Children keep their pose although lhs's transform is now baked into geometry.
            for child in children {
                let child = self.entity_mut(&child)?;
                child.local_transform = lhs_local.compose(&child.local_transform);
            }
        }
        self.entity_mut(&lhs)?.local_transform = Transform3D::identity();
        self.entity_mut(&rhs)?.visible = false;
        self.modified.extend([lhs, rhs]);
        Ok(json!({"resource_id": g.resource_id}))
    }

    fn rebuild(&mut self, args: catalog::Rebuild) -> Result<Value, SplendorError> {
        let catalog::Rebuild {
            entity_id: id,
            plan,
        } = args;
        let accepted: Option<BrepFeatureHistory> = self
            .entity_mut(&id)?
            .metadata
            .get(HISTORY_KEY)
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|e| SplendorError::invalid_argument(e.to_string()))?;
        let mut stored = BTreeMap::new();
        if let Some(history) = &accepted {
            for record in history.cache.values() {
                if let Some(h) = self.engine.load_resource(&record.resource_id)? {
                    stored.insert(h.resource_id.clone(), h);
                }
            }
        }
        let candidate = plan
            .reconstruct(accepted.as_ref(), &stored)
            .map_err(|e| self.kernel_error(e))?;
        for h in candidate.geometry.values() {
            self.stage(h)?;
        }
        let output = &candidate.geometry[&plan.output];
        self.attach(&id, output)?;
        let history = encode(&candidate.history)?;
        self.entity_mut(&id)?
            .metadata
            .insert(HISTORY_KEY.into(), history);
        self.modified.push(id);
        Ok(
            json!({"resource_id":output.resource_id,"rebuilt_features":candidate.rebuilt,"reused_features":candidate.reused,"validation":"STRUCTURAL_PASS_GEOMETRIC_PARTIAL"}),
        )
    }

    fn assign_material(&mut self, args: catalog::AssignMaterial) -> Result<Value, SplendorError> {
        let catalog::AssignMaterial {
            entity_id: id,
            material,
        } = args;
        validate_material(&material)?;
        if self
            .doc
            .materials
            .get(&material.id)
            .is_some_and(|existing| existing != &material)
        {
            let others: Vec<&str> = self
                .doc
                .entities
                .values()
                .filter(|e| e.id != id && e.material_refs.contains(&material.id))
                .map(|e| e.id.as_str())
                .collect();
            if !others.is_empty() {
                self.warnings.push(format!(
                    "Material '{}' was redefined; this also changes: {}.",
                    material.id,
                    others.join(", ")
                ));
            }
        }
        self.entity_mut(&id)?.material_refs = vec![material.id.clone()];
        self.doc.materials.insert(material.id.clone(), material);
        self.modified.push(id);
        Ok(json!({}))
    }

    fn finish(
        mut self,
        original: &SceneDocument,
        data: Value,
        started: Instant,
    ) -> Result<Plan, SplendorError> {
        let call = self.call;
        let parameters = Value::Object(call.parameters.clone());
        let history = history_parameters(call);
        for id in &self.modified {
            let Some(entity) = self.doc.entities.get_mut(id) else {
                continue;
            };
            let current = entity.authoritative_geometry().cloned();
            entity.feature_history.push(FeatureHistoryNode {
                feature_id: new_id("feature"),
                operation_type: call.tool_name.clone(),
                operation_id: call.operation_id.clone(),
                input_entity_ids: self.modified.clone(),
                input_resource_ids: original
                    .entities
                    .get(id)
                    .and_then(|e| e.authoritative_geometry())
                    .map(|r| vec![r.resource_id.clone()])
                    .unwrap_or_default(),
                parameters: history.clone(),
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
        let mut plan = Plan::on_scene(call, &self.doc, data, Effect::None);
        plan.response.created_entities = self.created;
        plan.response.modified_entities = self.modified;
        plan.response.warnings = self.warnings;
        if self.persist {
            // Operations without a geometry kernel are performed by the scene layer.
            let (backend, backend_version) = self
                .backend
                .unwrap_or_else(|| ("splendor-scene".into(), env!("CARGO_PKG_VERSION").into()));
            plan.effect = Effect::Version(Box::new(NewVersion {
                record: OperationLogRecord {
                    sequence_id: 0,
                    operation_id: call.operation_id.clone(),
                    request_id: call.request_id.clone(),
                    scene_id: self.doc.scene_id.clone(),
                    branch_id: call.effective_branch().into(),
                    tool_name: call.tool_name.clone(),
                    expected_scene_version: self.doc.version_id.clone(),
                    resulting_scene_version: String::new(),
                    seed: call.seed,
                    agent_id: call.agent_id.clone(),
                    parameters,
                    backend,
                    backend_version,
                    duration_ms: started.elapsed().as_millis() as u64,
                    created_at: Utc::now(),
                },
                document: self.doc,
                geometry: self.geometry,
            }));
        }
        Ok(plan)
    }
}

/// A call's parameters as feature histories record them. Every later version copies each
/// history, and a loft's rings can run to megabytes, so only their digest goes there; the
/// operation log keeps the request once.
fn history_parameters(call: &ToolInvocation) -> Value {
    let mut parameters = call.parameters.clone();
    if let Some(sections) = parameters.get_mut("sections") {
        let text = sections.to_string();
        *sections = json!({"sha256": sha256_hex(text.as_bytes()), "bytes": text.len()});
    }
    Value::Object(parameters)
}

fn validate_material(material: &MaterialDef) -> Result<(), SplendorError> {
    let unit = |v: &f64| v.is_finite() && (0.0..=1.0).contains(v);
    let mut problems = Vec::new();
    let mut problem = |field: &str, message: &str| {
        problems.push((format!("material.{field}"), message.to_string()));
    };
    if material.id.is_empty() || material.id.chars().count() > 128 {
        problem("id", "must be 1 to 128 characters");
    }
    if !material.base_color.iter().all(unit) {
        problem("base_color", "components must be in 0..=1");
    }
    if !unit(&material.metallic) {
        problem("metallic", "must be in 0..=1");
    }
    if !unit(&material.roughness) {
        problem("roughness", "must be in 0..=1");
    }
    if !material.emissive.iter().all(unit) {
        problem("emissive", "components must be in 0..=1");
    }
    if !matches!(material.alpha_mode.as_str(), "OPAQUE" | "MASK" | "BLEND") {
        problem("alpha_mode", "must be OPAQUE, MASK or BLEND");
    }
    if material
        .density_kg_m3
        .is_some_and(|d| !(d.is_finite() && d > 0.0 && d <= 100_000.0))
    {
        problem("density_kg_m3", "must be greater than 0 and at most 100000");
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(SplendorError::invalid_fields("material.assign", problems))
    }
}
