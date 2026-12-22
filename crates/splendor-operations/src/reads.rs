//! Tools without persisted side effects (plus `jobs.cancel`).

use serde_json::{json, Value};
use splendor_core::{ErrorCode, LengthUnit, SplendorError};
use splendor_kernel::{GeometryKernel, GeometryPayload, TessellationOptions};
use splendor_kernel_brep::{TopologyReference, TopologyScope, TopologySelector, TRUCK_VERSION};
use splendor_protocol::{ToolInvocation, ToolResponseEnvelope};
use splendor_scene::{diff_scenes, SceneDocument};

use crate::catalog::{self, Command};
use crate::{encode, Engine};

/// Default B-Rep tessellation tolerance in millimetres.
const BREP_TOLERANCE_MM: f64 = 0.05;

/// Refuse B-Rep tools on scenes whose unit is not millimetres.
pub(crate) fn require_millimetres(doc: &SceneDocument) -> Result<(), SplendorError> {
    if doc.units.length != LengthUnit::Mm {
        return Err(SplendorError::unsupported(
            "Initial B-Rep tools require a millimeter scene; no implicit unit reinterpretation",
        ));
    }
    Ok(())
}

impl Engine {
    pub(crate) fn read(
        &self,
        call: &ToolInvocation,
        command: Command,
    ) -> Result<ToolResponseEnvelope, SplendorError> {
        let data = match command {
            Command::Capabilities(_) => json!({
                "kernels": [self.kernel.capabilities(), self.brep.capabilities()],
                "unexposed_experimental_kernels": [splendor_kernel_sdf::ImplicitSdfKernel::new().capabilities()],
                "export_formats": ["glb", "stl", "obj", "step", "iges", "fbx", "usda", "3mf"],
                "experimental_representations": ["brep", "sdf"],
                "limits": self.limits,
                "tools": catalog::TOOL_NAMES,
                "protocol_version": splendor_protocol::PROTOCOL_VERSION,
            }),
            Command::ListScenes(_) => encode(self.store.list_scenes()?)?,
            Command::ListJobs(_) => encode(self.jobs.list(call.scene_id.as_deref())?)?,
            Command::GetJob(job) => encode(self.jobs.get(&job.job_id)?)?,
            Command::CancelJob(job) => {
                if call.dry_run {
                    json!({"dry_run": true, "job": self.jobs.get(&job.job_id)?})
                } else {
                    encode(self.jobs.request_cancel(&job.job_id)?)?
                }
            }
            Command::VerifyExport(args) => {
                let (meta, bytes) = self.store.get_export_metadata(&args.export_id)?;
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
            Command::ListBundles(_) => {
                let mut bundles = self.store.list_review_bundles()?;
                if let Some(scene_id) = &call.scene_id {
                    bundles.retain(|b| &b.scene_id == scene_id);
                }
                encode(bundles)?
            }
            Command::ListAnnotations(filter) => encode(self.store.list_annotations(
                filter.asset_id.as_deref(),
                filter.scene_version.as_deref(),
                None,
            )?)?,
            command => return self.read_scene(call, command),
        };
        Ok(ToolResponseEnvelope::ok(&call.request_id, data))
    }

    fn read_scene(
        &self,
        call: &ToolInvocation,
        command: Command,
    ) -> Result<ToolResponseEnvelope, SplendorError> {
        let doc = self.head(call)?;
        let data = match command {
            Command::InspectScene(_) => encode(&doc)?,
            Command::SceneBounds(_) => {
                json!({"bounds": doc.overall_bounds(), "units": doc.units})
            }
            Command::Diff(args) => encode(diff_scenes(
                &self
                    .store
                    .load_scene_version(&doc.scene_id, &args.from_version)?,
                &doc,
            ))?,
            Command::Inspect(args) => {
                let g = self.geometry(&doc, &args.entity_id)?;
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
            command => {
                require_millimetres(&doc)?;
                self.read_brep(call, &doc, command)?
            }
        };
        let mut response = ToolResponseEnvelope::ok(&call.request_id, data);
        response.scene_id = Some(doc.scene_id.clone());
        response.branch_id = Some(call.effective_branch().into());
        response.resulting_scene_version = Some(doc.version_id);
        Ok(response)
    }

    fn read_brep(
        &self,
        call: &ToolInvocation,
        doc: &SceneDocument,
        command: Command,
    ) -> Result<Value, SplendorError> {
        let name = call.tool_name.as_str();
        let kernel = |e: splendor_kernel::GeometryError| e.into_splendor_error(name);
        Ok(match command {
            Command::BrepInspect(args) => {
                let g = self.geometry(doc, &args.entity_id)?;
                json!({"inspection":self.brep.inspect(&g).map_err(kernel)?,"validation":self.brep.validate(&g).map_err(kernel)?,"measurement_method":"tessellated estimate, not exact CAD integration"})
            }
            Command::BrepValidate(args) => {
                let g = self.geometry(doc, &args.entity_id)?;
                self.brep.validate(&g).map_err(kernel)?
            }
            Command::MassProperties(args) => {
                let g = self.geometry(doc, &args.entity_id)?;
                self.brep
                    .mass_properties(&g, args.tolerance_mm.unwrap_or(BREP_TOLERANCE_MM))
                    .map_err(kernel)?
            }
            Command::Tessellate(args) => {
                let g = self.geometry(doc, &args.entity_id)?;
                let tolerance = args.tolerance_mm.unwrap_or(BREP_TOLERANCE_MM);
                let options = TessellationOptions {
                    chord_tolerance_mm: tolerance,
                    max_triangles: self.limits.max_triangles_per_entity,
                    ..Default::default()
                };
                json!({"mesh":self.brep.tessellate(&g,options).map_err(kernel)?,"conversion":self.brep.conversion_report(tolerance).map_err(kernel)?})
            }
            Command::FaceInspect(args) => {
                let g = self.geometry(doc, &args.entity_id)?;
                self.brep.face_inspect(&g, &args.face_id).map_err(kernel)?
            }
            Command::EdgeInspect(args) => {
                let g = self.geometry(doc, &args.entity_id)?;
                self.brep.edge_inspect(&g, &args.edge_id).map_err(kernel)?
            }
            Command::TopologyQuery(args) => {
                let (g, scope) =
                    self.topology_target(doc, &args.entity_id, args.expected_resource_id)?;
                match args.selector {
                    Some(selector) => encode(self.brep.select_topology(&g, &scope, &selector)?)?,
                    None => {
                        let mut raw = self.brep.topology_query(&g).map_err(kernel)?;
                        raw["descriptors"] = encode(self.brep.topology_descriptors(
                            &g,
                            &scope,
                            BREP_TOLERANCE_MM,
                        )?)?;
                        raw["scope"] = encode(scope)?;
                        raw
                    }
                }
            }
            Command::TopologyResolve(args) => {
                let (g, scope) =
                    self.topology_target(doc, &args.entity_id, args.expected_resource_id)?;
                self.resolve_topology(doc, &g, &scope, args.reference, args.selector)?
            }
            Command::TopologyLineage(args) => {
                let (g, scope) =
                    self.topology_target(doc, &args.entity_id, args.expected_resource_id)?;
                let operation_id = producing_operation(doc, &args.entity_id, &g.resource_id);
                let expected = args.expected_operation_id.or_else(|| {
                    call.operation_id_supplied
                        .then(|| call.operation_id.clone())
                });
                if expected.is_some_and(|expected| expected != operation_id) {
                    return Err(SplendorError::invalid_argument(
                        "Operation ID does not match destination resource",
                    ));
                }
                let raw = self.brep.topology_query(&g).map_err(kernel)?;
                let parents: Vec<&str> = raw["parent_resources"]
                    .as_array()
                    .map(|a| a.iter().filter_map(Value::as_str).collect())
                    .unwrap_or_default();
                let sources: Vec<String> = match args.source_resource_id {
                    Some(source) => {
                        if source != g.resource_id && !parents.contains(&source.as_str()) {
                            return Err(SplendorError::new(
                                ErrorCode::InvalidTopologyReference,
                                "Lineage source is not this resource or a direct parent",
                            ));
                        }
                        vec![source]
                    }
                    None => parents.into_iter().map(str::to_owned).collect(),
                };
                let mut records = vec![];
                for source in sources {
                    let origin = self.load_resource(&source)?.ok_or_else(|| {
                        SplendorError::new(
                            ErrorCode::InvalidTopologyReference,
                            "Lineage parent resource missing",
                        )
                    })?;
                    // Parent resource references are resource-scoped records, not falsely issued historical scene bindings.
                    let parent_scope = TopologyScope {
                        scene_version: format!("resource:{}", origin.resource_id),
                        ..scope.clone()
                    };
                    for descriptor in
                        self.brep
                            .topology_descriptors(&origin, &parent_scope, BREP_TOLERANCE_MM)?
                    {
                        records.push(self.brep.reference_lineage(
                            &origin,
                            &g,
                            &scope,
                            &descriptor.reference,
                        )?);
                    }
                }
                for record in &mut records {
                    record.operation_id = operation_id.clone();
                }
                json!({"schema_version":1,"operation_id":operation_id,"destination_resource_id":g.resource_id,"records":records,"history":"No kernel split/merge map; immutable parent provenance only"})
            }
            _ => {
                return Err(SplendorError::internal(format!(
                    "Tool '{name}' has no read handler"
                )))
            }
        })
    }

    fn topology_target(
        &self,
        doc: &SceneDocument,
        entity_id: &str,
        expected_resource_id: Option<String>,
    ) -> Result<(splendor_kernel::GeometryHandle, TopologyScope), SplendorError> {
        let g = self.geometry(doc, entity_id)?;
        if expected_resource_id.is_some_and(|r| r != g.resource_id) {
            return Err(SplendorError::new(
                ErrorCode::StaleTopologyReference,
                "Current geometry resource differs from precondition",
            ));
        }
        let scope = TopologyScope {
            scene_id: doc.scene_id.clone(),
            entity_id: entity_id.to_string(),
            scene_version: doc.version_id.clone(),
        };
        Ok((g, scope))
    }

    fn resolve_topology(
        &self,
        doc: &SceneDocument,
        g: &splendor_kernel::GeometryHandle,
        scope: &TopologyScope,
        reference: TopologyReference,
        selector: Option<TopologySelector>,
    ) -> Result<Value, SplendorError> {
        // Check historical entity binding, not merely existence of a blob.
        if reference.scene_id != scope.scene_id || reference.entity_id != scope.entity_id {
            return Err(SplendorError::new(
                ErrorCode::InvalidTopologyReference,
                "Reference scene/entity differs",
            ));
        }
        let origin =
            if reference.resolved_scene_version == format!("resource:{}", reference.resource_id) {
                self.load_resource(&reference.resource_id)?.ok_or_else(|| {
                    SplendorError::new(
                        ErrorCode::InvalidTopologyReference,
                        "Origin resource missing",
                    )
                })?
            } else {
                let historical = self
                    .store
                    .load_scene_version(&reference.scene_id, &reference.resolved_scene_version)?;
                self.geometry(&historical, &reference.entity_id)?
            };
        let mut resolved =
            self.brep
                .resolve_topology(&origin, g, scope, &reference, selector.as_ref())?;
        resolved.lineage.operation_id = producing_operation(doc, &scope.entity_id, &g.resource_id);
        encode(resolved)
    }
}

/// The latest operation recorded against the entity's current geometry resource.
fn producing_operation(doc: &SceneDocument, entity_id: &str, resource_id: &str) -> String {
    doc.entities
        .get(entity_id)
        .and_then(|e| {
            e.feature_history
                .iter()
                .rev()
                .find(|node| node.output_resource_id.as_deref() == Some(resource_id))
        })
        .map(|node| node.operation_id.clone())
        .unwrap_or_else(|| format!("resource-operation:{resource_id}"))
}
