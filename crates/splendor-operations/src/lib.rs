//! Shared version-aware dispatcher for CLI, MCP, and HTTP clients.
//!
//! A call is parsed into a typed [`Command`] before anything runs. Reads execute directly.
//! Writes compute their result without holding a lock, then apply it in one storage
//! transaction together with the request's idempotency record (`RQ-04`, `RQ-05`), so neither
//! retries nor concurrent processes can apply a request twice or half-apply it.

mod cache;
pub mod catalog;
mod limiter;
mod reads;
mod writes;

use std::path::Path;
use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;
use splendor_core::{ErrorCode, SplendorError};
use splendor_kernel::{
    GeometryHandle, GeometryKernel, GeometryPayload, MeshData, TessellationOptions,
};
use splendor_kernel_brep::{TruckBrepKernel, TRUCK_BACKEND};
use splendor_kernel_mesh::ManifoldMeshKernel;
use splendor_protocol::{normalize_tool_invocation, ToolInvocation, ToolResponseEnvelope};
use splendor_scene::SceneDocument;
use splendor_security::ResourceLimits;
use splendor_storage::SplendorStore;

use cache::GeometryCache;
pub use cache::GeometryCacheStats;
pub use catalog::{tool_schema, TOOL_NAMES};
use catalog::{Access, Command, ToolDef};
use limiter::Limiter;

pub struct Engine {
    pub store: Arc<SplendorStore>,
    pub limits: ResourceLimits,
    pub jobs: splendor_jobs::JobScheduler,
    kernel: ManifoldMeshKernel,
    brep: TruckBrepKernel,
    compute: Limiter,
    geometry_cache: GeometryCache,
}

fn encode<T: Serialize>(value: T) -> Result<Value, SplendorError> {
    serde_json::to_value(value).map_err(|e| SplendorError::internal(e.to_string()))
}

impl Engine {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, SplendorError> {
        let store = Arc::new(SplendorStore::open(root)?);
        let limits = ResourceLimits::default();
        let jobs = splendor_jobs::JobScheduler::new(store.clone(), limits.clone());
        let slots = std::thread::available_parallelism().map_or(2, |n| n.get().max(2));
        let geometry_cache = GeometryCache::new(limits.max_geometry_cache_bytes);
        Ok(Self {
            store,
            limits,
            jobs,
            kernel: ManifoldMeshKernel::new(),
            brep: TruckBrepKernel,
            compute: Limiter::new(slots),
            geometry_cache,
        })
    }

    /// Run one tool call. Every transport goes through here.
    pub fn invoke(&self, name: &str, args: Value) -> ToolResponseEnvelope {
        let echo = args
            .get("request_id")
            .and_then(Value::as_str)
            .filter(|id| id.len() <= 128)
            .unwrap_or("invalid_request")
            .to_owned();
        match self.parse(name, args) {
            Err(error) => ToolResponseEnvelope::from_error(echo, error),
            Ok((call, tool, command)) => {
                self.execute(&call, tool, command).unwrap_or_else(|error| {
                    ToolResponseEnvelope::from_error(call.request_id.clone(), error)
                })
            }
        }
    }

    fn parse(
        &self,
        name: &str,
        args: Value,
    ) -> Result<(ToolInvocation, ToolDef, Command), SplendorError> {
        let tool = catalog::lookup(name).ok_or_else(|| catalog::unknown_tool(name))?;
        let size = serde_json::to_vec(&args)
            .map_err(|e| SplendorError::internal(e.to_string()))?
            .len();
        if size > self.limits.max_request_bytes {
            return Err(SplendorError::new(
                ErrorCode::ResourceLimitExceeded,
                format!(
                    "Request is {size} bytes; the limit is {}.",
                    self.limits.max_request_bytes
                ),
            ));
        }
        let Value::Object(args) = args else {
            return Err(SplendorError::invalid_argument(
                "Arguments must be an object",
            ));
        };
        let call = normalize_tool_invocation(name, args)?;
        let command = Command::parse(tool, call.parameters.clone())?;
        let mut missing = Vec::new();
        if tool.scene && call.scene_id.is_none() {
            missing.push(("scene_id".to_string(), "is required".to_string()));
        }
        if tool.access == Access::Mutation && call.expected_scene_version.is_none() {
            missing.push((
                "expected_scene_version".to_string(),
                "is required for mutations".to_string(),
            ));
        }
        if !missing.is_empty() {
            return Err(SplendorError::invalid_fields(name, missing));
        }
        Ok((call, tool, command))
    }

