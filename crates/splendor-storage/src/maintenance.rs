//! Integrity verification, garbage collection, backup and restore (`docs/ARCHITECTURE.md` §8).

use std::collections::{BTreeSet, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use rusqlite::{params, Connection, OpenFlags};
use serde::Serialize;
use splendor_core::{sha256_hex, SplendorError};
use splendor_export::ExportArtifactMetadata;
use splendor_qa::QaReport;
use splendor_scene::SceneDocument;

use crate::{
    collect, corrupt, db_err, json_column, read_blob, timestamp, JobRecord, ReviewAnnotation,
    ReviewApprovalRecord, ReviewManifest, SplendorStore, SCHEMA_VERSION,
};

/// Directories that hold artifact files next to the database.
const ARTIFACT_DIRS: [&str; 4] = ["blobs", "exports", "bundles", "renders"];

/// Result of checking every persisted record and the files it references.
#[derive(Debug, Clone, Default, Serialize)]
pub struct IntegrityReport {
    pub ok: bool,
    pub scene_versions: usize,
    pub geometry_resources: usize,
    pub exports: usize,
    pub review_bundles: usize,
    pub problems: Vec<String>,
}

/// Unreferenced files found (and, unless `dry_run`, removed) by [`SplendorStore::gc`].
#[derive(Debug, Clone, Default, Serialize)]
pub struct GcReport {
    pub dry_run: bool,
    pub removed: Vec<String>,
    pub reclaimed_bytes: u64,
}

impl SplendorStore {
    /// Verify the database and every record and file it references. Read-only.
    pub fn verify_integrity(&self) -> Result<IntegrityReport, SplendorError> {
        verify(&self.read(), &self.root_dir)
    }

    /// Delete files that no database row references and that are older than `min_age`
    /// (temporary files, artifacts of replayed or failed requests). Indexed geometry is kept:
    /// scene history, provenance and topology references may still use it.
    pub fn gc(&self, min_age: Duration, dry_run: bool) -> Result<GcReport, SplendorError> {
        let now = SystemTime::now();
        let root = self.root_dir.clone();
        // Holding the write lock stops a concurrent writer from indexing a file between the
        // reference check and its removal.
        self.write(|w| {
            let column = |sql| {
                collect(w.tx, sql, [], |r| r.get::<_, String>(0)).map(HashSet::<String>::from_iter)
            };
            let blobs = column("SELECT content_hash FROM geometry_resources")?;
            let exports = column("SELECT export_id FROM exports")?;
            let bundles = column("SELECT asset_id FROM review_bundles")?;
            let mut report = GcReport {
                dry_run,
                ..Default::default()
            };
            let old_enough = |path: &Path| {
                fs::metadata(path)
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| now.duration_since(t).is_ok_and(|age| age >= min_age))
            };
            for entry in entries(&root.join("blobs"))? {
                let referenced = entry
                    .file_name()
                    .and_then(|n| n.to_str())
                    .and_then(|n| n.strip_suffix(".json"))
                    .is_some_and(|hash| blobs.contains(hash));
                if !referenced && old_enough(&entry) {
                    remove(&root, &entry, &mut report)?;
                }
            }
            for (area, known) in [("exports", &exports), ("bundles", &bundles)] {
                for entry in entries(&root.join(area))? {
                    let referenced = entry
                        .file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|id| known.contains(id));
                    if !referenced && old_enough(&entry) {
                        remove(&root, &entry, &mut report)?;
                    } else if referenced {
                        for file in entries(&entry)? {
                            if is_temporary(&file) && old_enough(&file) {
                                remove(&root, &file, &mut report)?;
                            }
                        }
                    }
                }
            }
            for entry in entries(&root.join("renders"))? {
                if is_temporary(&entry) && old_enough(&entry) {
                    remove(&root, &entry, &mut report)?;
                }
            }
            Ok(report)
        })
    }

    /// Write a consistent copy of the database and artifacts to `backup_dir`, which must be
    /// empty or absent, then verify the copy.
    pub fn backup_to(&self, backup_dir: &Path) -> Result<IntegrityReport, SplendorError> {
        require_empty(backup_dir)?;
        let database = backup_dir.join("splendor.sqlite");
        {
            let conn = crate::lock(&self.writer);
            conn.execute("VACUUM INTO ?1", params![database.to_string_lossy()])
                .map_err(db_err)?;
        }
        // Artifacts are written before the rows that reference them and are never removed
        // while referenced, so copying after the snapshot captures everything it needs.
        for dir in ARTIFACT_DIRS {
            copy_tree(&self.root_dir.join(dir), &backup_dir.join(dir))?;
        }
        verify_directory(backup_dir)
    }

    /// Restore a backup into `target`, which must be empty or absent. The backup is verified
    /// first and left unmodified.
    pub fn restore(backup_dir: &Path, target: &Path) -> Result<IntegrityReport, SplendorError> {
        let report = verify_directory(backup_dir)?;
        if !report.ok {
            return Err(corrupt(format!(
                "Backup failed verification: {}",
                report.problems.join("; ")
            )));
        }
        require_empty(target)?;
        fs::copy(
            backup_dir.join("splendor.sqlite"),
            target.join("splendor.sqlite"),
        )
        .map_err(io_error)?;
        for dir in ARTIFACT_DIRS {
            copy_tree(&backup_dir.join(dir), &target.join(dir))?;
        }
        SplendorStore::open(target)?.verify_integrity()
    }
}

