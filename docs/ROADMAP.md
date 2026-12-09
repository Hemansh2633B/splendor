# Delivery roadmap

> Target specification. Current shipped behavior, executed tests, and gaps are documented in [IMPLEMENTATION.md](IMPLEMENTATION.md).


## 1. Planning rule

The 105-item feature catalog is a target capability map, not an instruction to implement every subsystem before the first usable release. Splendor should be delivered as vertical slices with stable interfaces. Prioritize a working agent-to-model-to-local-viewer loop, then extend geometry and automation.

All features are currently **specified, not implemented** in this repository. The phases below are proposed dependencies, not statements of current progress.

## 2. Phase 0 — Contract and project foundation

Deliver:
- repository conventions, architectural decision records, scene/protocol versioning policy;
- formal schemas for request envelopes, scene manifest, entities, findings, jobs, and annotations;
- tool capability negotiation contract;
- security and resource-limit defaults;
- CI skeleton and deterministic sample fixtures.

Exit gate: schemas validate in CI; every planned tool is marked supported, experimental, or not implemented; no ambiguous claim of feature completeness.

## 3. Phase 1 — First vertical slice

Deliver:
- headless runtime process and MCP stdio server;
- scene create/inspect and entity CRUD;
- primitive geometry and transforms;
- one stable boolean path;
- operation log and immutable snapshot IDs;
- simple branch create/compare/rollback;
- bounds/dimensions and baseline mesh/B-Rep lint;
- GLB export and review manifest;
- localhost viewer with navigation, part tree, metadata, and annotations;
- integration tests from agent tool call to browser review.

Exit gate: all first-release acceptance criteria in PRODUCT_REQUIREMENTS.md pass end-to-end on a clean machine without cloud services.

## 4. Phase 2 — Reliable parametric and spatial modeling

Deliver:
- sketch constraints and solver;
- extrude, revolve, loft, sweep, shell, fillet, chamfer;
- robust placement verbs, coordinate frames, connectors, mates;
- semantic selectors and persistent topological references;
- improved exact/mesh boolean and rollback behavior;
- scoped locks, concurrent subassembly work, operation cherry-pick;
- regression assertions for existing assets.

Exit gate: representative mechanical and architectural scenes can be built and modified without relying on raw vertex indices or manual scene-file edits.

## 5. Phase 3 — Mesh and material pipeline

Deliver:
- remesh, subdivision, decimation, normals, mesh repair;
- UV generation, packing, texel density, atlas support;
- LOD chains and bake pipeline;
- PBR materials, MaterialX interoperability, procedural textures;
- collision hulls and instance deduplication;
- viewer diagnostic overlays and version comparison.

Exit gate: a sample asset can be exported to a real-time target with verified geometry, UVs, textures, LODs, and collision proxies.

## 6. Phase 4 — Automated critique and candidate evaluation

Deliver:
- synchronized diagnostic contact sheets and false-color passes;
- VLM review adapter with structured localization;
- requirement-to-geometry coverage records;
- candidate tournament, ranking, and side-effect comparison;
- bounded self-healing repair loop;
- executive report, uncertainty map, provenance audit, approval record.

Exit gate: an agent can generate multiple candidates, explain the measured trade-offs, repair a bounded set of failures, and preserve a traceable final branch.

## 7. Phase 5 — Rigging, simulation, and manufacturing analysis

Deliver:
- joint inference, articulated rigs, IK, skinning;
- motion/clearance sweeps and rigid-body stability;
- selected cloth/soft-body workflows;
- material-aware mass and inertia;
- FEA/DFM integrations with explicit assumptions and solver provenance;
- manufacturing profiles and round-trip export validation.

Exit gate: each analysis domain has benchmark fixtures, known limitations, and independent validation evidence. A heuristic must not be labelled a certified simulation.

## 8. Phase 6 — Advanced and research integrations

Potential deliverables:
- neural latent/SDF/Gaussian-splat ingestion;
- feature-history reconstruction from arbitrary imported meshes;
- advanced quad retopology and multi-UDIM workflows;
- high-resolution volumetric remeshing and SDF tooling;
- specialized multi-agent scene scheduling and high-scale DAG operations;
- richer USD composition and engine-prefab packaging.

These capabilities are high-complexity and should remain optional until their accuracy, performance, licensing, and maintenance costs are measured.

## 9. Dependency order

The recommended dependency chain is:

1. stable IDs, units, frames, and scene schema;
2. operation engine, atomic commits, version IDs, and logs;
3. geometry adapters and semantic query layer;
4. MCP schemas and local orchestration;
5. QA model and structured diagnostics;
6. export artifacts and manifest;
7. local viewer and review-to-agent annotations;
8. parallelism, candidate selection, and repair automation;
9. advanced geometry and simulation integrations.

The viewer should be implemented early alongside the first export path, not postponed until all modeling features exist.

## 10. Release checklist

Before any milestone is called complete:
- linked acceptance tests exist;
- tool schemas match implementation;
- unsupported features return UNSUPPORTED_CAPABILITY;
- documentation identifies backend limitations;
- a clean environment can reproduce the example;
- sample artifacts can be verified by hash;
- security/resource tests pass;
- release notes distinguish shipped, experimental, deferred, and unsupported capabilities.
