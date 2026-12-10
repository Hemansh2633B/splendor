//! Transport-Agnostic Tool Request / Response Envelopes (`docs/MCP_INTERFACE.md` §3,
//! `schemas/tool-request.schema.json`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::{new_id, ErrorCode, ProvenanceRecord, SplendorError};

/// Canonical mutating/read tool request envelope strictly matching `schemas/tool-request.schema.json`
/// (`additionalProperties: false`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ToolRequestEnvelope {
    pub request_id: String,
    pub scene_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_scene_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dry_run: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    pub operation: OperationDescriptor,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OperationDescriptor {
    pub operation_id: String,
    pub tool_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    pub parameters: serde_json::Map<String, serde_json::Value>,
}

impl ToolRequestEnvelope {
    pub fn validate(&self) -> Result<(), SplendorError> {
        if self.request_id.len() < 8 || self.request_id.len() > 128 {
            return Err(SplendorError::invalid_argument(
                "request_id must be between 8 and 128 characters.",
            ));
        }
        if !self
            .request_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(SplendorError::invalid_argument(
                "request_id contains disallowed characters.",
            ));
        }
        if self.operation.operation_id.len() < 8 || self.operation.operation_id.len() > 128 {
            return Err(SplendorError::invalid_argument(
                "operation.operation_id must be between 8 and 128 characters.",
            ));
        }
        if let Some(t) = self.timeout_ms {
            if !(100..=3_600_000).contains(&t) {
                return Err(SplendorError::invalid_argument(
                    "timeout_ms must be between 100 and 3600000.",
                ));
            }
        }
        Ok(())
    }

    pub fn effective_branch(&self) -> &str {
        self.branch_id.as_deref().unwrap_or("main")
    }
}

/// Structured tool response envelope (`docs/MCP_INTERFACE.md` §3.2).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ToolResponseEnvelope {
    pub status: ResponseStatus,
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scene_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resulting_scene_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub created_entities: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modified_entities: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deleted_entities: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<ProvenanceRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<SplendorError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ResponseStatus {
    Ok,
    Error,
}

impl ToolResponseEnvelope {
    pub fn ok(request_id: impl Into<String>, data: serde_json::Value) -> Self {
        Self {
            status: ResponseStatus::Ok,
            request_id: request_id.into(),
            scene_id: None,
            branch_id: None,
            resulting_scene_version: None,
            operation_id: None,
            created_entities: Vec::new(),
            modified_entities: Vec::new(),
            deleted_entities: Vec::new(),
            warnings: Vec::new(),
            data: Some(data),
            provenance: None,
            error: None,
        }
    }

    pub fn from_error(request_id: impl Into<String>, err: SplendorError) -> Self {
        Self {
            status: ResponseStatus::Error,
            request_id: request_id.into(),
            scene_id: None,
            branch_id: None,
            resulting_scene_version: None,
            operation_id: None,
            created_entities: Vec::new(),
            modified_entities: Vec::new(),
            deleted_entities: Vec::new(),
            warnings: Vec::new(),
            data: None,
            provenance: None,
            error: Some(err),
        }
    }
}

/// Normalize flat MCP/CLI tool arguments into a `ToolRequestEnvelope` or extract tool-level params.
/// Supports both:
/// 1. Full canonical `ToolRequestEnvelope` (`{ request_id, scene_id, operation: { ... } }`)
/// 2. Ergonomic flat tool calls (`{ request_id?, scene_id?, branch_id?, expected_scene_version?, ...params }`)
pub fn normalize_tool_invocation(
    tool_name: &str,
    mut raw_args: serde_json::Map<String, serde_json::Value>,
) -> Result<ToolRequestEnvelope, SplendorError> {
    if raw_args
        .get("operation")
        .is_some_and(serde_json::Value::is_object)
    {
        let env: ToolRequestEnvelope = serde_json::from_value(serde_json::Value::Object(raw_args))
            .map_err(|e| {
                SplendorError::new(
                    ErrorCode::InvalidArgument,
                    format!("Malformed ToolRequestEnvelope: {e}"),
                )
            })?;
        env.validate()?;
        if env.operation.tool_name != tool_name {
            return Err(SplendorError::invalid_argument(
                "Envelope tool_name does not match invoked tool",
            ));
        }
        return Ok(env);
    }

    let request_id = raw_args
        .remove("request_id")
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| new_id("req"));
    let scene_id = raw_args
        .remove("scene_id")
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| "system".to_string());
    let branch_id = raw_args
        .remove("branch_id")
        .and_then(|v| v.as_str().map(str::to_string));
    let expected_scene_version = raw_args
        .remove("expected_scene_version")
        .and_then(|v| v.as_str().map(str::to_string));
    let agent_id = raw_args
        .remove("agent_id")
        .and_then(|v| v.as_str().map(str::to_string));
    let dry_run = raw_args.remove("dry_run").and_then(|v| v.as_bool());
    let timeout_ms = raw_args.remove("timeout_ms").and_then(|v| v.as_u64());
    let operation_id = raw_args
        .remove("operation_id")
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| new_id("op"));
    let seed = raw_args.remove("seed").and_then(|v| v.as_u64());

    let env = ToolRequestEnvelope {
        request_id,
        scene_id,
        branch_id,
        expected_scene_version,
        agent_id,
        dry_run,
        timeout_ms,
        operation: OperationDescriptor {
            operation_id,
            tool_name: tool_name.to_string(),
            seed,
            parameters: raw_args,
        },
    };
    env.validate()?;
    Ok(env)
}

/// Metadata + JSON Schema descriptor for discoverable tools (`docs/MCP_INTERFACE.md` §1-2).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCatalogEntry {
    pub name: String,
    pub description: String,
    pub mutates_scene: bool,
    pub input_schema: serde_json::Value,
}