/// Verify a data directory that this process has not opened, such as a backup.
fn verify_directory(root: &Path) -> Result<IntegrityReport, SplendorError> {
    let conn = Connection::open_with_flags(
        root.join("splendor.sqlite"),
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(db_err)?;
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .map_err(db_err)?;
    if version > SCHEMA_VERSION {
        return Err(SplendorError::storage(format!(
            "Storage schema {version} is newer than the supported {SCHEMA_VERSION}."
        )));
    }
    verify(&conn, root)
}

fn verify(conn: &Connection, root: &Path) -> Result<IntegrityReport, SplendorError> {
    let mut report = IntegrityReport::default();
    let checks: Vec<String> = collect(conn, "PRAGMA integrity_check", [], |r| r.get(0))?;
    report.problems.extend(
        checks
            .into_iter()
            .filter(|c| c != "ok")
            .map(|c| format!("SQLite: {c}")),
    );

    let mut resources = BTreeSet::new();
    let geometry: Vec<(String, String, String)> = collect(
        conn,
        "SELECT resource_id, content_hash, representation FROM geometry_resources",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    for (resource_id, hash, representation) in geometry {
        report.geometry_resources += 1;
        match read_blob(&root.join("blobs").join(format!("{hash}.json")), &hash) {
            Ok(handle) if handle.representation().as_str() != representation => report
                .problems
                .push(format!("geometry {resource_id}: representation mismatch")),
            Ok(_) => {}
            Err(e) => report
                .problems
                .push(format!("geometry {resource_id}: {}", e.message)),
        }
        resources.insert(resource_id);
    }

    let mut versions = BTreeSet::new();
    let documents: Vec<(String, String, String)> = collect(
        conn,
        "SELECT scene_id, version_id, document_json FROM scene_versions",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    for (scene_id, version_id, json) in documents {
        report.scene_versions += 1;
        match serde_json::from_str::<SceneDocument>(&json) {
            Ok(doc) => {
                for entity in doc.entities.values() {
                    for reference in &entity.geometry_refs {
                        if !resources.contains(&reference.resource_id) {
                            report.problems.push(format!(
                                "scene {scene_id} {version_id}: entity {} references missing geometry {}",
                                entity.id, reference.resource_id
                            ));
                        }
                    }
                }
            }
            Err(e) => report
                .problems
                .push(format!("scene {scene_id} {version_id}: {e}")),
        }
        versions.insert((scene_id, version_id));
    }
    let heads: Vec<(String, String, String)> = collect(
        conn,
        "SELECT scene_id, branch_id, head_version_id FROM branches",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    for (scene_id, branch_id, head) in heads {
        if !versions.contains(&(scene_id.clone(), head.clone())) {
            report.problems.push(format!(
                "scene {scene_id} branch {branch_id}: head {head} is missing"
            ));
        }
    }

    record_rows(
        conn,
        &mut report,
        "operations",
        |r| {
            json_column::<serde_json::Value>(r, 0)?;
            timestamp(r, 1).map(drop)
        },
        "SELECT parameters_json, created_at FROM operations",
    );
    record_rows(
        conn,
        &mut report,
        "qa_reports",
        |r| json_column::<QaReport>(r, 0).map(drop),
        "SELECT report_json FROM qa_reports",
    );
    record_rows(
        conn,
        &mut report,
        "annotations",
        |r| json_column::<ReviewAnnotation>(r, 0).map(drop),
        "SELECT annotation_json FROM annotations",
    );
    record_rows(
        conn,
        &mut report,
        "approvals",
        |r| json_column::<ReviewApprovalRecord>(r, 0).map(drop),
        "SELECT approval_json FROM approvals",
    );
    record_rows(
        conn,
        &mut report,
        "jobs",
        |r| json_column::<JobRecord>(r, 0).map(drop),
        "SELECT job_json FROM jobs",
    );

    let exports: Vec<String> =
        collect(conn, "SELECT metadata_json FROM exports", [], |r| r.get(0))?;
    for json in exports {
        report.exports += 1;
        match serde_json::from_str::<ExportArtifactMetadata>(&json) {
            Ok(meta) => match fs::read(root.join(&meta.relative_path)) {
                Ok(bytes) if sha256_hex(&bytes) == meta.sha256 => {}
                Ok(_) => report
                    .problems
                    .push(format!("export {}: hash mismatch", meta.export_id)),
                Err(e) => report
                    .problems
                    .push(format!("export {}: {e}", meta.export_id)),
            },
            Err(e) => report.problems.push(format!("export metadata: {e}")),
        }
    }
    let manifests: Vec<String> =
        collect(conn, "SELECT manifest_json FROM review_bundles", [], |r| {
            r.get(0)
        })?;
    for json in manifests {
        report.review_bundles += 1;
        match serde_json::from_str::<ReviewManifest>(&json) {
            Ok(manifest) => {
                let dir = root.join("bundles").join(&manifest.asset_id);
                for file in &manifest.files {
                    let ok = fs::read(dir.join(&file.path))
                        .is_ok_and(|bytes| sha256_hex(&bytes) == file.sha256);
                    if !ok {
                        report.problems.push(format!(
                            "bundle {}: {} is missing or altered",
                            manifest.asset_id, file.path
                        ));
                    }
                }
            }
            Err(e) => report.problems.push(format!("bundle manifest: {e}")),
        }
    }

    report.ok = report.problems.is_empty();
    Ok(report)
}

/// Decode every row of a record table, reporting failures instead of stopping at the first.
fn record_rows(
    conn: &Connection,
    report: &mut IntegrityReport,
    table: &str,
    decode: impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<()>,
    sql: &str,
) {
    let result = collect(conn, sql, [], |r| {
        Ok(decode(r).err().map(|e| e.to_string()))
    });
    match result {
        Ok(rows) => report
            .problems
            .extend(rows.into_iter().flatten().map(|e| format!("{table}: {e}"))),
        Err(e) => report.problems.push(format!("{table}: {}", e.message)),
    }
}

fn entries(dir: &Path) -> Result<Vec<PathBuf>, SplendorError> {
    match fs::read_dir(dir) {
        Ok(read) => read
            .map(|entry| entry.map(|e| e.path()).map_err(io_error))
            .collect(),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(io_error(e)),
    }
}

fn is_temporary(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.contains(".tmp."))
}

fn remove(root: &Path, path: &Path, report: &mut GcReport) -> Result<(), SplendorError> {
    let size = tree_size(path)?;
    if !report.dry_run {
        if path.is_dir() {
            fs::remove_dir_all(path).map_err(io_error)?;
        } else {
            fs::remove_file(path).map_err(io_error)?;
        }
    }
    report.reclaimed_bytes += size;
    report.removed.push(
        path.strip_prefix(root)
            .unwrap_or(path)
            .display()
            .to_string(),
    );
    Ok(())
}

fn tree_size(path: &Path) -> Result<u64, SplendorError> {
    let metadata = fs::symlink_metadata(path).map_err(io_error)?;
    if metadata.is_dir() {
        entries(path)?.iter().map(|p| tree_size(p)).sum()
    } else {
        Ok(metadata.len())
    }
}

fn require_empty(dir: &Path) -> Result<(), SplendorError> {
    fs::create_dir_all(dir).map_err(io_error)?;
    if !entries(dir)?.is_empty() {
        return Err(SplendorError::invalid_argument(format!(
            "Target directory '{}' must be empty or absent.",
            dir.display()
        )));
    }
    Ok(())
}

fn copy_tree(src: &Path, dst: &Path) -> Result<(), SplendorError> {
    fs::create_dir_all(dst).map_err(io_error)?;
    for entry in entries(src)? {
        let Some(name) = entry.file_name() else {
            continue;
        };
        let metadata = fs::symlink_metadata(&entry).map_err(io_error)?;
        if metadata.is_dir() {
            copy_tree(&entry, &dst.join(name))?;
        } else if metadata.is_file() && !is_temporary(&entry) {
            fs::copy(&entry, dst.join(name)).map_err(io_error)?;
        }
    }
    Ok(())
}

fn io_error(e: std::io::Error) -> SplendorError {
    SplendorError::storage(format!("Filesystem error: {e}"))
}
