# Repository Assessment & Initial Audit

**Date:** 2026-12-09
**Branch:** `arena/07b1e871-splendor` (branched from `e65698117c7eb46c757f759d9048df293005b53a`)

## 1. Existing Repository State

Prior to implementation, the repository contained **zero implementation files** and consisted solely of specification documents and JSON schemas:

- **Documentation (`docs/` & root):**
  - `README.md` — Product contract and high-level workflow.
  - `AGENTS.md` — Mandatory engineering invariants and agent workflow rules.
  - `docs/PRODUCT_REQUIREMENTS.md` — RQ-01 through RQ-12 and 12 first-release acceptance criteria.
  - `docs/ARCHITECTURE.md` — Layer boundaries, versioned DAG, replay model, concurrency, jobs, storage, failure model.
  - `docs/AI_PROTOCOL.md` — MCP surface, request/response envelopes, idempotency, version preconditions, error codes.
  - `docs/SCENE_FORMAT.md` — Canonical scene graph, stable IDs, right-handed `+Z` up frame, multi-representation geometry, provenance.
  - `docs/LOCAL_VIEWER.md` — Review bundle structure, `/api/v1/...` HTTP routes, spatial annotations, security rules.
  - `docs/QA_AND_EXPORT.md` — 6-state QA contract (`PASS`, `WARN`, `FAIL`, `NOT_RUN`, `NOT_APPLICABLE`, `INCONCLUSIVE`), bounded repair loop, export caveats.
  - `docs/SECURITY.md` — Loopback binding, session tokens, Origin/Host checks, path traversal prevention, resource budgets.
  - `docs/ROADMAP.md` — Phased delivery order (Phases 0–6).
  - `docs/FEATURE_CATALOG.md` — 105 target capabilities mapped to phases.
  - `docs/AI_AGENT_WORKFLOW.md` — Engineering execution and verification workflow.
- **Schemas (`schemas/`):**
  - `schemas/tool-request.schema.json` — Common mutating request envelope (`protocol_version = "1.0"`, `request_id`, `branch_id`, `expected_scene_version`, `operation`, `parameters`).
  - `schemas/qa-finding.schema.json` — Structured QA finding schema (`additionalProperties: false`).
  - `schemas/review-manifest.schema.json` — Review bundle manifest (`manifest_version = "1.0.0"`, `files` with SHA-256 hashes, `parts`, `validation_summary`).
  - `schemas/review-annotation.schema.json` — Spatial annotation schema (`position` with `value`/`frame`/`unit`, `status`, `category`, `severity`).
- **Missing components:**
  - No `Cargo.toml`, Rust crates, CLI, MCP server, HTTP API, geometry kernels, QA subsystem, exporter, persistence layer, frontend viewer, tests, ADRs, or `.github/workflows/` CI definitions existed.

## 2. Architectural Observations & Reconciliation

1. **Coordinate System Reconciliation (Splendor `+Z` up vs. glTF `+Y` up):**
   - `docs/SCENE_FORMAT.md` specifies a right-handed world frame with `+Z` up and `-Y` forward as canonical.
   - glTF 2.0 / GLB mandates right-handed `+Y` up (`+Z` forward).
   - **Resolution:** Canonical scene coordinates, bounding boxes, spatial queries, and review annotations remain strictly in Splendor's canonical `+Z` up frame (or explicitly declared frame). During GLB export, either a root coordinate-conversion node (`+Z` up -> `+Y` up) or explicit viewer camera `+Z`-up configuration is documented in the manifest's `coordinates` block so round-trip world positions on clicked annotations map back to exact canonical `+Z`-up coordinates without ambiguity. We keep GLB mesh coordinates in the scene's declared frame inside a root scene node and configure the Three.js viewer with `camera.up.set(0, 0, 1)` when `manifest.coordinates.up_axis == "+Z"`, AND record the exact axis convention in the manifest and GLB `asset.extras` so external glTF viewers and Splendor's viewer stay 100% consistent.
2. **Schema Strictness (`additionalProperties: false`):**
   - All four existing schemas in `schemas/` specify `"additionalProperties": false` at the top level.
   - All Rust structs serializing to `qa-finding`, `review-annotation`, `review-manifest`, and `tool-request` MUST match those exact field names and enum variants (`PASS`, `WARN`, `FAIL`, `NOT_RUN`, `NOT_APPLICABLE`, `INCONCLUSIVE`; `open`, `acknowledged`, `resolved`, `rejected`) and omit `None` optional fields where schema types do not allow `null`.
3. **Representation Honesty:**
   - Exact CAD (`BRep`), polygon meshes (`Mesh`), and implicit fields (`Sdf`) must be modeled as distinct representation families with explicit `KernelCapabilities` and explicit conversion-loss metadata when tessellated to `Mesh` or exported to GLB/STL/STEP.

## 3. Dependency & Licensing Audit

| Dependency | Version | License | Role & Justification |
|---|---|---|---|
| `tokio` | 1.54.1 | MIT | Async runtime for MCP stdio/HTTP, job scheduling, and server |
| `rmcp` | 3.12.1 | MIT / Apache-2.0 | Official Model Context Protocol Rust SDK (`ServerHandler`, `ClientHandler`, stdio) |
| `axum` | 0.8.9 | MIT | Loopback HTTP API and static viewer hosting |
| `serde` / `serde_json` | 1.0 | MIT / Apache-2.0 | Canonical scene, protocol, and schema serialization |
| `schemars` | 1.2.3 | MIT | Draft 2020-12 JSON Schema generation for MCP tools |
| `rusqlite` | 0.32.1 (`bundled`) | MIT | Self-contained transactional SQLite persistence without host C library version drift |
| `glam` | 0.29.3 | MIT / Apache-2.0 | Fast deterministic f32/f64 3D transforms, quaternions, matrices, and ray math |
| `manifold-rust` | 0.19.6 | Apache-2.0 | Pure-Rust port of Manifold v3.5.4 with exact rational fallback (`dashu`) for guaranteed-manifold 3D booleans, extrusion, revolution, convex hulls, and SDF level sets |
| `clipper2-rust` | 1.3.0 | BSL-1.0 | Pure-Rust 2D polygon clipping/offsetting used by `manifold-rust` |
| `rayon` | 1.12.0 | MIT / Apache-2.0 | Deterministic CPU worker parallelism for heavy geometry & QA jobs |
| `sha2` | 0.11.3 | MIT / Apache-2.0 | SHA-256 content addressing for geometry blobs and exported artifacts |
| `uuid` | 1.29.3 | MIT / Apache-2.0 | Unique IDs where caller does not supply deterministic IDs |
| `chrono` | 0.4.45 | MIT / Apache-2.0 | RFC 3339 timestamps for manifests, operations, and annotations |
| `clap` | 4.6.10 | MIT / Apache-2.0 | Structured CLI interface (`splendor-cli`, `splendor-server`) |
| `three` (viewer) | 0.187.0 | MIT | Local bundled WebGL2 3D rendering and GLB loading (zero external CDN calls) |

All selected dependencies use permissive open-source licenses (MIT, Apache-2.0, BSL-1.0) with no copyleft (GPL/AGPL) or proprietary restrictions, and zero mandatory cloud dependencies.
