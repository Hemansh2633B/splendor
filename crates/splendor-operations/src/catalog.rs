//! The public tool catalog: every tool's arguments as a typed structure.
//!
//! The same definitions validate calls at runtime and generate the JSON Schemas published by MCP
//! discovery, so the advertised contract and the enforced one cannot drift apart (`D-14`).

use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Map, Value};
use splendor_core::{SplendorError, Transform3D};
use splendor_kernel::{BooleanOperation, PrimitiveSpec};
use splendor_kernel_brep::{BrepFeaturePlan, TopologyReference, TopologySelector};
use splendor_scene::MaterialDef;
use splendor_storage::ReviewAnnotation;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct NoArgs {}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateScene {
    /// Scene ID; `scene_id` is accepted as an alias. Generated when omitted.
    pub id: Option<String>,
    pub name: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Snapshot {
    pub label: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Diff {
    pub from_version: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreatePrimitive {
    pub entity_id: Option<String>,
    pub name: Option<String>,
    pub tags: Option<Vec<String>>,
    pub spec: PrimitiveSpec,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Loft {
    pub entity_id: Option<String>,
    pub name: Option<String>,
    pub tags: Option<Vec<String>>,
    /// Cross-section rings of `[x, y, z]` points, the same number in each. Point `i` of one
    /// ring joins point `i` of the next, and the ends are capped.
    #[schemars(length(min = 2, max = 256))]
    pub sections: Vec<Vec<[f64; 3]>>,
    /// Join the last section back to the first instead of capping, for ring-shaped solids.
    /// Needs at least 3 sections.
    pub closed: Option<bool>,
    /// Samples per control segment `[between sections, around a ring]`, 1 to 32. The default
    /// `[1, 1]` gives flat faces; higher values follow a smooth curve through the points.
    pub subdivisions: Option<[u32; 2]>,
    /// Ring point indices that keep a sharp edge when subdivided.
    pub sharp_points: Option<Vec<usize>>,
    /// Section indices that keep a sharp edge when subdivided.
    pub sharp_sections: Option<Vec<usize>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Extrude {
    #[schemars(length(min = 3, max = 256))]
    pub points_mm: Vec<[f64; 2]>,
    #[schemars(range(min = 0.01, max = 10000))]
    pub height_mm: f64,
    pub entity_id: Option<String>,
    pub name: Option<String>,
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Revolve {
    #[schemars(length(min = 3, max = 256))]
    pub points_mm: Vec<[f64; 2]>,
    pub entity_id: Option<String>,
    pub name: Option<String>,
    pub tags: Option<Vec<String>>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetTransform {
    pub entity_id: String,
    pub transform: Transform3D,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Boolean {
    pub lhs: String,
    pub rhs: String,
    pub operation: BooleanOperation,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BrepBoolean {
    pub lhs: String,
    pub rhs: String,
    pub operation: BooleanOperation,
    #[schemars(range(min = 0.01, max = 1.0))]
    pub tolerance_mm: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Entity {
    pub entity_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntityTolerance {
    pub entity_id: String,
    /// Defaults to 0.05 mm.
    #[schemars(range(min = 0.01, max = 1.0))]
    pub tolerance_mm: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Rebuild {
    pub entity_id: String,
    pub plan: BrepFeaturePlan,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TopologyQuery {
    pub entity_id: String,
    pub expected_resource_id: Option<String>,
    pub selector: Option<TopologySelector>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TopologyResolve {
    pub entity_id: String,
    pub expected_resource_id: Option<String>,
    pub selector: Option<TopologySelector>,
    pub reference: TopologyReference,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TopologyLineage {
    pub entity_id: String,
    pub expected_resource_id: Option<String>,
    pub source_resource_id: Option<String>,
    /// Refuse unless the current geometry was produced by this operation. A caller-supplied
    /// `operation_id` is checked the same way.
    pub expected_operation_id: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Face {
    pub entity_id: String,
    pub face_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub entity_id: String,
    pub edge_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AssignMaterial {
    pub entity_id: String,
    pub material: MaterialDef,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Job {
    pub job_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateExport {
    #[schemars(extend("enum" = ["glb", "stl", "obj", "step", "iges", "fbx", "usd", "usda", "3mf"]))]
    pub format: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct VerifyExport {
    pub export_id: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateAnnotation {
    pub annotation: ReviewAnnotation,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListAnnotations {
    pub asset_id: Option<String>,
    pub scene_version: Option<String>,
}

/// How a tool interacts with persisted state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Has no side effects.
    Read,
    /// Changes job state; naturally idempotent.
    Control,
    /// Persists records or artifacts; applied at most once per `request_id`.
    Write,
    /// A write that publishes a new scene version and requires `expected_scene_version`.
    Mutation,
}

macro_rules! catalog {
    ($($variant:ident($args:ty) = $name:literal, $access:ident, scene: $scene:literal, heavy: $heavy:literal;)+) => {
        /// A parsed, validated tool call.
        #[derive(Debug)]
        pub enum Command {
            $($variant($args),)+
        }

        /// Every tool name, in catalog order.
        pub const TOOL_NAMES: &[&str] = &[$($name),+];

        /// Static properties of one tool.
        #[derive(Debug, Clone, Copy)]
        pub struct ToolDef {
            pub name: &'static str,
            pub access: Access,
            /// Requires `scene_id`.
            pub scene: bool,
            /// Runs geometry work and takes a compute slot.
            pub heavy: bool,
        }

        pub fn lookup(name: &str) -> Option<ToolDef> {
            match name {
                $($name => Some(ToolDef { name: $name, access: Access::$access, scene: $scene, heavy: $heavy }),)+
                _ => None,
            }
        }

        impl Command {
            /// Validate `parameters` against the tool's argument type.
            pub fn parse(tool: ToolDef, parameters: Map<String, Value>) -> Result<Self, SplendorError> {
                Ok(match tool.name {
                    $($name => Self::$variant(arguments(tool.name, parameters)?),)+
                    other => return Err(unknown_tool(other)),
                })
            }
        }

        fn argument_schema(name: &str) -> Option<schemars::Schema> {
            match name {
                $($name => Some(schemars::schema_for!($args)),)+
                _ => None,
            }
        }
    };
}

catalog! {
    Capabilities(NoArgs) = "system.capabilities", Read, scene: false, heavy: false;
    CreateScene(CreateScene) = "scene.create", Write, scene: false, heavy: false;
    ListScenes(NoArgs) = "scene.list", Read, scene: false, heavy: false;
    InspectScene(NoArgs) = "scene.inspect", Read, scene: true, heavy: false;
    SceneBounds(NoArgs) = "scene.bounds", Read, scene: true, heavy: false;
    Snapshot(Snapshot) = "scene.snapshot", Write, scene: true, heavy: false;
    Diff(Diff) = "scene.diff", Read, scene: true, heavy: false;
    CreatePrimitive(CreatePrimitive) = "geometry.primitive.create", Mutation, scene: true, heavy: true;
    Loft(Loft) = "geometry.loft", Mutation, scene: true, heavy: true;
    Transform(SetTransform) = "geometry.transform", Mutation, scene: true, heavy: true;
    Boolean(Boolean) = "geometry.boolean", Mutation, scene: true, heavy: true;
    Inspect(Entity) = "geometry.inspect", Read, scene: true, heavy: true;
    CreateBrepPrimitive(CreatePrimitive) = "geometry.brep.primitive.create", Mutation, scene: true, heavy: true;
    Extrude(Extrude) = "geometry.brep.extrude", Mutation, scene: true, heavy: true;
    Revolve(Revolve) = "geometry.brep.revolve", Mutation, scene: true, heavy: true;
    BrepBoolean(BrepBoolean) = "geometry.brep.boolean", Mutation, scene: true, heavy: true;
    Rebuild(Rebuild) = "geometry.brep.feature.rebuild", Mutation, scene: true, heavy: true;
    BrepInspect(Entity) = "geometry.brep.inspect", Read, scene: true, heavy: true;
    BrepValidate(Entity) = "geometry.brep.validate", Read, scene: true, heavy: true;
    MassProperties(EntityTolerance) = "geometry.brep.mass_properties", Read, scene: true, heavy: true;
    TopologyQuery(Box<TopologyQuery>) = "geometry.brep.topology.query", Read, scene: true, heavy: true;
    TopologyResolve(Box<TopologyResolve>) = "geometry.brep.topology.resolve", Read, scene: true, heavy: true;
    TopologyLineage(TopologyLineage) = "geometry.brep.topology.lineage", Read, scene: true, heavy: true;
    FaceInspect(Face) = "geometry.brep.face.inspect", Read, scene: true, heavy: true;
    EdgeInspect(Edge) = "geometry.brep.edge.inspect", Read, scene: true, heavy: true;
    Tessellate(EntityTolerance) = "geometry.brep.tessellate", Read, scene: true, heavy: true;
    ExportStep(Entity) = "geometry.brep.export.step", Write, scene: true, heavy: true;
    AssignMaterial(AssignMaterial) = "material.assign", Mutation, scene: true, heavy: false;
    RunQa(NoArgs) = "qa.run", Write, scene: true, heavy: true;
    SubmitQa(NoArgs) = "qa.submit", Write, scene: true, heavy: true;
    ListJobs(NoArgs) = "jobs.list", Read, scene: false, heavy: false;
    GetJob(Job) = "jobs.get", Read, scene: false, heavy: false;
    CancelJob(Job) = "jobs.cancel", Control, scene: false, heavy: false;
    CreateExport(CreateExport) = "export.create", Write, scene: true, heavy: true;
    VerifyExport(VerifyExport) = "export.verify", Read, scene: false, heavy: false;
    CreateBundle(NoArgs) = "viewer.bundle.create", Write, scene: true, heavy: true;
    ListBundles(NoArgs) = "viewer.bundle.list", Read, scene: false, heavy: false;
    CreateAnnotation(CreateAnnotation) = "viewer.annotation.create", Write, scene: false, heavy: false;
    ListAnnotations(ListAnnotations) = "viewer.annotation.list", Read, scene: false, heavy: false;
}

pub fn unknown_tool(name: &str) -> SplendorError {
    SplendorError::unsupported(format!(
        "Unknown tool '{name}'. system.capabilities lists the supported tools."
    ))
}

fn arguments<T: DeserializeOwned>(
    tool: &str,
    parameters: Map<String, Value>,
) -> Result<T, SplendorError> {
    serde_path_to_error::deserialize(Value::Object(parameters)).map_err(|e| {
        let path = e.path().to_string();
        let field = if path == "." {
            "arguments".to_string()
        } else {
            path
        };
        SplendorError::invalid_fields(tool, vec![(field, e.into_inner().to_string())])
    })
}

/// The flat input schema of `name` as published by MCP discovery: its arguments plus the
/// envelope fields. Unknown tools get an empty closed object.
pub fn tool_schema(name: &str) -> Value {
    let mut schema = argument_schema(name)
        .and_then(|s| serde_json::to_value(s).ok())
        .unwrap_or_else(|| json!({"type": "object"}));
    let Some(root) = schema.as_object_mut() else {
        return schema;
    };
    root.remove("$schema");
    root.remove("title");
    root.insert("type".into(), json!("object"));
    root.insert("additionalProperties".into(), json!(false));
    let text = json!({"type": "string", "minLength": 1, "maxLength": 128});
    let properties = root
        .entry("properties")
        .or_insert_with(|| json!({}))
        .as_object_mut();
    if let Some(properties) = properties {
        for (key, value) in [
            (
                "protocol_version",
                json!({"const": splendor_protocol::PROTOCOL_VERSION}),
            ),
            (
                "request_id",
                json!({"type": "string", "minLength": 8, "maxLength": 128, "pattern": "^[A-Za-z0-9_-]+$",
                       "description": "Idempotency key: retry with the same value to apply a write once."}),
            ),
            (
                "operation_id",
                json!({"type": "string", "minLength": 8, "maxLength": 128}),
            ),
            ("seed", json!({"type": "integer", "minimum": 0})),
            ("scene_id", text.clone()),
            ("branch_id", text.clone()),
            ("expected_scene_version", text.clone()),
            (
                "agent_id",
                json!({"type": "string", "minLength": 1, "maxLength": 256}),
            ),
            ("dry_run", json!({"type": "boolean"})),
            (
                "timeout_ms",
                json!({"type": "integer", "minimum": 100, "maximum": 3_600_000}),
            ),
        ] {
            properties.entry(key).or_insert(value);
        }
    }
    let mut required: Vec<Value> = root
        .get("required")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(tool) = lookup(name) {
        if tool.scene {
            required.push(json!("scene_id"));
        }
        if tool.access == Access::Mutation {
            required.push(json!("expected_scene_version"));
        }
    }
    root.insert("required".into(), Value::Array(required));
    schema
}
