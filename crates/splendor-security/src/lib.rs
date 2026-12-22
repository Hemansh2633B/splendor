//! Security policy, resource guardrails, path-traversal protection, session tokens,
//! and origin/host verification (`docs/SECURITY.md`).

use std::net::IpAddr;
use std::path::{Component, Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use splendor_core::{ErrorCode, SplendorError};
use uuid::Uuid;

/// Configurable per-operation and per-job resource budgets (`docs/SECURITY.md` §3).
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ResourceLimits {
    pub max_vertices_per_entity: usize,
    pub max_triangles_per_entity: usize,
    pub max_entities_per_scene: usize,
    pub max_sdf_grid_resolution: u32,
    pub max_job_timeout_ms: u64,
    pub max_parallel_jobs: usize,
    pub max_active_branches: usize,
    pub max_repair_attempts: usize,
    pub max_annotation_text_chars: usize,
    pub max_artifact_bytes: u64,
    pub max_request_bytes: usize,
    pub max_scene_document_bytes: usize,
    pub max_queued_jobs: usize,
    /// Verified geometry kept in memory between calls, measured in blob file bytes.
    pub max_geometry_cache_bytes: u64,
}

impl Default for ResourceLimits {
    fn default() -> Self {
        Self {
            max_vertices_per_entity: 500_000,
            max_triangles_per_entity: 1_000_000,
            max_entities_per_scene: 10_000,
            max_sdf_grid_resolution: 192,
            max_job_timeout_ms: 60_000,
            max_parallel_jobs: 4,
            max_active_branches: 128,
            max_repair_attempts: 5,
            max_annotation_text_chars: 4_000,
            max_artifact_bytes: 128 * 1024 * 1024,
            max_request_bytes: 1024 * 1024,
            max_scene_document_bytes: 32 * 1024 * 1024,
            max_queued_jobs: 64,
            max_geometry_cache_bytes: 64 * 1024 * 1024,
        }
    }
}

impl ResourceLimits {
    pub fn check_mesh_budget(
        &self,
        vertices: usize,
        triangles: usize,
    ) -> Result<(), SplendorError> {
        if vertices > self.max_vertices_per_entity {
            return Err(SplendorError::new(
                ErrorCode::ResourceLimitExceeded,
                format!(
                    "Mesh vertex count ({vertices}) exceeds configured budget ({}).",
                    self.max_vertices_per_entity
                ),
            )
            .with_details(serde_json::json!({
                "metric": "vertices",
                "measured": vertices,
                "limit": self.max_vertices_per_entity,
            })));
        }
        if triangles > self.max_triangles_per_entity {
            return Err(SplendorError::new(
                ErrorCode::ResourceLimitExceeded,
                format!(
                    "Mesh triangle count ({triangles}) exceeds configured budget ({}).",
                    self.max_triangles_per_entity
                ),
            )
            .with_details(serde_json::json!({
                "metric": "triangles",
                "measured": triangles,
                "limit": self.max_triangles_per_entity,
            })));
        }
        Ok(())
    }

    pub fn check_entity_count(&self, count: usize) -> Result<(), SplendorError> {
        if count > self.max_entities_per_scene {
            return Err(SplendorError::new(
                ErrorCode::ResourceLimitExceeded,
                format!(
                    "Scene entity count ({count}) exceeds configured budget ({}).",
                    self.max_entities_per_scene
                ),
            )
            .with_details(serde_json::json!({
                "metric": "entities",
                "measured": count,
                "limit": self.max_entities_per_scene,
            })));
        }
        Ok(())
    }

    pub fn check_sdf_resolution(&self, resolution: u32) -> Result<(), SplendorError> {
        if resolution > self.max_sdf_grid_resolution {
            return Err(SplendorError::new(
                ErrorCode::ResourceLimitExceeded,
                format!(
                    "Requested SDF resolution ({resolution}) exceeds limit ({}).",
                    self.max_sdf_grid_resolution
                ),
            )
            .with_details(serde_json::json!({
                "metric": "sdf_resolution",
                "measured": resolution,
                "limit": self.max_sdf_grid_resolution,
            })));
        }
        Ok(())
    }
}

/// Validate a safe identifier (asset_id, scene_id, filename segment) to prevent path traversal.
pub fn validate_safe_identifier(id: &str, field_name: &str) -> Result<(), SplendorError> {
    if id.is_empty() || id.len() > 128 {
        return Err(SplendorError::invalid_argument(format!(
            "{field_name} must be between 1 and 128 characters."
        )));
    }
    if id.contains("..") || id.contains('/') || id.contains('\\') || id.contains('\0') {
        return Err(SplendorError::new(
            ErrorCode::PathTraversalDenied,
            format!("Illegal path separator or traversal sequence in {field_name}."),
        ));
    }
    if !id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
    {
        return Err(SplendorError::invalid_argument(format!(
            "{field_name} '{id}' contains disallowed characters."
        )));
    }
    if id.starts_with('.') {
        return Err(SplendorError::new(
            ErrorCode::PathTraversalDenied,
            format!("{field_name} cannot start with '.'."),
        ));
    }
    Ok(())
}

/// Safely resolve a relative path strictly underneath `root`, rejecting `..`, absolute paths,
/// null bytes, and symlinks escaping `root`.
pub fn resolve_confined_path(root: &Path, relative: &Path) -> Result<PathBuf, SplendorError> {
    if relative.is_absolute() {
        return Err(SplendorError::new(
            ErrorCode::PathTraversalDenied,
            "Absolute paths are forbidden; path must be relative to the artifact root.",
        ));
    }
    let raw_str = relative.to_string_lossy();
    if raw_str.contains('\0') {
        return Err(SplendorError::new(
            ErrorCode::PathTraversalDenied,
            "Null byte in path is forbidden.",
        ));
    }
    let mut normalized = PathBuf::new();
    for comp in relative.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s == "." || s == ".." {
                    return Err(SplendorError::new(
                        ErrorCode::PathTraversalDenied,
                        "Traversal segment rejected.",
                    ));
                }
                normalized.push(seg);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(SplendorError::new(
                    ErrorCode::PathTraversalDenied,
                    "Parent directory ('..') or root escape is forbidden.",
                ));
            }
        }
    }
    if normalized.as_os_str().is_empty() {
        return Err(SplendorError::new(
            ErrorCode::PathTraversalDenied,
            "Empty relative path is not permitted.",
        ));
    }

    let canon_root = root.canonicalize().map_err(|e| {
        SplendorError::storage(format!(
            "Artifact root '{}' inaccessible: {e}",
            root.display()
        ))
    })?;
    let candidate = canon_root.join(&normalized);

    // Check existing ancestors for symlink escapes.
    let mut probe = candidate.as_path();
    while !probe.exists() {
        if let Some(parent) = probe.parent() {
            probe = parent;
        } else {
            break;
        }
    }
    if probe.exists() {
        let canon_probe = probe.canonicalize().map_err(|e| {
            SplendorError::new(
                ErrorCode::PathTraversalDenied,
                format!("Failed to canonicalize path '{}': {e}", probe.display()),
            )
        })?;
        if !canon_probe.starts_with(&canon_root) {
            return Err(SplendorError::new(
                ErrorCode::PathTraversalDenied,
                "Symlink escape outside artifact root denied.",
            ));
        }
    }

    Ok(candidate)
}

