//! Transport-Agnostic Tool Request / Response Envelopes (`docs/AI_PROTOCOL.md` §2,
//! `schemas/tool-request.schema.json`).
//!
//! Every transport hands its arguments to [`normalize_tool_invocation`], which accepts either
//! the published request envelope or flat tool arguments, rejects envelope fields of the wrong
//! type instead of ignoring them, and fingerprints only what the caller sent so that a retry
//! with the same `request_id` is recognised.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use splendor_core::{new_id, sha256_hex, ProvenanceRecord, SplendorError};

use schemars::JsonSchema;

/// Version of the request envelope.
pub const PROTOCOL_VERSION: &str = "1.0";

/// Envelope fields accepted by every tool, in both forms.
pub const ENVELOPE_FIELDS: &[&str] = &[
    "protocol_version",
    "request_id",
    "scene_id",
    "branch_id",
    "expected_scene_version",
    "agent_id",
    "dry_run",
    "timeout_ms",
];

/// Envelope fields that a flat call may also carry next to the tool arguments.
pub const FLAT_OPERATION_FIELDS: &[&str] = &["operation_id", "seed"];

/// A tool call after envelope parsing.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolInvocation {
    pub tool_name: String,
    /// Idempotency key; generated when the caller sent none.
    pub request_id: String,
    pub scene_id: Option<String>,
    pub branch_id: Option<String>,
    pub expected_scene_version: Option<String>,
    pub agent_id: Option<String>,
    pub dry_run: bool,
    pub timeout_ms: Option<u64>,
    /// Recorded in the operation log; generated when the caller sent none.
    pub operation_id: String,
    pub operation_id_supplied: bool,
    pub seed: Option<u64>,
    /// Tool arguments without envelope fields.
    pub parameters: Map<String, Value>,
    /// Hash of the caller-supplied request, excluding `request_id` and `dry_run`.
    pub fingerprint: String,
}

impl ToolInvocation {
    pub fn effective_branch(&self) -> &str {
        self.branch_id.as_deref().unwrap_or("main")
    }
}

/// Parse tool arguments in either accepted shape:
/// 1. The request envelope (`{ request_id, scene_id?, branch_id?, expected_scene_version?,
///    operation: { operation_id, seed? }, parameters }`); `operation.parameters` and
///    `operation.tool_name` are also accepted.
/// 2. Flat calls (`{ request_id?, scene_id?, branch_id?, expected_scene_version?, ...args }`).
pub fn normalize_tool_invocation(
    tool_name: &str,
    mut raw: Map<String, Value>,
) -> Result<ToolInvocation, SplendorError> {
    let mut errors = Errors::default();
    // `operation` is also a flat boolean argument (a string), so only an object is an envelope.
    let envelope = raw.get("operation").is_some_and(Value::is_object);

    let protocol_version = errors.string(&mut raw, "protocol_version", 1..=16);
    if protocol_version
        .as_deref()
        .is_some_and(|v| v != PROTOCOL_VERSION)
    {
        errors.push(
            "protocol_version",
            format!("must be \"{PROTOCOL_VERSION}\""),
        );
    }
    let request_id = errors.string(&mut raw, "request_id", 8..=128);
    if request_id.as_deref().is_some_and(|id| {
        !id.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    }) {
        errors.push(
            "request_id",
            "may contain only letters, digits, '_' and '-'",
        );
    }
    let scene_id = errors.string(&mut raw, "scene_id", 1..=128);
    let branch_id = errors.string(&mut raw, "branch_id", 1..=128);
    let expected_scene_version = errors.string(&mut raw, "expected_scene_version", 1..=128);
    let agent_id = errors.string(&mut raw, "agent_id", 1..=256);
    let dry_run = errors.boolean(&mut raw, "dry_run").unwrap_or(false);
    let timeout_ms = errors.integer(&mut raw, "timeout_ms");
    if timeout_ms.is_some_and(|t| !(100..=3_600_000).contains(&t)) {
        errors.push("timeout_ms", "must be between 100 and 3600000");
    }

    let (operation_id, seed, parameters) = if envelope {
        let Some(Value::Object(mut operation)) = raw.remove("operation") else {
            return Err(SplendorError::invalid_argument(
                "operation must be an object",
            ));
        };
        let nested = raw.remove("parameters");
        errors.unknown(&raw, "");
        let operation_id = errors.string(&mut operation, "operation_id", 8..=128);
        if operation_id.is_none() {
            errors.push("operation.operation_id", "is required");
        }
        let seed = errors.integer(&mut operation, "seed");
        errors.string(&mut operation, "schema_version", 1..=16);
        if errors
            .string(&mut operation, "tool_name", 1..=128)
            .is_some_and(|name| name != tool_name)
        {
            errors.push("operation.tool_name", "does not match the invoked tool");
        }
        let inner = operation.remove("parameters");
        errors.unknown(&operation, "operation.");
        let parameters = match (nested, inner) {
            (Some(Value::Object(p)), None) | (None, Some(Value::Object(p))) => p,
            (Some(_), Some(_)) => {
                errors.push("parameters", "given both at the top level and in operation");
                Map::new()
            }
            (None, None) => {
                errors.push("parameters", "is required");
                Map::new()
            }
            _ => {
                errors.push("parameters", "must be an object");
                Map::new()
            }
        };
        (operation_id, seed, parameters)
    } else {
        let operation_id = errors.string(&mut raw, "operation_id", 8..=128);
        let seed = errors.integer(&mut raw, "seed");
        (operation_id, seed, raw)
    };
    errors.finish(tool_name)?;

    let fingerprint = json!({
        "tool": tool_name,
        "scene_id": scene_id,
        "branch_id": branch_id.as_deref().unwrap_or("main"),
        "expected_scene_version": expected_scene_version,
        "agent_id": agent_id,
        "timeout_ms": timeout_ms,
        "operation_id": operation_id,
        "seed": seed,
        "parameters": parameters,
    });
    let fingerprint = sha256_hex(
        &serde_json::to_vec(&fingerprint).map_err(|e| SplendorError::internal(e.to_string()))?,
    );

    Ok(ToolInvocation {
        tool_name: tool_name.to_string(),
        request_id: request_id.unwrap_or_else(|| new_id("req")),
        scene_id,
        branch_id,
        expected_scene_version,
        agent_id,
        dry_run,
        timeout_ms,
        operation_id_supplied: operation_id.is_some(),
        operation_id: operation_id.unwrap_or_else(|| new_id("op")),
        seed,
        parameters,
        fingerprint,
    })
}

