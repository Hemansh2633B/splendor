# Implementation checkpoint — 2026-12-09

For practical setup and commands, see [USER_GUIDE.md](USER_GUIDE.md); for supported exports and saved project data, see [FILE_FORMATS.md](FILE_FORMATS.md).


The other design documents describe the target product. This document and
`FEATURE_STATUS.md` describe the current implementation, not that target.

## A. Delivered architecture

19 nonempty Cargo workspace members: two Rust applications and 17 domain/transport
crates. CLI, MCP, and axum share a version-aware dispatcher. Browser code is bundled
Three.js/TypeScript; it is static content served by Rust. No Node/Python backend,
cloud account, or CDN is required at runtime.

## B. Run locally

Prerequisites: Rust 1.99.0 (pinned; older MSRV not revalidated), C compiler (bundled SQLite), and a browser
with WebGL. Linux x86_64 is the tested build environment. Dependencies are vendored.

```sh
cargo test --workspace --offline
cargo run -p splendor-operations --example enclosure --offline
cargo run -p splendor-server --offline
# Open http://127.0.0.1:3210/
```

The recipe creates `mechanical_enclosure` once; run it in a fresh data directory
for subsequent builds (`SPLENDOR_DATA_DIR=/path/to/new-directory`). Default storage
is `.splendor/`. The default listener is 127.0.0.1:3210. Binding remotely requires
both `SPLENDOR_BIND` and `SPLENDOR_ALLOW_REMOTE=1`; add an exact permitted host with
`SPLENDOR_ALLOWED_HOST`. Remote exposure is for explicit development only.

```sh
cargo run -p splendor-cli -- call system.capabilities '{}'
cargo run -p splendor-cli -- call scene.inspect '{"scene_id":"mechanical_enclosure"}'
cargo run -p splendor-cli -- mcp
```

MCP uses official `rmcp` stdio. Stdout is protocol-only; startup diagnostics go to
stderr. Discover tools with `tools/list`. Flat arguments are advertised with domain
schemas; canonical operation envelopes are also accepted. Every scene edit requires
`expected_scene_version`; use a stable `request_id` and `operation_id` for retries.
Do not reuse one request ID with different arguments. Read caches are request-scoped.

Rebuild frontend only when changing its source:

```sh
cd viewer
npm ci
npm run build
```

The tracked `viewer/bundle/` assets permit browser operation without npm or internet.
Regenerate a review bundle after revising a scene; old assets remain version-pinned.

## C. Geometry boundary

Mesh primitives, CSG, inspection, transforms and material assignment work headlessly.
The example has a 100 × 70 × 30 mm hollow base, 3 mm bottom/walls, four drilled
mounting bosses, and separate 3 mm removable lid. Mesh manifoldness is tested.
A new **EXPERIMENTAL Truck B-Rep adapter** stores actual vertices, edge curves,
oriented trim wires, parametric faces, shells and solids. It is not the older
analytic CSG recipe. Explicit B-Rep tools and backend dispatch coexist with
Manifold. The headless B-Rep enclosure survives reload and independently imports
into OCCT as one valid 47568 mm³ solid. Display meshes remain lossy derivatives.
A bounded feature DAG rebuilds supported geometric dependencies and reuses
unrelated cached results. Exact mass/inertia, complete geometric QA, pcurves,
robust tangent/coplanar cases, cross-edit topology naming, fillets, general sweeps
and native STEP import remain unsupported/unqualified. See
[engineering report](BREP_ENGINEERING.md), [evaluation](BREP_KERNEL_EVALUATION.md)
and ADR-0005. Implicit SDF remains unexposed experimentally.

## D. State, storage, and concurrency

SQLite WAL stores immutable versions, branch heads, operation records, snapshots,
annotations and jobs. Geometry payloads use SHA-256 addressed files, atomic rename,
and integrity checking on reload. JSON float round-trip parsing is enabled so
valid geometry hashes survive serialization. Scene edit/version/log/idempotency
publication is transactional. A shared-engine mutex serializes mutation dispatch.

The library has three-way entity merge, branch and lock primitives. These are not
a completed multi-agent merge/replay service. Multiple independent Engine instances
must not be treated as a complete cross-process idempotency implementation. Initial
scene creation and non-scene metadata writes are not yet transactionally coupled
to their idempotency response. Backup exists but online blob/database consistency,
crash/fsync durability, garbage collection, and automatic recovery need more work.

## E. QA and jobs

Six QA statuses are serialized. Edge incidence, boundary count, signed volume,
degeneracy, bounding extents and pair overlap are checked. AABB support heuristics
are not exact contact proofs. Local wall thickness/process printability is explicitly
NOT_RUN. A rendering or PASS on a bounding extent is not manufacturing certification.
Repair proposals exist; candidate tournament and bounded automatic repair execution
are not implemented.

