//! Transactional SQLite + Content-Addressed Artifact Storage (`Section 14`, `docs/ARCHITECTURE.md` §8).
//!
//! Concurrency (`RQ-04`, `RQ-05`): several processes may share one data directory. Every write
//! runs in a `BEGIN IMMEDIATE` transaction, so a writer holds SQLite's write lock before it
//! reads anything it decides on, and waits for that lock instead of failing to upgrade.
//! [`SplendorStore::commit_once`] applies a request's effects and records its idempotency key
//! atomically. Files are written and synced before the row that references them, so a crash
//! leaves at worst an unreferenced file, which [`SplendorStore::gc`] removes.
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

mod maintenance;
pub use maintenance::{GcReport, IntegrityReport};

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension, Row, Transaction, TransactionBehavior};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::{
    sha256_hex, BoundingBox3D, CoordinateConvention, ErrorCode, SplendorError, UnitSystem,
};
use splendor_export::ExportArtifactMetadata;
use splendor_kernel::{GeometryHandle, GeometryPayload};
use splendor_qa::{QaReport, ValidationSummary};
use splendor_scene::{BranchInfo, SceneDocument, SceneLock, SnapshotRecord};
use splendor_security::{resolve_confined_path, validate_safe_identifier, ResourceLimits};

/// Version of the SQLite schema, kept in `PRAGMA user_version`. Version 0 is the unversioned
/// layout of earlier releases; its tables are identical and it is adopted in place.
const SCHEMA_VERSION: i64 = 1;
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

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
    writer: Mutex<Connection>,
    /// A second WAL connection, so reads never queue behind a writer that is waiting for
    /// another process's lock.
    reader: Mutex<Connection>,
    max_document_bytes: usize,
}

/// A geometry blob that is durably written but not yet indexed. Index it with
/// [`WriteTx::insert_geometry`] in the transaction that first references it.
pub struct StagedGeometry {
    resource_id: String,
    content_hash: String,
    representation: &'static str,
    backend: String,
    backend_version: String,
    path: PathBuf,
    bytes: Vec<u8>,
}

/// The indexed metadata of one geometry resource. Several resources may share a blob.
#[derive(Debug, Clone)]
pub struct GeometryRecord {
    pub resource_id: String,
    pub content_hash: String,
    pub representation: String,
    pub backend: String,
    pub backend_version: String,
}

impl GeometryRecord {
    /// Give a verified blob the identity and producer recorded for this resource.
    pub fn bind(&self, mut handle: GeometryHandle) -> Result<GeometryHandle, SplendorError> {
        if handle.representation().as_str() != self.representation {
            return Err(corrupt(format!(
                "Geometry blob {} does not hold the recorded representation",
                self.content_hash
            )));
        }
        handle.resource_id = self.resource_id.clone();
        handle.backend_name = self.backend.clone();
        handle.backend_version = self.backend_version.clone();
        Ok(handle)
    }
}

/// Identifies one logical request so that its effects are applied at most once.
#[derive(Debug, Clone, Copy)]
pub struct RequestKey<'a> {
    pub request_id: &'a str,
    pub payload_hash: &'a str,
}

/// The response of [`SplendorStore::commit_once`].
#[derive(Debug)]
pub struct Commit {
    pub response: serde_json::Value,
    /// `true` when an earlier commit of the same request produced `response`.
    pub replayed: bool,
}

/// Writes available inside one `BEGIN IMMEDIATE` transaction.
pub struct WriteTx<'a> {
    tx: &'a Transaction<'a>,
    max_document_bytes: usize,
}

impl SplendorStore {
    /// Open or initialize a persistent Splendor project workspace at `root_dir`.
    pub fn open(root_dir: impl AsRef<Path>) -> Result<Self, SplendorError> {
        let root = root_dir.as_ref().to_path_buf();
        for dir in ["blobs", "exports", "bundles", "renders"] {
            fs::create_dir_all(root.join(dir))
                .map_err(|e| SplendorError::storage(format!("Failed creating {dir} dir: {e}")))?;
        }

        let conn = Connection::open(root.join("splendor.sqlite")).map_err(db_err)?;
        conn.busy_timeout(BUSY_TIMEOUT).map_err(db_err)?;
        let version: i64 = retry_busy(|| conn.query_row("PRAGMA user_version", [], |r| r.get(0)))?;
        if version > SCHEMA_VERSION {
            return Err(SplendorError::storage(format!(
                "Data directory uses storage schema {version}, newer than the supported {SCHEMA_VERSION}. Upgrade Splendor."
            )));
        }
        // Switching a new database to WAL needs an exclusive lock that the busy handler does not
        // cover, so concurrent first opens retry here. `FULL` keeps acknowledged commits
        // durable across power loss.
        retry_busy(|| {
            conn.execute_batch(
                "PRAGMA journal_mode = WAL;
                 PRAGMA synchronous = FULL;
                 PRAGMA foreign_keys = ON;",
            )
        })?;
        let reader = Connection::open(root.join("splendor.sqlite")).map_err(db_err)?;
        reader.busy_timeout(BUSY_TIMEOUT).map_err(db_err)?;
        retry_busy(|| reader.execute_batch("PRAGMA query_only = ON;"))?;

        let store = Self {
            root_dir: root,
            writer: Mutex::new(conn),
            reader: Mutex::new(reader),
            max_document_bytes: ResourceLimits::default().max_scene_document_bytes,
        };
        store.init_schema()?;
        Ok(store)
    }

    pub fn root_dir(&self) -> &Path {
        &self.root_dir
    }