/// Collects every envelope problem so a caller can fix them in one round trip.
#[derive(Default)]
struct Errors(Vec<(String, String)>);

impl Errors {
    fn push(&mut self, field: &str, message: impl Into<String>) {
        self.0.push((field.to_string(), message.into()));
    }

    /// Remove an optional field; JSON `null` counts as absent.
    fn take(&mut self, map: &mut Map<String, Value>, key: &str) -> Option<Value> {
        map.remove(key).filter(|v| !v.is_null())
    }

    fn string(
        &mut self,
        map: &mut Map<String, Value>,
        key: &str,
        length: std::ops::RangeInclusive<usize>,
    ) -> Option<String> {
        match self.take(map, key)? {
            Value::String(s) if length.contains(&s.chars().count()) => Some(s),
            Value::String(_) => {
                self.push(
                    key,
                    format!("must be {} to {} characters", length.start(), length.end()),
                );
                None
            }
            _ => {
                self.push(key, "must be a string");
                None
            }
        }
    }

    fn boolean(&mut self, map: &mut Map<String, Value>, key: &str) -> Option<bool> {
        let value = self.take(map, key)?;
        let parsed = value.as_bool();
        if parsed.is_none() {
            self.push(key, "must be true or false");
        }
        parsed
    }

    fn integer(&mut self, map: &mut Map<String, Value>, key: &str) -> Option<u64> {
        let value = self.take(map, key)?;
        let parsed = value.as_u64();
        if parsed.is_none() {
            self.push(key, "must be a non-negative integer");
        }
        parsed
    }

    fn unknown(&mut self, map: &Map<String, Value>, prefix: &str) {
        for key in map.keys() {
            self.0
                .push((format!("{prefix}{key}"), "is not a known field".to_string()));
        }
    }

    fn finish(self, tool_name: &str) -> Result<(), SplendorError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(SplendorError::invalid_fields(tool_name, self.0))
        }
    }
}

/// Structured tool response envelope (`docs/AI_PROTOCOL.md` §3).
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

/// Metadata + JSON Schema descriptor for discoverable tools (`docs/AI_PROTOCOL.md` §8).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCatalogEntry {
    pub name: String,
    pub description: String,
    pub mutates_scene: bool,
    pub input_schema: serde_json::Value,
}
