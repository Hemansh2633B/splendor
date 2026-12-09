# ADR-0001: Rust Workspace and Module Boundaries

- **Status:** Accepted
- **Date:** 2026-12-09

## Context

Splendor is an AI-native, headless 3D modeling and geometry engineering platform. Its architecture requires strict separation between:
1. Domain identifiers, units, frames, errors, and capability descriptors (`splendor-core`).
2. Semantic scene graph, parametric feature history, constraints, materials, DAG versioning, and multi-agent locks (`splendor-scene`).
3. Geometry representations, kernel trait contracts, and separate backend implementations for Mesh, B-Rep, and SDF (`splendor-kernel`, `splendor-kernel-mesh`, `splendor-kernel-brep`, `splendor-kernel-sdf`).
4. Spatial queries, measurements, placement verbs, connectors, clearances, and contacts (`splendor-spatial`).
5. Automated geometric/spatial quality assurance and bounded candidate repair (`splendor-qa`).
6. Format-independent export and round-trip verification (`splendor-export`), plus headless diagnostic SVG contact-sheet rendering (`splendor-render`).
7. Transactional SQLite + content-addressed blob persistence (`splendor-storage`), security/resource guardrails (`splendor-security`), and async CPU-worker job scheduling (`splendor-jobs`).
8. Canonical application runtime & operation engine (`splendor-operations`).
9. Control-plane protocols: typed request/response schemas (`splendor-protocol`), official Rust MCP server (`splendor-mcp`), and loopback Axum HTTP review/orchestration API (`splendor-api`).
10. Executable entrypoints (`apps/splendor-server`, `apps/splendor-cli`) and bundled offline Three.js TypeScript web viewer (`viewer/`).

## Decision

Adopt a Cargo workspace with resolver `"2"` and unidirectional crate dependencies:
- Lower layers (`splendor-core`, `splendor-scene`, `splendor-kernel*`, `splendor-spatial`, `splendor-qa`, `splendor-export`, `splendor-storage`, `splendor-security`, `splendor-jobs`) never depend on `splendor-mcp`, `splendor-api`, or `viewer/`.
- `splendor-operations` coordinates transactions across scene state, kernels, storage, QA, exports, and jobs.
- `splendor-mcp` and `splendor-api` are thin adapters with schema-described discovery over `splendor-operations`.
- The browser viewer (`viewer/`) is built into static assets served locally by `splendor-api` and holds zero authoritative scene state.

## Consequences

- Headless modeling works in embedded stdio mode, daemon HTTP mode, batch CLI mode, and Rust integration tests without starting a browser or GUI.
- New geometry kernels, simulation solvers, or exporters can be added without modifying MCP or viewer transport code.

## Implementation boundary

This ADR describes modular boundaries, not full capability completion. See ../IMPLEMENTATION.md and ADR-0002 for experimental representation limitations and missing acceptance gates.