/// Network and HTTP session security policy for `splendor-api`.
#[derive(Debug, Clone)]
pub struct ViewerSecurityConfig {
    pub bind_ip: IpAddr,
    pub allow_non_loopback: bool,
    pub session_token: String,
    pub allowed_hosts: Vec<String>,
}

impl Default for ViewerSecurityConfig {
    fn default() -> Self {
        Self {
            bind_ip: IpAddr::from([127, 0, 0, 1]),
            allow_non_loopback: false,
            session_token: format!("tok_{}", Uuid::new_v4().simple()),
            allowed_hosts: vec![
                "127.0.0.1".to_string(),
                "localhost".to_string(),
                "[::1]".to_string(),
            ],
        }
    }
}

impl ViewerSecurityConfig {
    pub fn validate_bind(&self) -> Result<(), SplendorError> {
        if !self.bind_ip.is_loopback() && !self.allow_non_loopback {
            return Err(SplendorError::new(
                ErrorCode::Unauthorized,
                format!(
                    "Refusing to bind viewer server to non-loopback address {} without explicit allow_non_loopback.",
                    self.bind_ip
                ),
            ));
        }
        Ok(())
    }

    pub fn verify_host(&self, host_header: Option<&str>) -> Result<(), SplendorError> {
        let Some(raw_host) = host_header else {
            return Err(SplendorError::new(
                ErrorCode::Unauthorized,
                "Missing HTTP Host header.",
            ));
        };
        let host_only = if raw_host.starts_with('[') {
            raw_host
                .split(']')
                .next()
                .map(|s| format!("{s}]"))
                .unwrap_or_default()
        } else {
            raw_host.split(':').next().unwrap_or_default().to_string()
        };
        let allowed = self.allowed_hosts.iter().any(|h| {
            h.eq_ignore_ascii_case(&host_only)
                || (h == "*.e2b.app" && host_only.to_ascii_lowercase().ends_with(".e2b.app"))
        });
        if !allowed {
            return Err(SplendorError::new(
                ErrorCode::Unauthorized,
                format!("Host '{raw_host}' is not in the viewer allowlist."),
            ));
        }
        Ok(())
    }

