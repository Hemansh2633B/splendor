# Master engineering audit — Milestone Zero

Date: 2026-12-21. Audited commit: `5bf76f4bde3dbed6239c7facb1220b81a62bfa60` (`main`).
Updated: 2026-12-21 with the fix statuses (§4) and the fix milestone's results (§7).

§§1–3 describe the audited commit, *before* the engineering work that followed. The fix
status of each finding is in [the defect register](#4-defect-register). Behaviour after
those changes is described by `docs/IMPLEMENTATION.md`.

## 1. Test baseline

| Gate | Result |
|---|---|
| `python3 scripts/check-vendor.py` | PASS — 177 vendored packages, checksums and tracked sources |
| `cargo build --workspace --offline` | PASS (95 s cold, debug) |
| `cargo test --workspace --offline` | PASS — 37 passed, 0 failed, 0 ignored |
| `npm ci && npm test && npm run typecheck && npm run build` | PASS — 4/4 viewer tests; `viewer/bundle` byte-identical |
| `cargo fmt --all -- --check` (run later, rustfmt 1.99.0) | PASS |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` (run later, 1.99.0) | PASS |
| Car, B-Rep and Supra acceptance with OCCT and OpenUSD validators (run later) | PASS — 17/17 steps |

Cargo 1.100.1 prints 21 manifest warnings (unused workspace dependencies and `package`
fields, missing `[lints]` tables, unused dependencies). The pinned 1.99.0 prints none.

**Toolchain caveat.** The audit environment could not reach `static.rust-lang.org`, so both
toolchains are third-party repackagings: the first build and test run used rustc/cargo
**1.100.1** from the PyPI packages `rustc-bin*` (SHA-256 checked against PyPI), and the
later gates used **1.99.0**, the pinned version, from the npm packages `@toolchain-bin/*`
(SHA-512 checked against the registry). Both report the official tags' commit hashes
(`20ddd017…`, `b940084d…`). Neither check shows the binaries are unmodified. CI on the
official toolchain remains authoritative.

Hardware: Debian 12 x86_64 container, 2 vCPU, 3.8 GiB RAM.

## 2. Workspace inventory

| Crate | Responsibility | Internal dependencies | Tests (count) | Main limitations |
|---|---|---|---:|---|
| `splendor-core` | IDs, units, transforms, bounds, error codes, hashing | — | 2 | No magnitude limits on dimensional values |
| `splendor-security` | Resource limits, identifier/path confinement, viewer session policy | core | 2 | Budgets checked after allocation |
| `splendor-kernel` | `GeometryKernel` trait, primitive/feature/mesh types | core | 0 | `MeshData` indexing assumes valid input |
| `splendor-kernel-mesh` | Manifold mesh primitives, booleans, topology analysis | core, kernel | 1 | Output budget post-allocation |
| `splendor-kernel-brep` | Truck boundary solids, topology references, feature DAG, legacy analytic recipe | core, kernel, kernel-mesh | 13 | Transverse booleans only; no fillet; legacy `AnalyticBrepKernel` unused by any tool |
| `splendor-kernel-sdf` | Implicit fields and level-set meshing | core, kernel, kernel-mesh | 1 | Not exposed through any tool |
| `splendor-scene` | Scene document, hierarchy, diff, 3-way merge, locks | core, kernel | 1 | Merge/locks have no tool surface and no enforcement |
| `splendor-spatial` | Semantic query, placement verbs, clearance/contact | core, kernel, kernel-mesh, scene | 0 | Only `compute_clearance` is used (by QA) |
| `splendor-qa` | Mesh checks, overlap, support heuristic, repair proposals | core, kernel, kernel-mesh, scene, spatial | 0 | Repair proposals unexposed |
| `splendor-render` | SVG diagnostic views and contact sheets | core, kernel, scene | 0 | — |
| `splendor-export` | GLB/STL/OBJ/STEP/IGES/3MF/FBX/USDA writers and verifiers | core, kernel, scene | 6 | Structural self-verification only |
| `splendor-storage` | SQLite metadata, geometry blobs, exports, bundles | core, security, scene, kernel, export, qa | 0 | No direct tests; see §4 |
| `splendor-jobs` | Tokio job scheduler | core, security, storage | 1 | See §4 |
| `splendor-protocol` | Request/response envelopes, argument normalisation | core | 0 | No schema validation |
| `splendor-operations` | Dispatcher for all 38 tools; tool schemas | nearly all | 6 | One 1,184-line module; global mutex |
| `splendor-mcp` | MCP stdio server | operations, protocol | (via cli) | No progress/cancellation; static tool list |
| `splendor-api` | Loopback HTTP + bundled viewer | operations, security | 1 | — |
| `splendor-cli` | `call`, `mcp`, `mcp-config` | mcp, api, operations, security | 3 | One-shot process cannot run async jobs |
| `splendor-server` | Viewer server | api, operations, security | 0 | — |

Declared but unused internal dependencies: `splendor-cli`→`splendor-api`,
`splendor-security`, `splendor-scene` (dev); `splendor-mcp`→`splendor-protocol`;
`splendor-operations`→`splendor-spatial`; `splendor-render`→`splendor-scene`;
`splendor-scene`→`splendor-kernel`; `splendor-server`→`splendor-mcp`. Some external and
`[workspace.dependencies]` entries are unused too.

## 3. Tool inventory

All 38 MCP tool names are implemented by `Engine::execute`. CLI `call` and HTTP
`POST /api/v1/tools/{name}` pass any name to the same dispatcher. None of the tool names
is listed by `system.capabilities`. Test column: **T** exercised by `cargo test`; **E**
exercised only by CI acceptance examples.

| Tools | Tests |
|---|---|
| `scene.create`, `scene.snapshot`, `scene.bounds`, `scene.diff` | T |
| `scene.inspect`, `scene.list`, `system.capabilities` | E |
| `geometry.primitive.create`, `.transform`, `.boolean`, `.inspect`, `material.assign`, `qa.run` | T |
| `geometry.brep.primitive.create`, `.boolean`, `.inspect`, `.validate`, `.feature.rebuild`, `.face.inspect`, `.topology.{query,resolve,lineage}` | T |
| `geometry.brep.extrude`, `.revolve`, `.mass_properties`, `.edge.inspect`, `.tessellate`, `.export.step` | E |
| `export.create`, `export.verify` | T |
| `viewer.bundle.create`, `viewer.annotation.{create,list}` | T |
| `viewer.bundle.list` | E |
| `qa.submit`, `jobs.list`, `jobs.get`, `jobs.cancel` | E |

Schema consistency:

- Advertised schemas set `additionalProperties: true` and are **never used at runtime**.
- `operation_id`, `agent_id`, `seed`, `timeout_ms` and `tags` are accepted but not advertised.
- The committed `schemas/tool-request.schema.json` requires `protocol_version` and a
  top-level `parameters`; the runtime rejects `protocol_version` and requires
  `operation.tool_name` (D-07).
- `docs/AI_PROTOCOL.md` lists many target tools that do not exist (it says it is a target).

## 4. Defect register

Severity: **S1** data loss/corruption or safety, **S2** wrong results or broken contract,
**S3** robustness/quality. Evidence: **Repro** reproduced against the built CLI before
fixing; **Test** the regression test was run against the audited commit and failed for the
stated reason; **Review** found by reading the code. Test names in the Status column are
in `crates/splendor-operations/tests/regressions.rs` unless a file is named.

| ID | Sev | Evidence | Finding (audited commit) | Status |
|---|---|---|---|---|
| D-01 | S1 | Repro, Test | `geometry.primitive.create` accepts a sphere of radius `1.7e308` and commits geometry whose overflowed floats serialise as `null`. The blob cannot be reloaded, so QA, export and bundle creation fail for the whole scene, permanently (no delete tool). | FIXED (`d01_*`): coordinates and lengths are limited to 1e9, and nothing that cannot be read back is committed. |
| D-02 | S2 | Repro, Test | Retrying a flat call with the same `request_id` returns `IDEMPOTENCY_KEY_REUSED`, because the auto-generated `operation_id` is part of the payload hash. | FIXED (`d02_*`) |
| D-03 | S1 | Repro, Test | Wrong-typed envelope fields are silently ignored: `"dry_run":"true"` performs a real mutation; `"branch_id":7` writes to `main`. | FIXED (`d03_*`) |
| D-04 | S2 | Repro, Test | Concurrent CLI/MCP processes writing *different* scenes fail with `STORAGE_ERROR: database is locked` (4 of 48 writes): deferred transactions cannot upgrade after a concurrent commit. | FIXED (`d04_*`; §7) |
| D-05 | S2 | Repro | `qa.submit` from a one-shot process leaves the job `QUEUED` forever. No restart recovery exists for `QUEUED`/`RUNNING` jobs. | FIXED: CLI and MCP finish their jobs before exiting; a job without a heartbeat for 60 s is `FAILED` (`apps/splendor-cli/tests/mcp_stdio.rs`, `d10_abandoned_*`). |
| D-06 | S3 | Repro, Test | Dry-run `export.create`/`viewer.bundle.create`/`qa.submit` answer "Tool is not implemented"; unknown tools answer `BRANCH_NOT_FOUND`. | FIXED (`d06_*`) |
| D-07 | S3 | Repro, Test | The published request schema is rejected by the runtime. | FIXED (`d07_*`). No JSON Schema validator is vendored: the test sends every published field to the runtime. |
| D-08 | S2 | Review, Test | `Engine::gate` serialises every tool call, including reads, exports, tessellation and QA. | FIXED (`d08_*`; §7) |
| D-09 | S2 | Review | Idempotency is checked before, not inside, the commit transaction: a concurrent retry from another process gets `SCENE_VERSION_CONFLICT` instead of the original response (flat calls hit D-02 first); non-scene writes (`scene.create`, exports, jobs, annotations) are not atomic with their idempotency record. | FIXED (`d09_*`; §7) |
| D-10 | S2 | Review, Test | Job cancel and completion are unsynchronised read-modify-writes (terminal state can be overwritten or stuck in `CANCEL_REQUESTED`). Cancel from another process only edits the row; the work continues and overwrites it. Queue is unbounded; cancel flags are never freed; queue wait is not timed out. Also: `jobs.list` ignores its `scene_id` filter, and `jobs.cancel` with `dry_run` cancels. | FIXED (`d10_*`, `crates/splendor-jobs/tests/lifecycle.rs`). A job already computing is not interrupted; its result is discarded. |
| D-11 | S3 | Review | A panic while holding the engine or store mutex poisons it and every later call fails. No reachable panic was found by a small fuzz run. | FIXED (`d11_*`) |
| D-12 | S2 | Review, Test | Blob/artifact writes never `fsync`; temp files leak on error; a corrupt existing blob is never rewritten; no integrity scan, GC, restore, or backup verification. | FIXED (`d12_*`, `crates/splendor-storage/tests/integrity.rs`, `apps/splendor-cli/tests/storage_cli.rs`) |
| D-13 | S2 | Review, Test | The operation log records the Manifold backend for B-Rep mutations and `duration_ms: 0`. | FIXED (`d13_*`). `duration_ms` covers computing the change, not the commit. |
| D-14 | S2 | Review, Test | Unknown or misspelled arguments are silently ignored (e.g. a mistyped `tolerance_mm` falls back to the default). | FIXED (`d14_*`, `crates/splendor-mcp/tests/catalog.rs`) |
| D-15 | S3 | Repro, Test | Resource budgets are enforced after geometry is built; no scene-size or request-size budget. A large curved B-Rep solid aborts the process out of memory (e.g. a radius-9000 cylinder at the default tolerance). | FIXED (`d15_*`, `splendor-storage` unit test): request (1 MiB), scene-document (32 MiB) and job-queue budgets; B-Rep face grids are sized before Truck meshes them, and welding no longer compares discarded normals and UVs. Mesh-kernel results are still checked after building. |
| D-16 | S3 | Review | `Engine::parts` loads and verifies each geometry blob twice; `viewer.bundle.create` calls it twice (4 loads per entity). QA rebuilds Manifold solids for every overlap pair. | FIXED (`d16_*`; §7) |
| D-17 | S3 | Review, Test | A mesh boolean on a parented entity applies the parent transform twice. No current tool can reparent, so it is latent. | FIXED (`d17_*`) |
| D-18 | S3 | Review, Test | Review manifests label B-Rep parts as `mesh`. | FIXED (`d18_*`) |
| D-19 | S3 | Review, Test | `material.assign` silently redefines a material shared by other entities; `emissive`, `alpha_mode` and `density_kg_m3` are unvalidated. Also: `viewer.annotation.create` silently overwrites an annotation with the same ID. | FIXED (`d19_*`). Redefining a shared material is still allowed, now with a warning naming the other users. |
| D-20 | S3 | Review, Test | Corrupt timestamps are replaced with "now" and corrupt operation parameters with `null`. | FIXED (`crates/splendor-storage/tests/integrity.rs`, `d20_*`) |
| D-21 | S2 | Review, Test | Every call that is not a dry run, reads included, stores an idempotency record: reads write to the database, and a later write reusing a read's `request_id` is refused. | FIXED (`d21_*`) |
| D-22 | S2 | Review, Test | A rotated B-Rep entity fails boolean and STEP export: composing transforms through a matrix yields scales such as 0.9999999999999999 (228 of 597 probed rotations), which an exact unit-scale check rejects. | FIXED (`d22_*`) |
| D-23 | S2 | Review, Test | QA reports `PASS` for orientation and overlap checks it cannot perform on open sheets. | FIXED (`d23_*`): `INCONCLUSIVE`. |
| D-24 | S3 | Review, Test | A missing scene is reported as `BRANCH_NOT_FOUND`. | FIXED (`d24_*`): `SCENE_NOT_FOUND`. |
| D-25 | S2 | Review, Test | `scene.diff` omits visibility changes, such as the operand a boolean hides. The unexposed 3-way merge also drops visibility and material edits. | FIXED (`d25_*`, `splendor-scene` merge test) |
| D-26 | S3 | Review, Test | A reused `operation_id` fails with `STORAGE_ERROR: UNIQUE constraint failed`. | FIXED (`d26_*`): `INVALID_ARGUMENT`. |
| D-27 | S2 | Review, Test | The `operation_id` guard of `geometry.brep.topology.lineage` never runs for flat (CLI and MCP) calls: the envelope parser consumes the argument. | FIXED (`d27_*`): now `expected_operation_id`. |
| D-28 | S3 | Review, Test | The database has no schema version, so an incompatible newer database would be opened silently. | FIXED (`crates/splendor-storage/tests/integrity.rs`, `d28_*`) |
| D-29 | S2 | Repro, Test | `geometry.brep.primitive.create` refuses larger spheres and tori (e.g. a radius-100 sphere, a 100/30 torus; spheres of radius 50 and less mesh): "Truck could not tessellate every trimmed face". | FIXED (`d29_*`): meshes with Truck's robust parameter search and drops the zero-area triangles left at poles. |
| D-30 | S2 | Repro, Test | Surfaces of revolution (spheres and tori in particular) are meshed more coarsely than the requested chord tolerance once their radius passes about 16 mm: `RevolutedCurve::parameter_division` in the vendored Truck (and upstream) takes the square root of the radius where it needs the radius. At the default 0.05 mm a sphere deviates 0.23 mm at radius 400 and 1.1 mm at radius 10 000. | FIXED (`d30_*`): patched in the vendored crate, now `truck-geometry` 0.5.0+splendor.1. Deviation is 0.04–0.07 mm at radii 16–2000. Triangle counts rise (sphere of radius 400: 34 000 → 144 000), and spheres of radius 5 000 now exceed the triangle budget; 4 000 fits. |

Library features with no tool surface (not defects, but not usable by agents): branches,
locks, merge, compact serialisation, semantic query, placement verbs, clearance/contact,
repair proposals, mesh repair/simplify, snapshot and operation listing, backup.

## 5. Risk classes

1. **Persisted-state corruption** (D-01, D-12) — highest: unrecoverable through tools.
2. **Silent misexecution** (D-03, D-14) — an agent's intent is reinterpreted without error.
3. **Multi-agent correctness** (D-02, D-04, D-08, D-09) — retries and parallel agents break.
4. **Job honesty** (D-05, D-10) — states that are false or never terminate.
5. **Operability** (D-06, D-07, D-15, D-16, D-20).

## 6. Implementation sequence

1. Persisted-state safety: finite/round-trip guard before any commit, dimension bounds (D-01).
2. Strict, typed, runtime-enforced tool schemas as the single source for MCP, HTTP, CLI and
   discovery (D-03, D-06, D-07, D-14, part of D-15).
3. Transaction model: immediate write transactions, in-transaction idempotency and head
   checks, no global lock (D-02, D-04, D-08, D-09, D-11, D-13).
4. Job lifecycle: transactional state machine, leases/recovery, bounded queue, honest
   cancellation (D-05, D-10).
5. Storage durability, integrity check, GC, backup/restore (D-12, D-20).
6. Geometry cache and repeated-load removal with benchmarks (D-16).
7. Parametric CAD, kernel work and later milestones, only after the above pass.

Steps 1–6 are done; for D-15, mesh-kernel results are still checked only after building.
From step 7, only the B-Rep meshing fixes (D-29, D-30) and the `geometry.loft` tool have
been done.

## 7. Fix milestone results

### Verification

Run in a network-isolated chroot on the §1 hardware with toolchain 1.99.0, using the CI
commands:

| Gate | Result |
|---|---|
| `python3 scripts/check-vendor.py` | PASS |
| `cargo fmt --all -- --check` | PASS |
| `cargo check --workspace --offline` | PASS |
| `cargo test --workspace --offline` | PASS — 93 passed, 0 failed, 0 ignored |
| `cargo clippy --workspace --all-targets --all-features --offline -- -D warnings` | PASS |
| Car, B-Rep and Supra acceptance, 18 steps | PASS |
| `npm test && npm run typecheck && npm run build` in `viewer/` | PASS — 4/4; committed `viewer/bundle` matches |

Differences from CI: OCCT loaded against a stub `libGL.so.1`, and Chromium used the
libraries bundled in `@sparticuz/chromium`.

One of the new tests (`the_queue_is_bounded_and_queued_jobs_time_out`) failed once during
this milestone: it assumed jobs start in submission order. Delaying the first job's task
reproduced the failure; the test now waits until that job holds the only worker slot.

### Several processes on one data directory (D-04, D-09)

With debug-build CLI processes, three identical runs: eight processes each writing six
times to their own scene all succeeded (48/48; before the fix 4 of 48 failed), and eight
concurrent retries of one `request_id` all returned the same response, with the write
applied once. `storage verify` passed afterwards.

### Throughput and latency

`cargo run --release -p splendor-operations --example concurrency_bench --offline`, 2 vCPU,
median and range of 5 runs, alternating between the builds. Every sphere has a distinct
radius, so every write stores a new blob.

| Measure | Audited commit | Fixed | Fixed, without fsync |
|---|---|---|---|
| Mutations/s, 4 threads on separate scenes | 624 (599–670) | 837 (753–935) | 893 (726–997) |
| GLB exports/s, 4 threads | 7.7 (7.4–8.3) | 39.5 (36.3–41.8) | 40.2 (37.7–41.6) |
| `qa.run` on 24 overlapping spheres, s | 0.19 (0.17–0.20) | 0.13 (0.12–0.16) | 0.14 (0.14–0.15) |
| Reads of another scene completed during it | 1 | 47 (46–59) | 55 (52–56) |
| Median latency of those reads, ms | 165 (145–175) | 0.11 (0.07–0.13) | 0.09 (0.08–0.13) |

"Without fsync" is the fixed code with `synchronous=NORMAL` and no blob or directory
`fsync`. Durability costs about 6% of median write throughput on this virtual disk, within
the run-to-run spread; a disk with slower flushes would pay more.

One earlier run of the same benchmark used identical spheres, so every write reused one
stored blob. There, median mutations/s fell from 751 to 643 (about 14%), probably because a
reused blob is now read and hash-verified before reuse (D-12); this was not profiled.

### Geometry loading (D-16)

Each operation now loads a geometry once, QA builds each Manifold solid at most once, and
verified geometry stays in a 64 MiB least-recently-used cache. One release process, six
non-overlapping spheres (three with 512 segments, three with 64), calls in table order,
range of 3 runs in ms:

| Call | Audited commit | Fixed, cache disabled | Fixed |
|---|---|---|---|
| First `qa.run` | 660–758 | 343–426 | 372–412 |
| Second `qa.run` | 598–738 | 343–414 | 69–78 |
| GLB `export.create` | 791–862 | 505–569 | 218–263 |
| `viewer.bundle.create` | 2014–2087 | 1070–1129 | 762–879 |

Trade-off: a cache hit reads only the database record. A blob damaged or deleted after a
long-running server first loaded it goes unnoticed until a restart or
`splendor-cli storage verify`. One-shot CLI calls start with an empty cache.

### Behaviour changes callers may notice

- Unknown arguments and wrong-typed or unknown envelope fields are refused. This includes
  `transform` on `geometry.primitive.create`, which was silently ignored; use
  `geometry.transform`.
- New error codes `STORAGE_CORRUPTION`, `INVALID_GEOMETRY` and `EXPORT_VALIDATION_FAILED`.
  A missing scene is `SCENE_NOT_FOUND`; a store locked for more than 10 s is a retryable
  `LOCK_CONFLICT`.
- `geometry.brep.topology.lineage` takes `expected_operation_id` instead of `operation_id`.
- B-Rep meshing and Booleans that would exceed 1 million triangles are refused with
  `RESOURCE_LIMIT_EXCEEDED`. At 0.05 mm that is, for example, a sphere of radius 5 m or a
  cylinder of radius 9 m; just under the limit, meshing takes about 11 s and 1.9 GB.
- Revolved B-Rep surfaces larger than about 16 mm have more triangles than before (D-30).
- New tool `geometry.loft`: a mesh lofted through cross-section rings.
- Reads store nothing, so a read's `request_id` can be reused.
- Requests over 1 MiB and scene documents over 32 MiB are refused. MCP stdio drops a line
  over about 4 MiB unread and answers JSON-RPC `-32600`.
- `viewer.annotation.create` refuses an existing annotation ID, and redefining a shared
  material returns a warning.
- QA reports `INCONCLUSIVE`, not `PASS`, for checks it cannot perform on open sheets.
- CLI `call` and the MCP server finish submitted jobs before exiting.
- New `splendor-cli storage backup|restore|verify|gc` commands. Tables are unchanged;
  `PRAGMA user_version` is now 1 and newer versions are refused. Older builds do not check it.

### Still open

- At the default tolerance, very small curved B-Rep solids (a 1 mm sphere or cylinder, a
  torus of radii 2 and 0.5 mm) mesh with open edges, as on the audited commit. `qa.run`
  fails them on `mesh.watertight`.
- Truck refused every Boolean tried between a sphere or torus and a box, as on the audited
  commit; it returns `GEOMETRY_KERNEL_FAILURE` without a mesh fallback.
- Mesh-kernel triangle and vertex budgets are checked after building (bounded by the inputs).
- A job that is already computing cannot be interrupted. Cancel and timeout discard its
  result, and it keeps its worker slot until it finishes.
- Scoped agent locks are not enforced, and the library features listed in §4 still have no
  tool surface.
- The declared but unused dependencies of §2 remain.