    fn execute(
        &self,
        call: &ToolInvocation,
        tool: ToolDef,
        command: Command,
    ) -> Result<ToolResponseEnvelope, SplendorError> {
        match tool.access {
            Access::Read | Access::Control => {
                let _slot = tool.heavy.then(|| self.compute.acquire());
                self.read(call, command)
            }
            Access::Write | Access::Mutation => self.write(call, tool, command),
        }
    }

    pub fn scene(&self, id: &str, branch: &str) -> Result<SceneDocument, SplendorError> {
        let b = self.store.get_branch(id, branch)?;
        self.store.load_scene_version(id, &b.head_version_id)
    }

    /// Head of the call's scene and branch, which must match `expected_scene_version` if given.
    fn head(&self, call: &ToolInvocation) -> Result<SceneDocument, SplendorError> {
        let scene_id = call
            .scene_id
            .as_deref()
            .ok_or_else(|| SplendorError::invalid_argument("Missing 'scene_id'"))?;
        let doc = self.scene(scene_id, call.effective_branch())?;
        if let Some(expected) = call.expected_scene_version.as_deref() {
            if expected != doc.version_id {
                return Err(SplendorError::version_conflict(
                    expected,
                    &doc.version_id,
                    call.effective_branch(),
                ));
            }
        }
        Ok(doc)
    }

    fn geometry(&self, doc: &SceneDocument, id: &str) -> Result<GeometryHandle, SplendorError> {
        let entity = doc
            .entities
            .get(id)
            .ok_or_else(|| SplendorError::entity_not_found(id))?;
        let reference = entity
            .authoritative_geometry()
            .ok_or_else(|| SplendorError::invalid_argument("Entity has no geometry"))?;
        self.load_resource(&reference.resource_id)?.ok_or_else(|| {
            SplendorError::new(
                ErrorCode::StorageCorruption,
                format!("Geometry '{}' is missing", reference.resource_id),
            )
        })
    }

    /// The verified geometry resource `resource_id`, from memory when already loaded.
    fn load_resource(&self, resource_id: &str) -> Result<Option<GeometryHandle>, SplendorError> {
        let Some(record) = self.store.geometry_record(resource_id)? else {
            return Ok(None);
        };
        let cached = match self.geometry_cache.get(&record.content_hash) {
            Some(cached) => cached,
            None => {
                let (handle, bytes) = self.store.read_geometry(&record)?;
                let handle = Arc::new(handle);
                self.geometry_cache
                    .insert(record.content_hash.clone(), handle.clone(), bytes);
                handle
            }
        };
        Ok(Some(record.bind(GeometryHandle::clone(&cached))?))
    }

    pub fn geometry_cache_stats(&self) -> GeometryCacheStats {
        self.geometry_cache.stats()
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

    /// Tessellated visible parts of `doc`, each geometry loaded once.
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
                let geometry = self.geometry(doc, id)?;
                Some(
                    self.kernel_for(&geometry)?
                        .tessellate(
                            &geometry,
                            TessellationOptions {
                                max_triangles: self.limits.max_triangles_per_entity,
                                ..Default::default()
                            },
                        )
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
}

fn world_meshes(parts: &[splendor_export::ExportablePart]) -> Vec<(String, MeshData)> {
    parts
        .iter()
        .filter_map(|p| p.world_mesh.clone().map(|m| (p.entity_id.clone(), m)))
        .collect()
}
