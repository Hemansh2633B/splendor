//! Transactional SQLite + Content-Addressed Artifact Storage (`Section 14`, `docs/ARCHITECTURE.md` §8).
//!
//! Persists:
//! - Projects & Scene versions (immutable snapshots)
//! - Branches (`main`, candidate branches)
//! - Atomic operation history & deterministic replay records
//! - Idempotency keys (`request_id -> payload_hash + response`)
//! - Content-addressed geometry blobs (`blobs/<sha256>.json`)
//! - QA reports
//! - Exported artifacts (`exports/<export_id>/...`)
//! - Review bundles (`bundles/<asset_id>/manifest.json`, `model.glb`, `contact_sheet.svg`, `report.json`)
//! - Spatial review annotations (strictly matching `schemas/review-annotation.schema.json`)
//! - Reviewer approval / sign-off records
//! - Job records (`QUEUED`, `RUNNING`, `SUCCEEDED`, `FAILED`, `CANCEL_REQUESTED`, `CANCELLED`, `TIMED_OUT`)
//! - Project backup / recovery (`VACUUM INTO` + blob copy)

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::{sha256_hex, BoundingBox3D, CoordinateConvention, SplendorError, UnitSystem};
use splendor_export::ExportArtifactMetadata;
use splendor_kernel::GeometryHandle;
use splendor_qa::{QaReport, ValidationSummary};
use splendor_scene::{BranchInfo, SceneDocument, SceneLock, SnapshotRecord};
use splendor_security::{resolve_confined_path, validate_safe_identifier};