    fn read(&self) -> MutexGuard<'_, Connection> {
        lock(&self.reader)
    }

    fn init_schema(&self) -> Result<(), SplendorError> {
        self.write(|w| {
            w.tx.execute_batch(SCHEMA).map_err(db_err)?;
            w.tx.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}"))
                .map_err(db_err)
        })
    }

    /// Run `f` in one `BEGIN IMMEDIATE` transaction, committing only if it succeeds.
    /// `f` must not call other methods of this store.
    pub fn write<T>(
        &self,
        f: impl FnOnce(&WriteTx<'_>) -> Result<T, SplendorError>,
    ) -> Result<T, SplendorError> {
        let mut conn = lock(&self.writer);
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_err)?;
        let out = f(&WriteTx {
            tx: &tx,
            max_document_bytes: self.max_document_bytes,
        })?;
        tx.commit().map_err(db_err)?;
        Ok(out)
    }

    /// Apply `effects` and record the response under `key` in one transaction. If a response is
    /// already recorded for the same request it is returned and `effects` does not run; the same
    /// request ID with a different payload is refused.
    ///
    /// The returned value is decoded from the stored JSON, so a replay is identical to the first
    /// response.
    pub fn commit_once(
        &self,
        key: RequestKey<'_>,
        effects: impl FnOnce(&WriteTx<'_>) -> Result<serde_json::Value, SplendorError>,
    ) -> Result<Commit, SplendorError> {
        self.write(|w| {
            if let Some(response) = lookup_idempotency(w.tx, key.request_id, key.payload_hash)? {
                return Ok(Commit {
                    response,
                    replayed: true,
                });
            }
            let response = effects(w)?;
            let text = to_json(&response)?;
            w.tx.execute(
                "INSERT INTO idempotency_keys (request_id, payload_hash, response_json, created_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    key.request_id,
                    key.payload_hash,
                    text,
                    Utc::now().to_rfc3339()
                ],
            )
            .map_err(db_err)?;
            Ok(Commit {
                response: from_json(&text)?,
                replayed: false,
            })
        })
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
        lookup_idempotency(&self.read(), request_id, payload_hash)
    }

    /// Persist a content-addressed `GeometryHandle` atomically (write temp -> rename -> DB index).
    pub fn store_geometry(&self, handle: &GeometryHandle) -> Result<(), SplendorError> {
        let staged = self.stage_geometry(handle)?;
        self.write(|w| w.insert_geometry(&staged))
    }

    /// Validate `handle` and durably write its blob without indexing it.
    pub fn stage_geometry(&self, handle: &GeometryHandle) -> Result<StagedGeometry, SplendorError> {
        validate_safe_identifier(&handle.resource_id, "resource_id")?;
        validate_safe_identifier(&handle.content_hash, "content_hash")?;

        let payload = serde_json::to_vec(&handle.payload)
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        if sha256_hex(&payload) != handle.content_hash {
            return Err(SplendorError::storage(
                "Refusing geometry with incorrect content hash",
            ));
        }
        // NaN and infinity serialise as `null`, which would make the blob unreadable.
        if let Err(e) = serde_json::from_slice::<GeometryPayload>(&payload) {
            return Err(SplendorError::new(
                ErrorCode::InvalidGeometry,
                format!("Refusing geometry that cannot be reloaded (non-finite values?): {e}"),
            ));
        }
        let path = self.blob_path(&handle.content_hash)?;
        let bytes = serde_json::to_vec(handle)
            .map_err(|e| SplendorError::storage(format!("Geometry serialize failed: {e}")))?;
        // An existing blob is reused only if it is intact; a damaged one is replaced.
        if read_blob(&path, &handle.content_hash).is_err() {
            write_atomic(&path, &bytes)?;
        }
        Ok(StagedGeometry {
            resource_id: handle.resource_id.clone(),
            content_hash: handle.content_hash.clone(),
            representation: handle.representation().as_str(),
            backend: handle.backend_name.clone(),
            backend_version: handle.backend_version.clone(),
            path,
            bytes,
        })
    }

    fn blob_path(&self, content_hash: &str) -> Result<PathBuf, SplendorError> {
        let rel = PathBuf::from("blobs").join(format!("{content_hash}.json"));
        resolve_confined_path(&self.root_dir, &rel)
    }

    /// Load and verify the geometry resource `resource_id` from disk.
    pub fn load_geometry(
        &self,
        resource_id: &str,
    ) -> Result<Option<GeometryHandle>, SplendorError> {
        let Some(record) = self.geometry_record(resource_id)? else {
            return Ok(None);
        };
        let (handle, _) = self.read_geometry(&record)?;
        Ok(Some(record.bind(handle)?))
    }

    pub fn geometry_record(
        &self,
        resource_id: &str,
    ) -> Result<Option<GeometryRecord>, SplendorError> {
        self.read()
            .query_row(
                "SELECT content_hash, representation, backend, backend_version FROM geometry_resources WHERE resource_id = ?1",
                params![resource_id],
                |r| {
                    Ok(GeometryRecord {
                        resource_id: resource_id.to_string(),
                        content_hash: r.get(0)?,
                        representation: r.get(1)?,
                        backend: r.get(2)?,
                        backend_version: r.get(3)?,
                    })
                },
            )
            .optional()
            .map_err(db_err)
    }

    /// Read and verify the blob behind `record`, also returning its size in bytes.
    pub fn read_geometry(
        &self,
        record: &GeometryRecord,
    ) -> Result<(GeometryHandle, u64), SplendorError> {
        let hash = &record.content_hash;
        let path = self.blob_path(hash)?;
        let handle = read_blob(&path, hash)?;
        let bytes = fs::metadata(&path)
            .map_err(|e| SplendorError::storage(e.to_string()))?
            .len();
        Ok((handle, bytes))
    }

    /// Create a brand-new scene with initial `main` branch at `scene_v00001`.
    pub fn create_scene(&self, doc: &SceneDocument) -> Result<BranchInfo, SplendorError> {
        self.write(|w| w.create_scene(doc))
    }

    pub fn scene_exists(&self, scene_id: &str) -> Result<bool, SplendorError> {
        scene_exists(&self.read(), scene_id)
    }

    pub fn list_scenes(&self) -> Result<Vec<(String, String, String)>, SplendorError> {
        collect(
            &self.read(),
            "SELECT scene_id, name, created_at FROM scenes ORDER BY created_at DESC",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
    }

    pub fn load_scene_version(
        &self,
        scene_id: &str,
        version_id: &str,
    ) -> Result<SceneDocument, SplendorError> {
        let conn = self.read();
        let json: Option<String> = conn
            .query_row(
                "SELECT document_json FROM scene_versions WHERE scene_id = ?1 AND version_id = ?2",
                params![scene_id, version_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let Some(json) = json else {
            if !scene_exists(&conn, scene_id)? {
                return Err(scene_not_found(scene_id));
            }
            let mut error = SplendorError::new(
                ErrorCode::SceneNotFound,
                format!("Scene '{scene_id}' version '{version_id}' not found."),
            );
            error.recovery_hint = Some("Use a version ID returned for this scene.".to_string());
            return Err(error);
        };
        drop(conn);
        from_json(&json)
    }

    pub fn get_branch(&self, scene_id: &str, branch_id: &str) -> Result<BranchInfo, SplendorError> {
        let conn = self.read();
        let branch = conn
            .query_row(
                "SELECT branch_id, scene_id, head_version_id, base_version_id, created_at, updated_at, description
                 FROM branches WHERE scene_id = ?1 AND branch_id = ?2",
                params![scene_id, branch_id],
                branch_row,
            )
            .optional()
            .map_err(db_err)?;
        match branch {
            Some(branch) => Ok(branch),
            None if !scene_exists(&conn, scene_id)? => Err(scene_not_found(scene_id)),
            None => Err(SplendorError::new(
                ErrorCode::BranchNotFound,
                format!("Branch '{branch_id}' not found in scene '{scene_id}'."),
            )),
        }
    }

    pub fn list_branches(&self, scene_id: &str) -> Result<Vec<BranchInfo>, SplendorError> {
        collect(
            &self.read(),
            "SELECT branch_id, scene_id, head_version_id, base_version_id, created_at, updated_at, description
             FROM branches WHERE scene_id = ?1 ORDER BY created_at ASC",
            params![scene_id],
            branch_row,
        )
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
        let inserted = self.write(|w| w.insert_branch(&info, "INSERT OR IGNORE"))?;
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
        self.write(|w| {
            w.advance_head(
                scene_id,
                branch_id,
                expected_scene_version,
                target_version_id,
            )
        })?;
        self.get_branch(scene_id, branch_id)
    }

    pub fn save_snapshot(&self, snap: &SnapshotRecord) -> Result<(), SplendorError> {
        let _ = self.load_scene_version(&snap.scene_id, &snap.version_id)?;
        self.write(|w| w.insert_snapshot(snap))
    }

    pub fn list_snapshots(&self, scene_id: &str) -> Result<Vec<SnapshotRecord>, SplendorError> {
        collect(
            &self.read(),
            "SELECT snapshot_id, scene_id, version_id, label, created_at
             FROM snapshots WHERE scene_id = ?1 ORDER BY created_at DESC",
            params![scene_id],
            |r| {
                Ok(SnapshotRecord {
                    snapshot_id: r.get(0)?,
                    scene_id: r.get(1)?,
                    version_id: r.get(2)?,
                    label: r.get(3)?,
                    created_at: timestamp(r, 4)?,
                })
            },
        )
    }

    pub fn list_operations(
        &self,
        scene_id: &str,
        branch_id: Option<&str>,
    ) -> Result<Vec<OperationLogRecord>, SplendorError> {
        collect(
            &self.read(),
            "SELECT sequence_id, operation_id, request_id, scene_id, branch_id, tool_name,
                    expected_scene_version, resulting_scene_version, seed, agent_id,
                    parameters_json, backend, backend_version, duration_ms, created_at
             FROM operations WHERE scene_id = ?1 AND (?2 IS NULL OR branch_id = ?2)
             ORDER BY sequence_id ASC",
            params![scene_id, branch_id],
            |r| {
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
                    parameters: json_column(r, 10)?,
                    backend: r.get(11)?,
                    backend_version: r.get(12)?,
                    duration_ms: r.get::<_, i64>(13)? as u64,
                    created_at: timestamp(r, 14)?,
                })
            },
        )
    }

    pub fn save_qa_report(&self, report: &QaReport) -> Result<(), SplendorError> {
        self.write(|w| w.save_qa_report(report))
    }

    pub fn get_qa_report(&self, report_id: &str) -> Result<QaReport, SplendorError> {
        let json: Option<String> = self
            .read()
            .query_row(
                "SELECT report_json FROM qa_reports WHERE report_id = ?1",
                params![report_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let Some(json) = json else {
            return Err(SplendorError::invalid_argument(format!(
                "QA report '{report_id}' not found."
            )));
        };
        from_json(&json)
    }

    pub fn latest_qa_report_for_version(
        &self,
        scene_id: &str,
        scene_version: &str,
    ) -> Result<Option<QaReport>, SplendorError> {
        let json: Option<String> = self
            .read()
            .query_row(
                "SELECT report_json FROM qa_reports WHERE scene_id = ?1 AND scene_version = ?2
                 ORDER BY created_at DESC LIMIT 1",
                params![scene_id, scene_version],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        json.map(|j| from_json(&j)).transpose()
    }

    /// Write an export artifact into `exports/`. It becomes visible once
    /// [`WriteTx::insert_export`] commits.
    pub fn write_export_file(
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
        Ok(path)
    }

    /// Whether the files written for an export or bundle are still present.
    pub fn artifact_exists(&self, area: &str, id: &str) -> bool {
        matches!(area, "exports" | "bundles")
            && validate_safe_identifier(id, "id").is_ok()
            && self.root_dir.join(area).join(id).is_dir()
    }

    /// Remove an artifact directory written for a request that was not committed.
    pub fn discard_uncommitted(&self, area: &str, id: &str) {
        if matches!(area, "exports" | "bundles") && validate_safe_identifier(id, "id").is_ok() {
            // Best effort: anything left behind is unreferenced and `gc` removes it.
            let _ = fs::remove_dir_all(self.root_dir.join(area).join(id));
        }
    }

    pub fn get_export_metadata(
        &self,
        export_id: &str,
    ) -> Result<(ExportArtifactMetadata, Vec<u8>), SplendorError> {
        validate_safe_identifier(export_id, "export_id")?;
        let json: Option<String> = self
            .read()
            .query_row(
                "SELECT metadata_json FROM exports WHERE export_id = ?1",
                params![export_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let Some(json) = json else {
            return Err(SplendorError::invalid_argument(format!(
                "Export '{export_id}' not found."
            )));
        };
        let meta: ExportArtifactMetadata = from_json(&json)?;
        let path = resolve_confined_path(&self.root_dir, Path::new(&meta.relative_path))?;
        let bytes =
            fs::read(&path).map_err(|e| corrupt(format!("Export file for '{export_id}': {e}")))?;
        Ok((meta, bytes))
    }

    pub fn list_exports(
        &self,
        scene_id: Option<&str>,
    ) -> Result<Vec<ExportArtifactMetadata>, SplendorError> {
        collect(
            &self.read(),
            "SELECT metadata_json FROM exports WHERE (?1 IS NULL OR scene_id = ?1)
             ORDER BY created_at DESC",
            params![scene_id],
            |r| json_column(r, 0),
        )
    }

    /// Write all files of a review bundle (`model.glb`, `report.json`, `contact_sheet.svg`,
    /// `manifest.json`) and return the completed manifest. The bundle becomes visible once
    /// [`WriteTx::insert_review_bundle`] commits (`docs/LOCAL_VIEWER.md` §2).
    pub fn write_bundle_files(
        &self,
        glb_bytes: &[u8],
        qa_report: &QaReport,
        contact_sheet_svg: &str,
        mut manifest: ReviewManifest,
    ) -> Result<ReviewManifest, SplendorError> {
        validate_safe_identifier(&manifest.asset_id, "asset_id")?;
        let bundle_rel = PathBuf::from("bundles").join(&manifest.asset_id);
        let bundle_dir = resolve_confined_path(&self.root_dir, &bundle_rel)?;
        fs::create_dir_all(&bundle_dir)
            .map_err(|e| SplendorError::storage(format!("Bundle mkdir failed: {e}")))?;

        write_atomic(&bundle_dir.join("model.glb"), glb_bytes)?;
        let report_bytes = serde_json::to_vec_pretty(qa_report)
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        write_atomic(&bundle_dir.join("report.json"), &report_bytes)?;
        let cs_bytes = contact_sheet_svg.as_bytes();
        write_atomic(&bundle_dir.join("contact_sheet.svg"), cs_bytes)?;

        let entry = |role, path: &str, media_type: &str, bytes: &[u8]| ManifestFileEntry {
            role,
            path: path.to_string(),
            media_type: media_type.to_string(),
            sha256: sha256_hex(bytes),
            size_bytes: bytes.len() as u64,
        };
        manifest.files = vec![
            entry(
                ManifestFileRole::Model,
                "model.glb",
                "model/gltf-binary",
                glb_bytes,
            ),
            entry(
                ManifestFileRole::Report,
                "report.json",
                "application/json",
                &report_bytes,
            ),
            entry(
                ManifestFileRole::ContactSheet,
                "contact_sheet.svg",
                "image/svg+xml",
                cs_bytes,
            ),
        ];

        let manifest_bytes = serde_json::to_vec_pretty(&manifest)
            .map_err(|e| SplendorError::storage(e.to_string()))?;
        write_atomic(&bundle_dir.join("manifest.json"), &manifest_bytes)?;
        Ok(manifest)
    }

    pub fn list_review_bundles(&self) -> Result<Vec<ReviewManifest>, SplendorError> {
        collect(
            &self.read(),
            "SELECT manifest_json FROM review_bundles ORDER BY created_at DESC",
            [],
            |r| json_column(r, 0),
        )
    }

    pub fn get_review_manifest(&self, asset_id: &str) -> Result<ReviewManifest, SplendorError> {
        validate_safe_identifier(asset_id, "asset_id")?;
        let json: Option<String> = self
            .read()
            .query_row(
                "SELECT manifest_json FROM review_bundles WHERE asset_id = ?1",
                params![asset_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let Some(json) = json else {
            return Err(SplendorError::new(
                ErrorCode::EntityNotFound,
                format!("Review bundle '{asset_id}' not found."),
            ));
        };
        from_json(&json)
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
                ErrorCode::EntityNotFound,
                format!("Bundle file '{filename}' for asset '{asset_id}' not found: {e}"),
            )
        })
    }

    pub fn save_annotation(&self, ann: &ReviewAnnotation) -> Result<(), SplendorError> {
        self.write(|w| w.insert_annotation(ann))
    }

    pub fn list_annotations(
        &self,
        asset_id: Option<&str>,
        scene_version: Option<&str>,
        status: Option<AnnotationStatus>,
    ) -> Result<Vec<ReviewAnnotation>, SplendorError> {
        let mut all: Vec<ReviewAnnotation> = collect(
            &self.read(),
            "SELECT annotation_json FROM annotations
             WHERE (?1 IS NULL OR asset_id = ?1) AND (?2 IS NULL OR scene_version = ?2)
             ORDER BY created_at ASC",
            params![asset_id, scene_version],
            |r| json_column(r, 0),
        )?;
        all.retain(|a| status.is_none_or(|s| a.status == s));
        Ok(all)
    }

    pub fn get_annotation(&self, annotation_id: &str) -> Result<ReviewAnnotation, SplendorError> {
        let json: Option<String> = self
            .read()
            .query_row(
                "SELECT annotation_json FROM annotations WHERE annotation_id = ?1",
                params![annotation_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let Some(json) = json else {
            return Err(SplendorError::new(
                ErrorCode::EntityNotFound,
                format!("Annotation '{annotation_id}' not found."),
            ));
        };
        from_json(&json)
    }

    pub fn save_approval(&self, approval: &ReviewApprovalRecord) -> Result<(), SplendorError> {
        let json = to_json(approval)?;
        self.write(|w| {
            w.tx.execute(
                "INSERT OR REPLACE INTO approvals (approval_id, asset_id, scene_version, created_at, approval_json)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    approval.approval_id,
                    approval.asset_id,
                    approval.scene_version,
                    approval.created_at.to_rfc3339(),
                    json
                ],
            )
            .map_err(db_err)?;
            Ok(())
        })
    }

    pub fn list_approvals(
        &self,
        asset_id: &str,
    ) -> Result<Vec<ReviewApprovalRecord>, SplendorError> {
        collect(
            &self.read(),
            "SELECT approval_json FROM approvals WHERE asset_id = ?1 ORDER BY created_at DESC",
            params![asset_id],
            |r| json_column(r, 0),
        )
    }

    pub fn save_lock(&self, lock: &SceneLock) -> Result<(), SplendorError> {
        let json = to_json(lock)?;
        self.write(|w| {
            w.tx.execute(
                "INSERT OR REPLACE INTO locks (lock_id, scene_id, branch_id, owner_agent_id, expires_at, lock_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    lock.lock_id,
                    lock.scene_id,
                    lock.branch_id,
                    lock.owner_agent_id,
                    lock.expires_at.to_rfc3339(),
                    json
                ],
            )
            .map_err(db_err)?;
            Ok(())
        })
    }

    pub fn release_lock(&self, lock_id: &str) -> Result<(), SplendorError> {
        self.write(|w| {
            w.tx.execute("DELETE FROM locks WHERE lock_id = ?1", params![lock_id])
                .map_err(db_err)?;
            Ok(())
        })
    }

    pub fn list_active_locks(&self, scene_id: &str) -> Result<Vec<SceneLock>, SplendorError> {
        let now = Utc::now();
        let mut locks: Vec<SceneLock> = collect(
            &self.read(),
            "SELECT lock_json FROM locks WHERE scene_id = ?1",
            params![scene_id],
            |r| json_column(r, 0),
        )?;
        locks.retain(|l| !l.is_expired(now));
        Ok(locks)
    }

    pub fn upsert_job(&self, job: &JobRecord) -> Result<(), SplendorError> {
        self.write(|w| w.upsert_job(job))
    }

    pub fn get_job(&self, job_id: &str) -> Result<JobRecord, SplendorError> {
        get_job(&self.read(), job_id)
    }

    /// Atomically read and conditionally update a job. `update` returns `false` to leave the
    /// record unchanged. Returns the record as stored afterwards.
    pub fn update_job(
        &self,
        job_id: &str,
        update: impl FnOnce(&mut JobRecord) -> bool,
    ) -> Result<JobRecord, SplendorError> {
        self.write(|w| {
            let mut job = get_job(w.tx, job_id)?;
            if update(&mut job) {
                w.upsert_job(&job)?;
            }
            Ok(job)
        })
    }

    pub fn list_jobs(&self, scene_id: Option<&str>) -> Result<Vec<JobRecord>, SplendorError> {
        collect(
            &self.read(),
            "SELECT job_json FROM jobs WHERE (?1 IS NULL OR scene_id = ?1)
             ORDER BY created_at DESC",
            params![scene_id],
            |r| json_column(r, 0),
        )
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
}

impl WriteTx<'_> {
    /// Index a staged geometry blob. Resource IDs are immutable.
    pub fn insert_geometry(&self, staged: &StagedGeometry) -> Result<(), SplendorError> {
        // `gc` removes unreferenced blobs while holding the write lock, so look again.
        if !staged.path.exists() {
            write_atomic(&staged.path, &staged.bytes)?;
        }
        let existing: Option<(String, String, String)> = self
            .tx
            .query_row(
                "SELECT content_hash, backend, backend_version FROM geometry_resources WHERE resource_id = ?1",
                params![staged.resource_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()
            .map_err(db_err)?;
        if existing.is_some_and(|(hash, backend, version)| {
            hash != staged.content_hash
                || backend != staged.backend
                || version != staged.backend_version
        }) {
            return Err(SplendorError::storage(
                "Geometry resource IDs are immutable; publish a new resource",
            ));
        }
        self.tx
            .execute(
                "INSERT OR IGNORE INTO geometry_resources (resource_id, content_hash, representation, backend, backend_version)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    staged.resource_id,
                    staged.content_hash,
                    staged.representation,
                    staged.backend,
                    staged.backend_version
                ],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Insert a new scene with its `main` branch.
    pub fn create_scene(&self, doc: &SceneDocument) -> Result<BranchInfo, SplendorError> {
        validate_safe_identifier(&doc.scene_id, "scene_id")?;
        if scene_exists(self.tx, &doc.scene_id)? {
            return Err(SplendorError::invalid_argument(format!(
                "Scene '{}' already exists.",
                doc.scene_id
            )));
        }
        let now = Utc::now();
        let doc_json = self.encode_document(doc)?;
        self.tx
            .execute(
                "INSERT INTO scenes (scene_id, name, created_at, version_counter) VALUES (?1, ?2, ?3, 1)",
                params![doc.scene_id, doc.name, now.to_rfc3339()],
            )
            .map_err(db_err)?;
        self.insert_version(doc, &doc_json)?;
        let branch = BranchInfo {
            branch_id: "main".to_string(),
            scene_id: doc.scene_id.clone(),
            head_version_id: doc.version_id.clone(),
            base_version_id: None,
            created_at: now,
            updated_at: now,
            description: Some("Default primary branch".to_string()),
        };
        self.insert_branch(&branch, "INSERT")?;
        Ok(branch)
    }

    /// Publish `doc` as the new head of `branch_id` if the head is still
    /// `expected_scene_version` (`RQ-04`, `RQ-05`). The next monotonic version ID is assigned
    /// to `doc`.
    pub fn commit_scene_version(
        &self,
        branch_id: &str,
        expected_scene_version: &str,
        doc: &mut SceneDocument,
    ) -> Result<(), SplendorError> {
        let next: Option<i64> = self
            .tx
            .query_row(
                "UPDATE scenes SET version_counter = version_counter + 1 WHERE scene_id = ?1
                 RETURNING version_counter",
                params![doc.scene_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let next = next.ok_or_else(|| scene_not_found(&doc.scene_id))?;
        doc.version_id = format!("scene_v{next:05}");
        doc.parent_version_ids = vec![expected_scene_version.to_string()];
        self.advance_head(
            &doc.scene_id,
            branch_id,
            expected_scene_version,
            &doc.version_id,
        )?;
        let doc_json = self.encode_document(doc)?;
        self.insert_version(doc, &doc_json)
    }

    /// Append to the replay log. Operation IDs are unique across the store.
    pub fn log_operation(&self, record: &OperationLogRecord) -> Result<(), SplendorError> {
        let used: bool = self
            .tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM operations WHERE operation_id = ?1)",
                params![record.operation_id],
                |r| r.get(0),
            )
            .map_err(db_err)?;
        if used {
            return Err(SplendorError::invalid_argument(format!(
                "operation_id '{}' is already recorded; use a new one per operation.",
                record.operation_id
            )));
        }
        self.tx
            .execute(
                "INSERT INTO operations (
                    operation_id, request_id, scene_id, branch_id, tool_name,
                    expected_scene_version, resulting_scene_version, seed, agent_id,
                    parameters_json, backend, backend_version, duration_ms, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                params![
                    record.operation_id,
                    record.request_id,
                    record.scene_id,
                    record.branch_id,
                    record.tool_name,
                    record.expected_scene_version,
                    record.resulting_scene_version,
                    record.seed.map(|s| s as i64),
                    record.agent_id,
                    to_json(&record.parameters)?,
                    record.backend,
                    record.backend_version,
                    record.duration_ms as i64,
                    record.created_at.to_rfc3339(),
                ],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn insert_snapshot(&self, snap: &SnapshotRecord) -> Result<(), SplendorError> {
        self.tx
            .execute(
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
            .map_err(db_err)?;
        Ok(())
    }

    pub fn save_qa_report(&self, report: &QaReport) -> Result<(), SplendorError> {
        self.tx
            .execute(
                "INSERT OR REPLACE INTO qa_reports (report_id, scene_id, scene_version, created_at, report_json)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    report.report_id,
                    report.scene_id,
                    report.scene_version,
                    report.created_at.to_rfc3339(),
                    to_json(report)?
                ],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn insert_export(&self, meta: &ExportArtifactMetadata) -> Result<(), SplendorError> {
        self.tx
            .execute(
                "INSERT INTO exports (export_id, scene_id, scene_version, format, created_at, metadata_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    meta.export_id,
                    meta.scene_id,
                    meta.scene_version,
                    meta.format.extension(),
                    meta.created_at.to_rfc3339(),
                    to_json(meta)?
                ],
            )
            .map_err(db_err)?;
        Ok(())
    }

    pub fn insert_review_bundle(&self, manifest: &ReviewManifest) -> Result<(), SplendorError> {
        self.tx
            .execute(
                "INSERT INTO review_bundles (asset_id, scene_id, scene_version, created_at, manifest_json)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    manifest.asset_id,
                    manifest.scene_id,
                    manifest.scene_version,
                    Utc::now().to_rfc3339(),
                    to_json(manifest)?
                ],
            )
            .map_err(db_err)?;
        Ok(())
    }

    /// Insert a new annotation. Annotation IDs are immutable and never overwritten.
    pub fn insert_annotation(&self, ann: &ReviewAnnotation) -> Result<(), SplendorError> {
        validate_safe_identifier(&ann.annotation_id, "annotation_id")?;
        validate_safe_identifier(&ann.asset_id, "asset_id")?;
        let status = serde_json::to_value(ann.status)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "open".to_string());
        let inserted = self
            .tx
            .execute(
                "INSERT OR IGNORE INTO annotations (annotation_id, asset_id, scene_version, created_at, status, annotation_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    ann.annotation_id,
                    ann.asset_id,
                    ann.scene_version,
                    ann.created_at.to_rfc3339(),
                    status,
                    to_json(ann)?
                ],
            )
            .map_err(db_err)?;
        if inserted == 0 {
            return Err(SplendorError::invalid_argument(format!(
                "Annotation '{}' already exists; annotation IDs are immutable.",
                ann.annotation_id
            )));
        }
        Ok(())
    }

    pub fn upsert_job(&self, job: &JobRecord) -> Result<(), SplendorError> {
        let state = serde_json::to_value(job.state)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| "QUEUED".to_string());
        self.tx
            .execute(
                "INSERT OR REPLACE INTO jobs (job_id, scene_id, state, created_at, updated_at, job_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    job.job_id,
                    job.scene_id,
                    state,
                    job.created_at.to_rfc3339(),
                    job.updated_at.to_rfc3339(),
                    to_json(job)?
                ],
            )
            .map_err(db_err)?;
        Ok(())
    }

    fn insert_branch(&self, branch: &BranchInfo, verb: &str) -> Result<usize, SplendorError> {
        self.tx
            .execute(
                &format!(
                    "{verb} INTO branches (scene_id, branch_id, head_version_id, base_version_id, created_at, updated_at, description)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)"
                ),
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
            .map_err(db_err)
    }

    fn advance_head(
        &self,
        scene_id: &str,
        branch_id: &str,
        expected: &str,
        next: &str,
    ) -> Result<(), SplendorError> {
        let head: Option<String> = self
            .tx
            .query_row(
                "SELECT head_version_id FROM branches WHERE scene_id = ?1 AND branch_id = ?2",
                params![scene_id, branch_id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?;
        let Some(head) = head else {
            return Err(SplendorError::new(
                ErrorCode::BranchNotFound,
                format!("Branch '{branch_id}' does not exist in scene '{scene_id}'."),
            ));
        };
        if head != expected {
            return Err(SplendorError::version_conflict(expected, &head, branch_id));
        }
        self.tx
            .execute(
                "UPDATE branches SET head_version_id = ?1, updated_at = ?2 WHERE scene_id = ?3 AND branch_id = ?4",
                params![next, Utc::now().to_rfc3339(), scene_id, branch_id],
            )
            .map_err(db_err)?;
        Ok(())
    }

    fn insert_version(&self, doc: &SceneDocument, json: &str) -> Result<(), SplendorError> {
        self.tx
            .execute(
                "INSERT INTO scene_versions (scene_id, version_id, created_at, document_json)
                 VALUES (?1, ?2, ?3, ?4)",
                params![doc.scene_id, doc.version_id, Utc::now().to_rfc3339(), json],
            )
            .map_err(db_err)?;
        Ok(())
    }

    fn encode_document(&self, doc: &SceneDocument) -> Result<String, SplendorError> {
        let json = to_json(doc)?;
        if json.len() > self.max_document_bytes {
            return Err(SplendorError::new(
                ErrorCode::ResourceLimitExceeded,
                format!(
                    "Scene document is {} bytes; the limit is {}.",
                    json.len(),
                    self.max_document_bytes
                ),
            ));
        }
        // Non-finite floats serialise as `null`; never publish a version that cannot be read back.
        if let Err(e) = serde_json::from_str::<SceneDocument>(&json) {
            return Err(SplendorError::new(
                ErrorCode::InvalidGeometry,
                format!("Refusing a scene version that cannot be reloaded: {e}"),
            ));
        }
        Ok(json)
    }
}

const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS scenes (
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
    );
";

fn lock(conn: &Mutex<Connection>) -> MutexGuard<'_, Connection> {
    // A panic unwinds through any open `Transaction`, which rolls it back, so the connection
    // stays usable after poisoning.
    conn.lock().unwrap_or_else(PoisonError::into_inner)
}

fn lookup_idempotency(
    conn: &Connection,
    request_id: &str,
    payload_hash: &str,
) -> Result<Option<serde_json::Value>, SplendorError> {
    let row: Option<(String, String)> = conn
        .query_row(
            "SELECT payload_hash, response_json FROM idempotency_keys WHERE request_id = ?1",
            params![request_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db_err)?;
    match row {
        None => Ok(None),
        Some((hash, _)) if hash != payload_hash => {
            Err(SplendorError::idempotency_reused(request_id))
        }
        Some((_, response)) => from_json(&response).map(Some),
    }
}

fn scene_exists(conn: &Connection, scene_id: &str) -> Result<bool, SplendorError> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM scenes WHERE scene_id = ?1)",
        params![scene_id],
        |r| r.get(0),
    )
    .map_err(db_err)
}

fn scene_not_found(scene_id: &str) -> SplendorError {
    SplendorError::new(
        ErrorCode::SceneNotFound,
        format!("Scene '{scene_id}' not found."),
    )
}

fn get_job(conn: &Connection, job_id: &str) -> Result<JobRecord, SplendorError> {
    let json: Option<String> = conn
        .query_row(
            "SELECT job_json FROM jobs WHERE job_id = ?1",
            params![job_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?;
    let Some(json) = json else {
        return Err(SplendorError::new(
            ErrorCode::EntityNotFound,
            format!("Job '{job_id}' not found."),
        ));
    };
    from_json(&json)
}

fn collect<T>(
    conn: &Connection,
    sql: &str,
    params: impl rusqlite::Params,
    row: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Result<Vec<T>, SplendorError> {
    let mut stmt = conn.prepare(sql).map_err(db_err)?;
    let rows = stmt.query_map(params, row).map_err(db_err)?;
    rows.collect::<rusqlite::Result<Vec<T>>>().map_err(db_err)
}

fn branch_row(r: &Row<'_>) -> rusqlite::Result<BranchInfo> {
    Ok(BranchInfo {
        branch_id: r.get(0)?,
        scene_id: r.get(1)?,
        head_version_id: r.get(2)?,
        base_version_id: r.get(3)?,
        created_at: timestamp(r, 4)?,
        updated_at: timestamp(r, 5)?,
        description: r.get(6)?,
    })
}

fn timestamp(r: &Row<'_>, index: usize) -> rusqlite::Result<DateTime<Utc>> {
    let text: String = r.get(index)?;
    DateTime::parse_from_rfc3339(&text)
        .map(|d| d.with_timezone(&Utc))
        .map_err(|e| conversion_error(index, e))
}

fn json_column<T: serde::de::DeserializeOwned>(r: &Row<'_>, index: usize) -> rusqlite::Result<T> {
    let text: String = r.get(index)?;
    serde_json::from_str(&text).map_err(|e| conversion_error(index, e))
}

fn conversion_error(
    index: usize,
    error: impl std::error::Error + Send + Sync + 'static,
) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(index, rusqlite::types::Type::Text, Box::new(error))
}

fn to_json<T: Serialize>(value: &T) -> Result<String, SplendorError> {
    serde_json::to_string(value).map_err(|e| SplendorError::storage(e.to_string()))
}

fn from_json<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, SplendorError> {
    serde_json::from_str(text).map_err(|e| corrupt(format!("Stored record is unreadable: {e}")))
}

fn corrupt(message: impl Into<String>) -> SplendorError {
    SplendorError::new(ErrorCode::StorageCorruption, message)
}

fn db_err(e: rusqlite::Error) -> SplendorError {
    use rusqlite::ErrorCode as Sqlite;
    let code = match e.sqlite_error_code() {
        Some(Sqlite::DatabaseBusy | Sqlite::DatabaseLocked) => ErrorCode::LockConflict,
        Some(Sqlite::DatabaseCorrupt | Sqlite::NotADatabase) => ErrorCode::StorageCorruption,
        _ if matches!(e, rusqlite::Error::FromSqlConversionFailure(..)) => {
            ErrorCode::StorageCorruption
        }
        _ => ErrorCode::StorageError,
    };
    SplendorError::new(code, format!("SQLite: {e}"))
}

fn retry_busy<T>(mut f: impl FnMut() -> rusqlite::Result<T>) -> Result<T, SplendorError> {
    let deadline = Instant::now() + BUSY_TIMEOUT;
    loop {
        match f() {
            Ok(value) => return Ok(value),
            Err(e) => {
                let e = db_err(e);
                if e.code != ErrorCode::LockConflict || Instant::now() > deadline {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// Parse a geometry blob and verify that its payload still matches its content hash.
fn read_blob(path: &Path, content_hash: &str) -> Result<GeometryHandle, SplendorError> {
    let bytes = fs::read(path)
        .map_err(|e| corrupt(format!("Missing geometry blob {content_hash}: {e}")))?;
    let handle: GeometryHandle = serde_json::from_slice(&bytes)
        .map_err(|e| corrupt(format!("Corrupt geometry blob {content_hash}: {e}")))?;
    let payload =
        serde_json::to_vec(&handle.payload).map_err(|e| SplendorError::storage(e.to_string()))?;
    if sha256_hex(&payload) != content_hash || handle.content_hash != content_hash {
        return Err(corrupt(format!(
            "Geometry blob {content_hash} failed SHA-256 integrity verification"
        )));
    }
    Ok(handle)
}

/// Write `bytes` durably to `dest`: a synced temporary file renamed into place, then a synced
/// directory entry. Readers see either the old file or the complete new one.
fn write_atomic(dest: &Path, bytes: &[u8]) -> Result<(), SplendorError> {
    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    let tmp = dest.with_extension(format!(
        "tmp.{}.{}",
        std::process::id(),
        SEQUENCE.fetch_add(1, Ordering::Relaxed)
    ));
    let result = fs::File::create(&tmp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_all()
        })
        .and_then(|()| fs::rename(&tmp, dest))
        .and_then(|()| sync_parent(dest));
    result.map_err(|e| {
        let _ = fs::remove_file(&tmp);
        SplendorError::storage(format!("Atomic write of {} failed: {e}", dest.display()))
    })
}

#[cfg(unix)]
fn sync_parent(path: &Path) -> std::io::Result<()> {
    path.parent()
        .map_or(Ok(()), |dir| fs::File::open(dir)?.sync_all())
}

#[cfg(not(unix))]
fn sync_parent(_: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scene_documents_over_the_byte_limit_are_refused() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = SplendorStore::open(dir.path()).expect("open");
        store.max_document_bytes = 100;
        let doc = SceneDocument::new_empty("s", "s", Default::default(), Default::default());
        let error = store.create_scene(&doc).unwrap_err();
        assert_eq!(error.code, ErrorCode::ResourceLimitExceeded);
        assert!(!store.scene_exists("s").expect("query"));
    }
}