Jobs have queued/running/success/failure/cancel-requested/cancelled/timed-out states.
A timed-out worker keeps its semaphore permit until CPU execution actually exits.
Cancellation is cooperative, not process isolation or a hard memory limit.
`qa.submit` exposes QA jobs; mesh preparation and most modeling/export operations
are still synchronous. Crash recovery of running jobs and queue admission budgets
are incomplete.

## F. Exports and review

Supported writers: GLB 2.0, binary STL, OBJ; experimental mesh-based STEP, IGES,
3MF, ASCII FBX, and USDA exchange profiles (see ADR-0004). GLB preserves entity IDs, hierarchy,
PBR factors, and uses a basis node converting canonical mm/+Z into meters/+Y.
The viewer transforms back into canonical review units before picking coordinates.
All formats lose procedural CAD history; STL loses parts/materials/standard units.
STEP uses faceted solids, IGES uses triangle wireframe curves, 3MF uses core meshes,
and FBX/USDA use flattened meshes. Exact analytic CAD, binary FBX/USDC, and USDZ
remain unsupported. Verification checks hashes and basic format structure;
it is not an independent comprehensive glTF validator or proof of equivalence.

Bundles include GLB, SHA-256 manifest, QA JSON and deterministic SVG contact sheet.
The viewer implements orbit/pan/zoom, perspective/orthographic cameras, part selection, hide/isolate/show, wireframe,
bounds, grid/axes, Z clipping, diagnostics, straight-line two-point measurements,
and annotation submission. Saved annotations are reloaded for the exact asset/version
and shown as world-space markers and text entries. Non-mm manifests use their declared
length unit for coordinates and measurements. Browser writes use a session header and same-origin checks. Missing:
durable checklist sign-off, arbitrary clipping planes, release approval locks,
and visual before/after overlays. Viewer interactions remain browser-unverified.

## G. Security and limits

Default loopback binding, Host allowlist, write-session checks, exact browser-origin
authority check, CSP, bounded HTTP JSON bodies, confined artifact paths, symlink
checks, primitive segment caps and post-build polygon budgets are implemented.
Procedural script execution is disabled. Static viewer bundles do not use CDNs.
This remains experimental: pre-allocation memory enforcement, filesystem race
resistance, rate limiting, strict input-schema runtime validation for all tools,
and complete lock ownership/lease enforcement need hardening.

## H. Executed validation

See [2026-12-09 acceptance report](ACCEPTANCE.md) for current commands and results.
Rust 1.99.0 workspace build/check/tests, formatting, strict all-target Clippy, four
viewer unit tests, TypeScript and deterministic bundle build pass locally.
Chromium smoke now runs on both the enclosure and the 25-part car, including
camera/selection/visibility controls and forbidden writes. This is not complete
measurement, annotation persistence, or browser security coverage.

Independent car readers recover 25 parts / 7124 triangles from STEP (OpenCascade
WASM), GLB, FBX and OBJ (Three.js), and USDA (OpenUSD). STL has 7124 triangles;
3MF ZIP/XML contains 25 objects / 7124 triangles. IGES is only 7124 closed triangle
outlines, structurally checked; it is not a surface/solid export.

## I. Reproducibility caveats

The environment cannot reach the Rust registry or official toolchain distribution.
The vendored sources were bootstrapped from GitHub snapshots with standalone
manifests; their snapshot versions are not a claim of crates.io release identity.
The source tree is tracked for this environment; see VENDOR_NOTES.md. This is not
a release-grade dependency audit. Proper source revision/registry provenance and
license review are still required before distribution. GitHub CI is required before accepting changes; see the acceptance report for
the latest observed run.

## J. Remaining acceptance work

This is a runnable experimental vertical slice, **not completion of the full requested
platform**. Priority next work: qualify B-Rep robustness, native import and geometric QA; strict end-to-end schema
validation; atomic non-scene idempotency; scoped locks and replay/merge APIs; bounded
repair execution; job isolation/admission control; comprehensive GLB validation;
full browser acceptance of measurements/orthographic/annotation rendering. The 105-item matrix deliberately leaves incomplete features unverified.

## K. Genuine B-Rep integration

See [BREP_ENGINEERING.md](BREP_ENGINEERING.md) for the exact tool catalog, schema,
provenance, partial naming strategy, reconstruction semantics, measured benchmark
baseline, independent STEP acceptance, and remaining limitations. `brep_enclosure`
is an additional example, not a replacement for the existing mesh enclosure/car.

## L. Topology identity and semantic selection

Phase 2B adds typed resource/hash/backend/schema-scoped topology references,
deterministic semantic descriptors/selectors, explicit unique-match rejection,
and read-only topology.resolve/topology.lineage MCP tools. Same-resource identity
survives reload and placement; changed geometry never receives guessed identity.
A topology_guard feature fails stale dependencies before candidate publication,
without changing existing feature signatures or the 128-node limit. No payload
migration or mutable ID registry is needed. See [TOPOLOGY_IDENTITY.md](TOPOLOGY_IDENTITY.md)
for exact supported predicates, errors, benchmarks and unsafe/unsupported checks.
