# Implementation checkpoint — 2026-12-21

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
cargo run -p splendor-cli -- storage verify
cargo run -p splendor-cli -- mcp
```

MCP uses official `rmcp` stdio. Stdout is protocol-only; startup diagnostics go to
stderr. Discover tools with `tools/list`. Flat arguments are advertised with domain
schemas; canonical operation envelopes are also accepted (see
[AI_PROTOCOL.md](AI_PROTOCOL.md#implemented-envelope-version-10)). Arguments are validated
strictly; unknown or wrongly typed fields are rejected. Every scene edit requires
`expected_scene_version`; retry with the same `request_id` to apply an edit once, and do
not reuse one request ID with different arguments.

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
`geometry.loft` skins rings of points into a closed mesh solid, smoothed with a
centripetal Catmull-Rom spline except at marked sharp points and sections, with end caps
on open lofts. A loft's feature history records the SHA-256 and size of its rings; the
operation log keeps the full request.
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
annotations, jobs and idempotency records. `user_version` records the schema version (1):
unversioned stores are adopted and newer ones refused. Geometry payloads are SHA-256
addressed files, written through a synced temporary file, rename and directory sync, and
verified whenever read from disk; a damaged blob is replaced by the next identical write.
JSON float round-trip parsing keeps hashes stable. Commits use `synchronous=FULL`.

Every write computes its result without a lock, then applies it in one immediate
transaction together with its idempotency record, rechecking the version precondition, so
retries and concurrent processes neither apply a request twice nor half-apply it. Reads use
a separate read-only connection and record nothing. A write that cannot obtain SQLite's
write lock within 10 s returns retryable `LOCK_CONFLICT`. Tessellation, QA, export and
similar heavy tools share a compute limiter (CPU count, at least 2) instead of a global
mutex. Long-lived processes keep verified geometry in memory, keyed by content hash
(64 MiB of blob bytes, least recently used evicted), so damage to an already loaded blob
is seen by `storage verify` or after a restart.

`splendor-cli storage verify | gc [--apply] [--min-age-seconds N] | backup DIR | restore
BACKUP TARGET` checks integrity, removes unreferenced files (dry run unless `--apply`;
files newer than one hour are kept), and makes and restores online, verified backups.

The library has three-way entity merge, branch and lock primitives, but they have no tool
surface or lock enforcement. SQLite WAL requires a local filesystem.

## E. QA and jobs

Six QA statuses are serialized. Edge incidence, boundary count, signed volume,
degeneracy, bounding extents and pair overlap are checked. Open or non-manifold meshes get
INCONCLUSIVE orientation and overlap results rather than PASS. AABB support heuristics
are not exact contact proofs. Local wall thickness/process printability is explicitly
NOT_RUN. A rendering or PASS on a bounding extent is not manufacturing certification.
Repair proposals exist; candidate tournament and bounded automatic repair execution
are not implemented.

Jobs have queued/running/success/failure/cancel-requested/cancelled/timed-out states.
`qa.submit` refuses new work with `RESOURCE_LIMIT_EXCEEDED` once a process has 68
unfinished jobs (4 running, 64 queued). `timeout_ms` (at most 60 s) bounds queue wait and
execution separately; a timed-out worker keeps its slot until its thread actually returns.
The owning process refreshes each unfinished job every 2 s; one not refreshed for 60 s
is reported FAILED with stage `abandoned` when next read. Finished states are never
overwritten; cancelling a job owned by another process takes effect at its next heartbeat. CLI `call` and MCP
stdio finish submitted jobs before exiting. Cancellation is cooperative, not process
isolation or a hard memory limit. Only QA runs as a job; mesh preparation and most
modeling and export operations are synchronous.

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
authority check, CSP, 1 MiB request limit on every transport (MCP stdio also drops a line
over about 4 MiB without buffering it, answering JSON-RPC `-32600` if it can read the
request ID), strict runtime validation
of envelopes and tool arguments, input magnitudes up to 1e9 scene units with a reload
check before geometry is committed, scene-document and artifact size limits, confined
artifact paths, symlink checks, primitive segment caps, a pre-meshing triangle budget for
B-Rep faces and post-build polygon budgets are implemented. Procedural script execution is
disabled. Static viewer bundles do not use CDNs. This remains experimental: pre-allocation
enforcement for mesh-kernel results, filesystem race
resistance, rate limiting and complete lock ownership/lease enforcement need hardening.

## H. Executed validation

See [2026-12-09 acceptance report](ACCEPTANCE.md) for the commands. The fix milestone's
results, including test counts and benchmarks, are in the
[engineering audit](audits/MASTER_ENGINEERING_AUDIT.md#7-fix-milestone-results).
Rust 1.99.0 workspace check/tests, formatting, strict all-target Clippy and the car,
B-Rep and Supra acceptance steps pass locally, as do the viewer's four unit tests,
TypeScript check and bundle build, whose output matches the committed bundle.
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
platform**. Priority next work: qualify B-Rep robustness, native import and geometric QA; scoped locks and
replay/merge APIs; bounded repair execution; job isolation; comprehensive GLB validation;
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