/// Spatial review annotation strictly conforming to `schemas/review-annotation.schema.json`
/// (`additionalProperties: false`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewAnnotation {
    pub annotation_id: String,
    pub asset_id: String,
    pub scene_version: String,
    pub created_at: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_id: Option<String>,
    pub position: AnnotationPosition,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera_pose: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entity_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub topology_ref: Option<serde_json::Value>,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<AnnotationCategory>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<AnnotationSeverity>,
    pub status: AnnotationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linked_operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution_note: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct AnnotationPosition {
    pub value: [f64; 3],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub frame: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationCategory {
    Geometry,
    Dimension,
    Material,
    Assembly,
    Visual,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationSeverity {
    Info,
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationStatus {
    Open,
    Acknowledged,
    Resolved,
    Rejected,
}

/// Review bundle manifest strictly conforming to `schemas/review-manifest.schema.json`
/// (`additionalProperties: false`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReviewManifest {
    pub manifest_version: String,
    pub asset_id: String,
    pub scene_id: String,
    pub scene_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created_at: Option<DateTime<Utc>>,
    pub units: UnitSystem,
    pub coordinates: CoordinateConvention,
    pub files: Vec<ManifestFileEntry>,
    pub parts: Vec<ManifestPartEntry>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_summary: Option<ValidationSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ManifestFileEntry {
    pub role: ManifestFileRole,
    pub path: String,
    pub media_type: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ManifestFileRole {
    Model,
    Thumbnail,
    Report,
    ContactSheet,
    Other,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ManifestPartEntry {
    pub entity_id: String,
    pub name: String,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<BoundingBox3D>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub material_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub representation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dimensions: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub validation_state: Option<String>,
}

/// Reviewer approval / sign-off decision (`viewer.approval.record`, `Feature #100`, `#105`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReviewApprovalRecord {
    pub approval_id: String,
    pub asset_id: String,
    pub scene_id: String,
    pub scene_version: String,
    pub reviewer_id: String,
    pub decision: ApprovalDecision,
    pub checklist_verified: Vec<String>,
    pub notes: String,
    pub release_hash: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ApprovalDecision {
    Approved,
    ChangesRequested,
    ConditionallyApproved,
    Rejected,
}

/// Atomic operation log entry (`Section 6`, `docs/ARCHITECTURE.md` §5).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct OperationLogRecord {
    pub sequence_id: i64,
    pub operation_id: String,
    pub request_id: String,
    pub scene_id: String,
    pub branch_id: String,
    pub tool_name: String,
    pub expected_scene_version: String,
    pub resulting_scene_version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seed: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    pub parameters: serde_json::Value,
    pub backend: String,
    pub backend_version: String,
    pub duration_ms: u64,
    pub created_at: DateTime<Utc>,
}

/// Job state (`Section 10`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JobState {
    Queued,
    Running,
    Succeeded,
    Failed,
    CancelRequested,
    Cancelled,
    TimedOut,
}

/// Asynchronous job record persisted in SQLite (`Section 10`).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct JobRecord {
    pub job_id: String,
    pub job_type: String,
    pub scene_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch_id: Option<String>,
    pub input_scene_version: String,
    pub state: JobState,
    pub progress_percent: f64,
    pub stage: String,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub execution_time_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<SplendorError>,
}

/// Thread-safe transactional storage handle.
pub struct SplendorStore {
    root_dir: PathBuf,
    conn: Mutex<Connection>,
}

impl SplendorStore {
    /// Open or initialize a persistent Splendor project workspace at `root_dir`.
    pub fn open(root_dir: impl AsRef<Path>) -> Result<Self, SplendorError> {
        let root = root_dir.as_ref().to_path_buf();
        fs::create_dir_all(root.join("blobs"))
            .map_err(|e| SplendorError::storage(format!("Failed creating blobs dir: {e}")))?;
        fs::create_dir_all(root.join("exports"))
            .map_err(|e| SplendorError::storage(format!("Failed creating exports dir: {e}")))?;
        fs::create_dir_all(root.join("bundles"))
            .map_err(|e| SplendorError::storage(format!("Failed creating bundles dir: {e}")))?;
        fs::create_dir_all(root.join("renders"))
            .map_err(|e| SplendorError::storage(format!("Failed creating renders dir: {e}")))?;

        let db_path = root.join("splendor.sqlite");
        let conn = Connection::open(&db_path)
            .map_err(|e| SplendorError::storage(format!("SQLite open failed: {e}")))?;
        conn.execute_batch(
            "PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA busy_timeout = 5000;",
        )
        .map_err(|e| SplendorError::storage(format!("SQLite pragma init failed: {e}")))?;

        let store = Self {
            root_dir: root,
            conn: Mutex::new(conn),
        };
        store.init_schema()?;
        Ok(store)
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    fn init_schema(&self) -> Result<(), SplendorError> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS scenes (
                scene_id TEXT PRIMARY KEY,
                name TEXT NOT NULL,
                created_at TEXT NOT NULL,
                version_counter INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS scene_versions (
                scene_id TEXT NOT NULL,
                version_id TEXT NOT NULL,
                created_at TEXT NOT NULL,
                document_json TEXT NOT NULL,
                PRIMARY KEY (scene_id, version_id)
            );

            CREATE TABLE IF NOT EXISTS branches (
                scene_id TEXT NOT NULL,
                branch_id TEXT NOT NULL,
                head_version_id TEXT NOT NULL,
                base_version_id TEXT,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                description TEXT,
                PRIMARY KEY (scene_id, branch_id)
            );

            CREATE TABLE IF NOT EXISTS snapshots (
                snapshot_id TEXT PRIMARY KEY,
                scene_id TEXT NOT NULL,
                version_id TEXT NOT NULL,
                label TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS operations (
                sequence_id INTEGER PRIMARY KEY AUTOINCREMENT,
                operation_id TEXT NOT NULL UNIQUE,
                request_id TEXT NOT NULL,
                scene_id TEXT NOT NULL,
                branch_id TEXT NOT NULL,
                tool_name TEXT NOT NULL,
                expected_scene_version TEXT NOT NULL,
                resulting_scene_version TEXT NOT NULL,
                seed INTEGER,
                agent_id TEXT,
                parameters_json TEXT NOT NULL,
                backend TEXT NOT NULL,
                backend_version TEXT NOT NULL,
                duration_ms INTEGER NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS idempotency_keys (
                request_id TEXT PRIMARY KEY,
                payload_hash TEXT NOT NULL,
                response_json TEXT NOT NULL,
                created_at TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS geometry_resources (
                resource_id TEXT PRIMARY KEY,
                content_hash TEXT NOT NULL,
                representation TEXT NOT NULL,
                backend TEXT NOT NULL,
                backend_version TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS qa_reports (
                report_id TEXT PRIMARY KEY,
                scene_id TEXT NOT NULL,
                scene_version TEXT NOT NULL,
                created_at TEXT NOT NULL,
                report_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS exports (
                export_id TEXT PRIMARY KEY,
                scene_id TEXT NOT NULL,
                scene_version TEXT NOT NULL,
                format TEXT NOT NULL,
                created_at TEXT NOT NULL,
                metadata_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS review_bundles (
                asset_id TEXT PRIMARY KEY,
                scene_id TEXT NOT NULL,
                scene_version TEXT NOT NULL,
                created_at TEXT NOT NULL,
                manifest_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS annotations (
                annotation_id TEXT PRIMARY KEY,
                asset_id TEXT NOT NULL,
                scene_version TEXT NOT NULL,
                created_at TEXT NOT NULL,
                status TEXT NOT NULL,
                annotation_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS approvals (
                approval_id TEXT PRIMARY KEY,
                asset_id TEXT NOT NULL,
                scene_version TEXT NOT NULL,
                created_at TEXT NOT NULL,
                approval_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS locks (
                lock_id TEXT PRIMARY KEY,
                scene_id TEXT NOT NULL,
                branch_id TEXT NOT NULL,
                owner_agent_id TEXT NOT NULL,
                expires_at TEXT NOT NULL,
                lock_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS jobs (
                job_id TEXT PRIMARY KEY,
                scene_id TEXT NOT NULL,
                state TEXT NOT NULL,
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                job_json TEXT NOT NULL
            );",
        )
        .map_err(|e| SplendorError::storage(format!("SQLite schema migration failed: {e}")))?;
        Ok(())
    }

    /// Check idempotency record by `request_id`.
    /// - Returns `Ok(Some(cached_json))` if `request_id` matches the same `payload_hash`.
    /// - Returns `Err(IDEMPOTENCY_KEY_REUSED)` if `request_id` was used with a different payload.
    /// - Returns `Ok(None)` if unseen.
    pub fn check_idempotency(
        &self,
        request_id: &str,
        payload_hash: &str,
    ) -> Result<Option<serde_json::Value>, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let row: Option<(String, String)> = conn
            .query_row(
                "SELECT payload_hash, response_json FROM idempotency_keys WHERE request_id = ?1",
                params![request_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?;

        match row {
            None => Ok(None),
            Some((existing_hash, resp_str)) => {
                if existing_hash != payload_hash {
                    Err(SplendorError::idempotency_reused(request_id))
                } else {
                    let val = serde_json::from_str(&resp_str)
                        .map_err(|e| SplendorError::storage(e.to_string()))?;
                    Ok(Some(val))
                }
            }
        }
    }

    pub fn save_idempotency(
        &self,
        request_id: &str,
        payload_hash: &str,
        response: &serde_json::Value,
    ) -> Result<(), SplendorError> {
        let conn = self.conn.lock().unwrap();
        let json_str =
            serde_json::to_string(response).map_err(|e| SplendorError::storage(e.to_string()))?;
        conn.execute(
            "INSERT OR REPLACE INTO idempotency_keys (request_id, payload_hash, response_json, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![request_id, payload_hash, json_str, Utc::now().to_rfc3339()],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(())
    }

    /// Persist a content-addressed `GeometryHandle` atomically (write temp -> rename -> DB index).
    pub fn store_geometry(&self, handle: &GeometryHandle) -> Result<(), SplendorError> {
        validate_safe_identifier(&handle.resource_id, "resource_id")?;
        validate_safe_identifier(&handle.content_hash, "content_hash")?;

        let payload = serde_json::to_vec(&handle.payload)
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        if sha256_hex(&payload) != handle.content_hash {
            return Err(SplendorError::storage(
                "Refusing geometry with incorrect content hash",
            ));
        }
        let rel = PathBuf::from("blobs").join(format!("{}.json", handle.content_hash));
        let blob_path = resolve_confined_path(&self.root_dir, &rel)?;
        if !blob_path.exists() {
            let bytes = serde_json::to_vec(handle)
                .map_err(|e| SplendorError::storage(format!("Geometry serialize failed: {e}")))?;
            write_atomic(&blob_path, &bytes)?;
        }

        let conn = self.conn.lock().unwrap();
        let existing:Option<(String,String,String)>=conn.query_row("SELECT content_hash,backend,backend_version FROM geometry_resources WHERE resource_id=?1",params![handle.resource_id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).optional().map_err(|e|SplendorError::storage(e.to_string()))?;
        if existing.is_some_and(|(hash, backend, version)| {
            hash != handle.content_hash
                || backend != handle.backend_name
                || version != handle.backend_version
        }) {
            return Err(SplendorError::storage(
                "Geometry resource IDs are immutable; publish a new resource",
            ));
        }
        conn.execute(
            "INSERT OR IGNORE INTO geometry_resources (resource_id, content_hash, representation, backend, backend_version)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                handle.resource_id,
                handle.content_hash,
                handle.representation().as_str(),
                handle.backend_name,
                handle.backend_version
            ],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(())
    }

    pub fn load_geometry(
        &self,
        resource_id: &str,
    ) -> Result<Option<GeometryHandle>, SplendorError> {
        let hash_opt: Option<(String, String, String, String)> = {
            let conn = self.conn.lock().unwrap();
            conn.query_row(
                "SELECT content_hash, representation, backend, backend_version FROM geometry_resources WHERE resource_id = ?1",
                params![resource_id],
                |r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?
        };
        let Some((hash, representation, backend, backend_version)) = hash_opt else {
            return Ok(None);
        };
        let rel = PathBuf::from("blobs").join(format!("{hash}.json"));
        let blob_path = resolve_confined_path(&self.root_dir, &rel)?;
        let bytes = fs::read(&blob_path).map_err(|e| {
            SplendorError::storage(format!(
                "Missing geometry blob '{}': {e}",
                blob_path.display()
            ))
        })?;
        let mut handle: GeometryHandle = serde_json::from_slice(&bytes)
            .map_err(|e| SplendorError::storage(format!("Corrupt geometry blob: {e}")))?;
        let payload = serde_json::to_vec(&handle.payload)
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        if sha256_hex(&payload) != hash
            || handle.content_hash != hash
            || handle.representation().as_str() != representation
            || handle.backend_name != backend
            || handle.backend_version != backend_version
        {
            return Err(SplendorError::storage(
                "Geometry blob failed SHA-256 integrity verification",
            ));
        }
        handle.resource_id = resource_id.to_string();
        Ok(Some(handle))
    }

    /// Create a brand-new scene with initial `main` branch at `scene_v00001`.
    pub fn create_scene(&self, doc: &SceneDocument) -> Result<BranchInfo, SplendorError> {
        validate_safe_identifier(&doc.scene_id, "scene_id")?;
        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .transaction()
            .map_err(|e| SplendorError::storage(e.to_string()))?;

        let exists: Option<String> = tx
            .query_row(
                "SELECT scene_id FROM scenes WHERE scene_id = ?1",
                params![doc.scene_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        if exists.is_some() {
            return Err(SplendorError::invalid_argument(format!(
                "Scene '{}' already exists.",
                doc.scene_id
            )));
        }

        let now = Utc::now();
        let doc_json =
            serde_json::to_string(doc).map_err(|e| SplendorError::storage(e.to_string()))?;

        tx.execute(
            "INSERT INTO scenes (scene_id, name, created_at, version_counter) VALUES (?1, ?2, ?3, 1)",
            params![doc.scene_id, doc.name, now.to_rfc3339()],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;

        tx.execute(
            "INSERT INTO scene_versions (scene_id, version_id, created_at, document_json)
             VALUES (?1, ?2, ?3, ?4)",
            params![doc.scene_id, doc.version_id, now.to_rfc3339(), doc_json],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;

        let branch = BranchInfo {
            branch_id: "main".to_string(),
            scene_id: doc.scene_id.clone(),
            head_version_id: doc.version_id.clone(),
            base_version_id: None,
            created_at: now,
            updated_at: now,
            description: Some("Default primary branch".to_string()),
        };

        tx.execute(
            "INSERT INTO branches (scene_id, branch_id, head_version_id, base_version_id, created_at, updated_at, description)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                branch.scene_id,
                branch.branch_id,
                branch.head_version_id,
                branch.base_version_id,
                branch.created_at.to_rfc3339(),
                branch.updated_at.to_rfc3339(),
                branch.description
            ],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;

        tx.commit()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(branch)
    }

    pub fn list_scenes(&self) -> Result<Vec<(String, String, String)>, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT scene_id, name, created_at FROM scenes ORDER BY created_at DESC")
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| SplendorError::storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Allocate the next monotonic scene version ID (`scene_v00002`, `scene_v00003`, ...).
    pub fn allocate_next_version_id(&self, scene_id: &str) -> Result<String, SplendorError> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .transaction()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let cur: Option<i64> = tx
            .query_row(
                "SELECT version_counter FROM scenes WHERE scene_id = ?1",
                params![scene_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let Some(c) = cur else {
            return Err(SplendorError::new(
                splendor_core::ErrorCode::SceneNotFound,
                format!("Scene '{scene_id}' not found."),
            ));
        };
        let next = c + 1;
        tx.execute(
            "UPDATE scenes SET version_counter = ?1 WHERE scene_id = ?2",
            params![next, scene_id],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;
        tx.commit()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(format!("scene_v{next:05}"))
    }

    pub fn load_scene_version(
        &self,
        scene_id: &str,
        version_id: &str,
    ) -> Result<SceneDocument, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let json_str: Option<String> = conn
            .query_row(
                "SELECT document_json FROM scene_versions WHERE scene_id = ?1 AND version_id = ?2",
                params![scene_id, version_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let Some(s) = json_str else {
            return Err(SplendorError::new(
                splendor_core::ErrorCode::SceneNotFound,
                format!("Scene '{scene_id}' version '{version_id}' not found."),
            ));
        };
        serde_json::from_str(&s).map_err(|e| SplendorError::storage(e.to_string()))
    }

    pub fn get_branch(&self, scene_id: &str, branch_id: &str) -> Result<BranchInfo, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let row = conn
            .query_row(
                "SELECT branch_id, scene_id, head_version_id, base_version_id, created_at, updated_at, description
                 FROM branches WHERE scene_id = ?1 AND branch_id = ?2",
                params![scene_id, branch_id],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, String>(5)?,
                        r.get::<_, Option<String>>(6)?,
                    ))
                },
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?;

        let Some((b_id, s_id, head, base, c_at, u_at, desc)) = row else {
            return Err(SplendorError::new(
                splendor_core::ErrorCode::BranchNotFound,
                format!("Branch '{branch_id}' not found in scene '{scene_id}'."),
            ));
        };

        Ok(BranchInfo {
            branch_id: b_id,
            scene_id: s_id,
            head_version_id: head,
            base_version_id: base,
            created_at: parse_ts(&c_at),
            updated_at: parse_ts(&u_at),
            description: desc,
        })
    }

    pub fn list_branches(&self, scene_id: &str) -> Result<Vec<BranchInfo>, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT branch_id, scene_id, head_version_id, base_version_id, created_at, updated_at, description
                 FROM branches WHERE scene_id = ?1 ORDER BY created_at ASC",
            )
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![scene_id], |r| {
                Ok(BranchInfo {
                    branch_id: r.get(0)?,
                    scene_id: r.get(1)?,
                    head_version_id: r.get(2)?,
                    base_version_id: r.get(3)?,
                    created_at: parse_ts(&r.get::<_, String>(4)?),
                    updated_at: parse_ts(&r.get::<_, String>(5)?),
                    description: r.get(6)?,
                })
            })
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| SplendorError::storage(e.to_string()))?);
        }
        Ok(out)
    }

    /// Atomically commit a new `SceneDocument` onto `branch_id`, verifying `expected_scene_version`
    /// inside an SQLite transaction (`RQ-04`, `RQ-05`, `Section 7`).
    #[allow(clippy::too_many_arguments)]
    pub fn commit_branch_mutation(
        &self,
        branch_id: &str,
        expected_scene_version: &str,
        new_doc: &SceneDocument,
        op_record: &OperationLogRecord,
        payload_hash: &str,
        response_to_cache: &serde_json::Value,
    ) -> Result<(), SplendorError> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .transaction()
            .map_err(|e| SplendorError::storage(e.to_string()))?;

        let actual_head: Option<String> = tx
            .query_row(
                "SELECT head_version_id FROM branches WHERE scene_id = ?1 AND branch_id = ?2",
                params![new_doc.scene_id, branch_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?;

        let Some(head) = actual_head else {
            return Err(SplendorError::new(
                splendor_core::ErrorCode::BranchNotFound,
                format!(
                    "Branch '{branch_id}' does not exist in scene '{}'.",
                    new_doc.scene_id
                ),
            ));
        };

        if head != expected_scene_version {
            return Err(SplendorError::version_conflict(
                expected_scene_version,
                &head,
                branch_id,
            ));
        }

        let doc_json =
            serde_json::to_string(new_doc).map_err(|e| SplendorError::storage(e.to_string()))?;
        let now_str = Utc::now().to_rfc3339();

        tx.execute(
            "INSERT INTO scene_versions (scene_id, version_id, created_at, document_json)
             VALUES (?1, ?2, ?3, ?4)",
            params![new_doc.scene_id, new_doc.version_id, now_str, doc_json],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;

        tx.execute(
            "UPDATE branches SET head_version_id = ?1, updated_at = ?2 WHERE scene_id = ?3 AND branch_id = ?4",
            params![new_doc.version_id, now_str, new_doc.scene_id, branch_id],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;

        let params_json = serde_json::to_string(&op_record.parameters)
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        tx.execute(
            "INSERT INTO operations (
                operation_id, request_id, scene_id, branch_id, tool_name,
                expected_scene_version, resulting_scene_version, seed, agent_id,
                parameters_json, backend, backend_version, duration_ms, created_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
            params![
                op_record.operation_id,
                op_record.request_id,
                op_record.scene_id,
                op_record.branch_id,
                op_record.tool_name,
                op_record.expected_scene_version,
                op_record.resulting_scene_version,
                op_record.seed.map(|s| s as i64),
                op_record.agent_id,
                params_json,
                op_record.backend,
                op_record.backend_version,
                op_record.duration_ms as i64,
                op_record.created_at.to_rfc3339(),
            ],
        )
        .map_err(|e| SplendorError::storage(format!("Operation log insert failed: {e}")))?;

        let resp_json = serde_json::to_string(response_to_cache)
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        tx.execute(
            "INSERT OR REPLACE INTO idempotency_keys (request_id, payload_hash, response_json, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![op_record.request_id, payload_hash, resp_json, now_str],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;

        tx.commit()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(())
    }

    pub fn create_branch(
        &self,
        scene_id: &str,
        branch_id: &str,
        from_version_id: &str,
        description: Option<String>,
    ) -> Result<BranchInfo, SplendorError> {
        validate_safe_identifier(branch_id, "branch_id")?;
        // Verify version exists
        let _ = self.load_scene_version(scene_id, from_version_id)?;

        let now = Utc::now();
        let info = BranchInfo {
            branch_id: branch_id.to_string(),
            scene_id: scene_id.to_string(),
            head_version_id: from_version_id.to_string(),
            base_version_id: Some(from_version_id.to_string()),
            created_at: now,
            updated_at: now,
            description,
        };
        let conn = self.conn.lock().unwrap();
        let inserted = conn
            .execute(
                "INSERT OR IGNORE INTO branches (scene_id, branch_id, head_version_id, base_version_id, created_at, updated_at, description)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    info.scene_id,
                    info.branch_id,
                    info.head_version_id,
                    info.base_version_id,
                    info.created_at.to_rfc3339(),
                    info.updated_at.to_rfc3339(),
                    info.description
                ],
            )
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        if inserted == 0 {
            return Err(SplendorError::invalid_argument(format!(
                "Branch '{branch_id}' already exists in scene '{scene_id}'."
            )));
        }
        Ok(info)
    }

    pub fn rollback_branch(
        &self,
        scene_id: &str,
        branch_id: &str,
        expected_scene_version: &str,
        target_version_id: &str,
    ) -> Result<BranchInfo, SplendorError> {
        let _ = self.load_scene_version(scene_id, target_version_id)?;
        let cur = self.get_branch(scene_id, branch_id)?;
        if cur.head_version_id != expected_scene_version {
            return Err(SplendorError::version_conflict(
                expected_scene_version,
                &cur.head_version_id,
                branch_id,
            ));
        }
        let now = Utc::now();
        {
            let conn = self.conn.lock().unwrap();
            conn.execute(
                "UPDATE branches SET head_version_id = ?1, updated_at = ?2 WHERE scene_id = ?3 AND branch_id = ?4",
                params![target_version_id, now.to_rfc3339(), scene_id, branch_id],
            )
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        }
        self.get_branch(scene_id, branch_id)
    }

    pub fn save_snapshot(&self, snap: &SnapshotRecord) -> Result<(), SplendorError> {
        let _ = self.load_scene_version(&snap.scene_id, &snap.version_id)?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO snapshots (snapshot_id, scene_id, version_id, label, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                snap.snapshot_id,
                snap.scene_id,
                snap.version_id,
                snap.label,
                snap.created_at.to_rfc3339()
            ],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(())
    }

    pub fn list_snapshots(&self, scene_id: &str) -> Result<Vec<SnapshotRecord>, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT snapshot_id, scene_id, version_id, label, created_at
                 FROM snapshots WHERE scene_id = ?1 ORDER BY created_at DESC",
            )
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![scene_id], |r| {
                Ok(SnapshotRecord {
                    snapshot_id: r.get(0)?,
                    scene_id: r.get(1)?,
                    version_id: r.get(2)?,
                    label: r.get(3)?,
                    created_at: parse_ts(&r.get::<_, String>(4)?),
                })
            })
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| SplendorError::storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn list_operations(
        &self,
        scene_id: &str,
        branch_id: Option<&str>,
    ) -> Result<Vec<OperationLogRecord>, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let sql = if branch_id.is_some() {
            "SELECT sequence_id, operation_id, request_id, scene_id, branch_id, tool_name,
                    expected_scene_version, resulting_scene_version, seed, agent_id,
                    parameters_json, backend, backend_version, duration_ms, created_at
             FROM operations WHERE scene_id = ?1 AND branch_id = ?2 ORDER BY sequence_id ASC"
        } else {
            "SELECT sequence_id, operation_id, request_id, scene_id, branch_id, tool_name,
                    expected_scene_version, resulting_scene_version, seed, agent_id,
                    parameters_json, backend, backend_version, duration_ms, created_at
             FROM operations WHERE scene_id = ?1 ORDER BY sequence_id ASC"
        };
        let mut stmt = conn
            .prepare(sql)
            .map_err(|e| SplendorError::storage(e.to_string()))?;

        let parse_row = |r: &rusqlite::Row<'_>| -> rusqlite::Result<OperationLogRecord> {
            let p_str: String = r.get(10)?;
            Ok(OperationLogRecord {
                sequence_id: r.get(0)?,
                operation_id: r.get(1)?,
                request_id: r.get(2)?,
                scene_id: r.get(3)?,
                branch_id: r.get(4)?,
                tool_name: r.get(5)?,
                expected_scene_version: r.get(6)?,
                resulting_scene_version: r.get(7)?,
                seed: r.get::<_, Option<i64>>(8)?.map(|v| v as u64),
                agent_id: r.get(9)?,
                parameters: serde_json::from_str(&p_str).unwrap_or(serde_json::Value::Null),
                backend: r.get(11)?,
                backend_version: r.get(12)?,
                duration_ms: r.get::<_, i64>(13)? as u64,
                created_at: parse_ts(&r.get::<_, String>(14)?),
            })
        };

        let mut out = Vec::new();
        if let Some(bid) = branch_id {
            let rows = stmt
                .query_map(params![scene_id, bid], parse_row)
                .map_err(|e| SplendorError::storage(e.to_string()))?;
            for r in rows {
                out.push(r.map_err(|e| SplendorError::storage(e.to_string()))?);
            }
        } else {
            let rows = stmt
                .query_map(params![scene_id], parse_row)
                .map_err(|e| SplendorError::storage(e.to_string()))?;
            for r in rows {
                out.push(r.map_err(|e| SplendorError::storage(e.to_string()))?);
            }
        }
        Ok(out)
    }

    pub fn save_qa_report(&self, report: &QaReport) -> Result<(), SplendorError> {
        let json_str =
            serde_json::to_string(report).map_err(|e| SplendorError::storage(e.to_string()))?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO qa_reports (report_id, scene_id, scene_version, created_at, report_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                report.report_id,
                report.scene_id,
                report.scene_version,
                report.created_at.to_rfc3339(),
                json_str
            ],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(())
    }

    pub fn get_qa_report(&self, report_id: &str) -> Result<QaReport, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let s: Option<String> = conn
            .query_row(
                "SELECT report_json FROM qa_reports WHERE report_id = ?1",
                params![report_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let Some(json_str) = s else {
            return Err(SplendorError::invalid_argument(format!(
                "QA report '{report_id}' not found."
            )));
        };
        serde_json::from_str(&json_str).map_err(|e| SplendorError::storage(e.to_string()))
    }

    pub fn latest_qa_report_for_version(
        &self,
        scene_id: &str,
        scene_version: &str,
    ) -> Result<Option<QaReport>, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let s: Option<String> = conn
            .query_row(
                "SELECT report_json FROM qa_reports WHERE scene_id = ?1 AND scene_version = ?2
                 ORDER BY created_at DESC LIMIT 1",
                params![scene_id, scene_version],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        match s {
            Some(j) => Ok(Some(
                serde_json::from_str(&j).map_err(|e| SplendorError::storage(e.to_string()))?,
            )),
            None => Ok(None),
        }
    }

    pub fn save_export_artifact(
        &self,
        meta: &ExportArtifactMetadata,
        bytes: &[u8],
    ) -> Result<PathBuf, SplendorError> {
        validate_safe_identifier(&meta.export_id, "export_id")?;
        let path = resolve_confined_path(&self.root_dir, Path::new(&meta.relative_path))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| SplendorError::storage(format!("Export mkdir failed: {e}")))?;
        }
        write_atomic(&path, bytes)?;
        let json_str =
            serde_json::to_string(meta).map_err(|e| SplendorError::storage(e.to_string()))?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO exports (export_id, scene_id, scene_version, format, created_at, metadata_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                meta.export_id,
                meta.scene_id,
                meta.scene_version,
                meta.format.extension(),
                meta.created_at.to_rfc3339(),
                json_str
            ],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(path)
    }

    pub fn get_export_metadata(
        &self,
        export_id: &str,
    ) -> Result<(ExportArtifactMetadata, Vec<u8>), SplendorError> {
        validate_safe_identifier(export_id, "export_id")?;
        let s: Option<String> = {
            let conn = self.conn.lock().unwrap();
            conn.query_row(
                "SELECT metadata_json FROM exports WHERE export_id = ?1",
                params![export_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?
        };
        let Some(json_str) = s else {
            return Err(SplendorError::invalid_argument(format!(
                "Export '{export_id}' not found."
            )));
        };
        let meta: ExportArtifactMetadata =
            serde_json::from_str(&json_str).map_err(|e| SplendorError::storage(e.to_string()))?;
        let abs_path = resolve_confined_path(&self.root_dir, Path::new(&meta.relative_path))?;
        let bytes = fs::read(&abs_path)
            .map_err(|e| SplendorError::storage(format!("Export file missing: {e}")))?;
        Ok((meta, bytes))
    }

    pub fn list_exports(
        &self,
        scene_id: Option<&str>,
    ) -> Result<Vec<ExportArtifactMetadata>, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let mut out = Vec::new();
        if let Some(sid) = scene_id {
            let mut stmt = conn
                .prepare("SELECT metadata_json FROM exports WHERE scene_id = ?1 ORDER BY created_at DESC")
                .map_err(|e| SplendorError::storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![sid], |r| r.get::<_, String>(0))
                .map_err(|e| SplendorError::storage(e.to_string()))?;
            for r in rows {
                let s = r.map_err(|e| SplendorError::storage(e.to_string()))?;
                out.push(
                    serde_json::from_str(&s).map_err(|e| SplendorError::storage(e.to_string()))?,
                );
            }
        } else {
            let mut stmt = conn
                .prepare("SELECT metadata_json FROM exports ORDER BY created_at DESC")
                .map_err(|e| SplendorError::storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| SplendorError::storage(e.to_string()))?;
            for r in rows {
                let s = r.map_err(|e| SplendorError::storage(e.to_string()))?;
                out.push(
                    serde_json::from_str(&s).map_err(|e| SplendorError::storage(e.to_string()))?,
                );
            }
        }
        Ok(out)
    }

    /// Atomically write all files of a review bundle (`model.glb`, `report.json`, `contact_sheet.svg`, `manifest.json`)
    /// and index it in SQLite (`docs/LOCAL_VIEWER.md` §2).
    pub fn save_review_bundle(
        &self,
        asset_id: &str,
        glb_bytes: &[u8],
        qa_report: &QaReport,
        contact_sheet_svg: &str,
        mut manifest: ReviewManifest,
    ) -> Result<(ReviewManifest, PathBuf), SplendorError> {
        validate_safe_identifier(asset_id, "asset_id")?;
        let bundle_rel = PathBuf::from("bundles").join(asset_id);
        let bundle_dir = resolve_confined_path(&self.root_dir, &bundle_rel)?;
        fs::create_dir_all(&bundle_dir)
            .map_err(|e| SplendorError::storage(format!("Bundle mkdir failed: {e}")))?;

        let model_path = bundle_dir.join("model.glb");
        write_atomic(&model_path, glb_bytes)?;

        let report_bytes = serde_json::to_vec_pretty(qa_report)
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let report_path = bundle_dir.join("report.json");
        write_atomic(&report_path, &report_bytes)?;

        let cs_bytes = contact_sheet_svg.as_bytes();
        let cs_path = bundle_dir.join("contact_sheet.svg");
        write_atomic(&cs_path, cs_bytes)?;

        manifest.files = vec![
            ManifestFileEntry {
                role: ManifestFileRole::Model,
                path: "model.glb".to_string(),
                media_type: "model/gltf-binary".to_string(),
                sha256: sha256_hex(glb_bytes),
                size_bytes: glb_bytes.len() as u64,
            },
            ManifestFileEntry {
                role: ManifestFileRole::Report,
                path: "report.json".to_string(),
                media_type: "application/json".to_string(),
                sha256: sha256_hex(&report_bytes),
                size_bytes: report_bytes.len() as u64,
            },
            ManifestFileEntry {
                role: ManifestFileRole::ContactSheet,
                path: "contact_sheet.svg".to_string(),
                media_type: "image/svg+xml".to_string(),
                sha256: sha256_hex(cs_bytes),
                size_bytes: cs_bytes.len() as u64,
            },
        ];

        let manifest_bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        write_atomic(&bundle_dir.join("manifest.json"), &manifest_bytes)?;

        let manifest_str =
            String::from_utf8(manifest_bytes).map_err(|e| SplendorError::storage(e.to_string()))?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO review_bundles (asset_id, scene_id, scene_version, created_at, manifest_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                asset_id,
                manifest.scene_id,
                manifest.scene_version,
                Utc::now().to_rfc3339(),
                manifest_str
            ],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;

        Ok((manifest, bundle_dir))
    }

    pub fn list_review_bundles(&self) -> Result<Vec<ReviewManifest>, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT manifest_json FROM review_bundles ORDER BY created_at DESC")
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| SplendorError::storage(e.to_string()))?;
            out.push(serde_json::from_str(&s).map_err(|e| SplendorError::storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn get_review_manifest(&self, asset_id: &str) -> Result<ReviewManifest, SplendorError> {
        validate_safe_identifier(asset_id, "asset_id")?;
        let conn = self.conn.lock().unwrap();
        let s: Option<String> = conn
            .query_row(
                "SELECT manifest_json FROM review_bundles WHERE asset_id = ?1",
                params![asset_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let Some(json_str) = s else {
            return Err(SplendorError::new(
                splendor_core::ErrorCode::EntityNotFound,
                format!("Review bundle '{asset_id}' not found."),
            ));
        };
        serde_json::from_str(&json_str).map_err(|e| SplendorError::storage(e.to_string()))
    }

    pub fn read_bundle_file(
        &self,
        asset_id: &str,
        filename: &str,
    ) -> Result<Vec<u8>, SplendorError> {
        validate_safe_identifier(asset_id, "asset_id")?;
        validate_safe_identifier(filename, "filename")?;
        let rel = PathBuf::from("bundles").join(asset_id).join(filename);
        let path = resolve_confined_path(&self.root_dir, &rel)?;
        fs::read(&path).map_err(|e| {
            SplendorError::new(
                splendor_core::ErrorCode::EntityNotFound,
                format!("Bundle file '{filename}' for asset '{asset_id}' not found: {e}"),
            )
        })
    }

    pub fn save_annotation(&self, ann: &ReviewAnnotation) -> Result<(), SplendorError> {
        validate_safe_identifier(&ann.annotation_id, "annotation_id")?;
        validate_safe_identifier(&ann.asset_id, "asset_id")?;
        let json_str =
            serde_json::to_string(ann).map_err(|e| SplendorError::storage(e.to_string()))?;
        let status_str = serde_json::to_value(ann.status)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "open".to_string());
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO annotations (annotation_id, asset_id, scene_version, created_at, status, annotation_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                ann.annotation_id,
                ann.asset_id,
                ann.scene_version,
                ann.created_at.to_rfc3339(),
                status_str,
                json_str
            ],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(())
    }

    pub fn list_annotations(
        &self,
        asset_id: Option<&str>,
        scene_version: Option<&str>,
        status: Option<AnnotationStatus>,
    ) -> Result<Vec<ReviewAnnotation>, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT annotation_json FROM annotations ORDER BY created_at ASC")
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| SplendorError::storage(e.to_string()))?;
            let ann: ReviewAnnotation =
                serde_json::from_str(&s).map_err(|e| SplendorError::storage(e.to_string()))?;
            if let Some(aid) = asset_id {
                if ann.asset_id != aid {
                    continue;
                }
            }
            if let Some(sv) = scene_version {
                if ann.scene_version != sv {
                    continue;
                }
            }
            if let Some(st) = status {
                if ann.status != st {
                    continue;
                }
            }
            out.push(ann);
        }
        Ok(out)
    }

    pub fn get_annotation(&self, annotation_id: &str) -> Result<ReviewAnnotation, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let s: Option<String> = conn
            .query_row(
                "SELECT annotation_json FROM annotations WHERE annotation_id = ?1",
                params![annotation_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let Some(json_str) = s else {
            return Err(SplendorError::new(
                splendor_core::ErrorCode::EntityNotFound,
                format!("Annotation '{annotation_id}' not found."),
            ));
        };
        serde_json::from_str(&json_str).map_err(|e| SplendorError::storage(e.to_string()))
    }

    pub fn save_approval(&self, approval: &ReviewApprovalRecord) -> Result<(), SplendorError> {
        let json_str =
            serde_json::to_string(approval).map_err(|e| SplendorError::storage(e.to_string()))?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO approvals (approval_id, asset_id, scene_version, created_at, approval_json)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                approval.approval_id,
                approval.asset_id,
                approval.scene_version,
                approval.created_at.to_rfc3339(),
                json_str
            ],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(())
    }

    pub fn list_approvals(
        &self,
        asset_id: &str,
    ) -> Result<Vec<ReviewApprovalRecord>, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT approval_json FROM approvals WHERE asset_id = ?1 ORDER BY created_at DESC",
            )
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![asset_id], |r| r.get::<_, String>(0))
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| SplendorError::storage(e.to_string()))?;
            out.push(serde_json::from_str(&s).map_err(|e| SplendorError::storage(e.to_string()))?);
        }
        Ok(out)
    }

    pub fn save_lock(&self, lock: &SceneLock) -> Result<(), SplendorError> {
        let json_str =
            serde_json::to_string(lock).map_err(|e| SplendorError::storage(e.to_string()))?;
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO locks (lock_id, scene_id, branch_id, owner_agent_id, expires_at, lock_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                lock.lock_id,
                lock.scene_id,
                lock.branch_id,
                lock.owner_agent_id,
                lock.expires_at.to_rfc3339(),
                json_str
            ],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(())
    }

    pub fn release_lock(&self, lock_id: &str) -> Result<(), SplendorError> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM locks WHERE lock_id = ?1", params![lock_id])
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(())
    }

    pub fn list_active_locks(&self, scene_id: &str) -> Result<Vec<SceneLock>, SplendorError> {
        let now = Utc::now();
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare("SELECT lock_json FROM locks WHERE scene_id = ?1")
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let rows = stmt
            .query_map(params![scene_id], |r| r.get::<_, String>(0))
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let mut out = Vec::new();
        for r in rows {
            let s = r.map_err(|e| SplendorError::storage(e.to_string()))?;
            let lock: SceneLock =
                serde_json::from_str(&s).map_err(|e| SplendorError::storage(e.to_string()))?;
            if !lock.is_expired(now) {
                out.push(lock);
            }
        }
        Ok(out)
    }

    pub fn upsert_job(&self, job: &JobRecord) -> Result<(), SplendorError> {
        let json_str =
            serde_json::to_string(job).map_err(|e| SplendorError::storage(e.to_string()))?;
        let state_str = serde_json::to_value(job.state)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "QUEUED".to_string());
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO jobs (job_id, scene_id, state, created_at, updated_at, job_json)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                job.job_id,
                job.scene_id,
                state_str,
                job.created_at.to_rfc3339(),
                job.updated_at.to_rfc3339(),
                json_str
            ],
        )
        .map_err(|e| SplendorError::storage(e.to_string()))?;
        Ok(())
    }

    pub fn get_job(&self, job_id: &str) -> Result<JobRecord, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let s: Option<String> = conn
            .query_row(
                "SELECT job_json FROM jobs WHERE job_id = ?1",
                params![job_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let Some(json_str) = s else {
            return Err(SplendorError::new(
                splendor_core::ErrorCode::EntityNotFound,
                format!("Job '{job_id}' not found."),
            ));
        };
        serde_json::from_str(&json_str).map_err(|e| SplendorError::storage(e.to_string()))
    }

    pub fn list_jobs(&self, scene_id: Option<&str>) -> Result<Vec<JobRecord>, SplendorError> {
        let conn = self.conn.lock().unwrap();
        let mut out = Vec::new();
        if let Some(sid) = scene_id {
            let mut stmt = conn
                .prepare("SELECT job_json FROM jobs WHERE scene_id = ?1 ORDER BY created_at DESC")
                .map_err(|e| SplendorError::storage(e.to_string()))?;
            let rows = stmt
                .query_map(params![sid], |r| r.get::<_, String>(0))
                .map_err(|e| SplendorError::storage(e.to_string()))?;
            for r in rows {
                let s = r.map_err(|e| SplendorError::storage(e.to_string()))?;
                out.push(
                    serde_json::from_str(&s).map_err(|e| SplendorError::storage(e.to_string()))?,
                );
            }
        } else {
            let mut stmt = conn
                .prepare("SELECT job_json FROM jobs ORDER BY created_at DESC")
                .map_err(|e| SplendorError::storage(e.to_string()))?;
            let rows = stmt
                .query_map([], |r| r.get::<_, String>(0))
                .map_err(|e| SplendorError::storage(e.to_string()))?;
            for r in rows {
                let s = r.map_err(|e| SplendorError::storage(e.to_string()))?;
                out.push(
                    serde_json::from_str(&s).map_err(|e| SplendorError::storage(e.to_string()))?,
                );
            }
        }
        Ok(out)
    }

    /// Save a diagnostic render SVG confined inside `renders/` and return relative path + SHA-256.
    pub fn save_diagnostic_render(
        &self,
        render_id: &str,
        svg: &str,
    ) -> Result<(String, String, u64), SplendorError> {
        validate_safe_identifier(render_id, "render_id")?;
        let rel = format!("renders/{render_id}.svg");
        let abs = resolve_confined_path(&self.root_dir, Path::new(&rel))?;
        let bytes = svg.as_bytes();
        write_atomic(&abs, bytes)?;
        Ok((rel, sha256_hex(bytes), bytes.len() as u64))
    }

    /// Create a consistent SQLite + artifact backup in `backup_dir` (`Section 14`).
    pub fn backup_to(&self, backup_dir: &Path) -> Result<(), SplendorError> {
        fs::create_dir_all(backup_dir)
            .map_err(|e| SplendorError::storage(format!("Backup mkdir failed: {e}")))?;
        let backup_db = backup_dir.join("splendor.sqlite");
        if backup_db.exists() {
            let _ = fs::remove_file(&backup_db);
        }
        {
            let conn = self.conn.lock().unwrap();
            let escaped = backup_db.to_string_lossy().replace('\'', "''");
            conn.execute_batch(&format!("VACUUM INTO '{escaped}';"))
                .map_err(|e| SplendorError::storage(format!("SQLite VACUUM INTO failed: {e}")))?;
        }
        for sub in ["blobs", "exports", "bundles", "renders"] {
            let src = self.root_dir.join(sub);
            let dst = backup_dir.join(sub);
            if src.exists() {
                copy_dir_recursive(&src, &dst)?;
            }
        }
        Ok(())
    }
}

fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), SplendorError> {
    let tmp = dest.with_extension(format!("tmp.{}", uuid_suffix()));
    fs::write(&tmp, bytes)
        .map_err(|e| SplendorError::storage(format!("Atomic temp write failed: {e}")))?;
    fs::rename(&tmp, dest)
        .map_err(|e| SplendorError::storage(format!("Atomic rename failed: {e}")))?;
    Ok(())
}

fn uuid_suffix() -> u64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), SplendorError> {
    fs::create_dir_all(dst).map_err(|e| SplendorError::storage(e.to_string()))?;
    for entry in fs::read_dir(src).map_err(|e| SplendorError::storage(e.to_string()))? {
        let entry = entry.map_err(|e| SplendorError::storage(e.to_string()))?;
        let ty = entry
            .file_type()
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        let dest_path = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &dest_path)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), dest_path).map_err(|e| SplendorError::storage(e.to_string()))?;
        }
    }
    Ok(())
}

fn parse_ts(s: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}