    pub fn verify_write_request(
        &self,
        host_header: Option<&str>,
        origin_header: Option<&str>,
        token_header: Option<&str>,
    ) -> Result<(), SplendorError> {
        self.verify_host(host_header)?;
        // Verify session token in constant-length check
        let Some(supplied) = token_header else {
            return Err(SplendorError::new(
                ErrorCode::Unauthorized,
                "Missing X-Splendor-Session token header on write endpoint.",
            ));
        };
        if !constant_time_eq(supplied.as_bytes(), self.session_token.as_bytes()) {
            return Err(SplendorError::new(
                ErrorCode::Unauthorized,
                "Invalid X-Splendor-Session token.",
            ));
        }
        // If Origin header is present, ensure its host matches an allowed host
        if let Some(origin) = origin_header {
            let stripped = origin
                .strip_prefix("http://")
                .or_else(|| origin.strip_prefix("https://"))
                .ok_or_else(|| {
                    SplendorError::new(
                        ErrorCode::Unauthorized,
                        format!("Invalid Origin header '{origin}'."),
                    )
                })?;
            let origin_host = stripped.split('/').next().unwrap_or_default();
            self.verify_host(Some(origin_host))?;
        }
        Ok(())
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal_and_symlinks() {
        let tmp = std::env::temp_dir().join(format!("splendor_sec_test_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        assert!(resolve_confined_path(&tmp, Path::new("../etc/passwd")).is_err());
        assert!(resolve_confined_path(&tmp, Path::new("/etc/passwd")).is_err());
        assert!(resolve_confined_path(&tmp, Path::new("bundles/../../secret")).is_err());
        let ok = resolve_confined_path(&tmp, Path::new("bundles/asset_01/model.glb")).unwrap();
        assert!(ok.ends_with("bundles/asset_01/model.glb"));

        #[cfg(unix)]
        {
            let link_path = tmp.join("escape_link");
            std::os::unix::fs::symlink("/etc", &link_path).unwrap();
            assert!(resolve_confined_path(&tmp, Path::new("escape_link/hosts")).is_err());
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn enforces_loopback_origin_and_session_token() {
        let cfg = ViewerSecurityConfig::default();
        assert!(cfg.validate_bind().is_ok());

        let mut bad_bind = cfg.clone();
        bad_bind.bind_ip = IpAddr::from([0, 0, 0, 0]);
        assert!(bad_bind.validate_bind().is_err());

        assert!(cfg
            .verify_write_request(
                Some("127.0.0.1:8080"),
                Some("http://127.0.0.1:8080"),
                Some(&cfg.session_token)
            )
            .is_ok());
        assert!(cfg
            .verify_write_request(
                Some("127.0.0.1:8080"),
                Some("https://evil.example.com"),
                Some(&cfg.session_token)
            )
            .is_err());
        assert!(cfg
            .verify_write_request(
                Some("127.0.0.1:8080"),
                Some("http://127.0.0.1:8080"),
                Some("wrong_token")
            )
            .is_err());
    }
}
