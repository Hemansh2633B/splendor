# Build reliability and car acceptance — 2026-12-09

## Scope and honest status

EXPERIMENTAL. This fixes reproducible Linux build failures and tests the shipped
vertical slice, not all 105 specified product capabilities. See FEATURE_STATUS.md
for NOT_STARTED and partial features. Native Windows/macOS and Rust 1.89 have not
been validated; this vendor snapshot explicitly supports Linux only. Use Linux
or WSL2 Ubuntu for the current snapshot. Report your OS, `rustc -Vv`, and the first
compiler error if your machine still fails; do not infer cross-platform support
from a successful Linux CI run.

## Defects fixed

- Formatting failures previously prevented CI from even attempting compilation.
  Formatted the workspace, pinned Rust 1.99.0 and made Rust gates independent.
- Clean compilation exposed missing rustversion/thiserror build-script sources.
  Restored them under `build_support`, with paths and checksums updated, so source
  snapshot exclusions cannot silently omit them. Stale incremental caches had
  concealed the defect.
- Fixed a tracked-source archive failure: glam’s upstream ignore rule omitted its
  Cargo checksum. Force-tracked the checksum and added `scripts/check-vendor.py`
  to audit every vendor checksum, source hash and Git inclusion in CI.
- Fixed strict Clippy findings without disabling workspace warnings.
- Independent STEP import exposed boundary-only FACE records: syntactically valid
  but zero recovered geometry. Added explicit supporting planes / FACE_SURFACE;
  OpenCascade now recovers all car triangles. Added regression assertions.
- Added a car integration regression and CI acceptance job with independent
  OpenCascade/Three.js importers and actual Chromium interaction, plus downloadable
  export/screenshot artifacts. Browser wrong-origin check now uses the test URL.

## Executed local gates

Linux x86_64, Rust 1.99.0, new `target/verified199` compilation target:

```sh
cargo fmt --all -- --check
cargo check --workspace --offline
cargo build --workspace --offline
cargo test --workspace --offline
cargo clippy --workspace --all-targets --all-features --offline -- -D warnings
npm --prefix viewer ci
npm --prefix viewer test
npm --prefix viewer run typecheck
npm --prefix viewer run build
```

`git archive` source compilation also passes after restoring the omitted checksum.
All pass locally (19 Rust tests and 4 viewer tests). Nonfatal Cargo manifest
unused-dependency warnings remain. Sandbox-only setup: toolchain installed under
`/tmp/rust199`; `RUSTFLAGS='-C link-arg=-fuse-ld=bfd'` selects the available linker.
This override is not required by the application and is not committed globally.
Chromium's bundled AL2023 NSS libraries were extracted and used via
`LD_LIBRARY_PATH` here; ordinary Linux hosts need Chromium system dependencies.

GitHub CI run [48388794462](https://github.com/Hemansh2633B/splendor/actions/runs/48388794462)
completed **successfully** for code commit `e4489e2`: Rust, viewer and car-acceptance
all green. The car job built exports, checked independent readers, ran real
Chromium interaction and uploaded artifacts. Local success alone was not used as
evidence of remote success. Changes are in PR #3, not merged automatically.

## Reproduce the car and independent readers

Use a **fresh** data directory: recipes use stable fixed IDs and deliberately
reject recreating the same scene. Node 22 is required only for rebuilding/testing
the viewer and independent readers, not for the Rust runtime/backend.

```sh
export SPLENDOR_DATA_DIR="$PWD/.splendor-data/car"
mkdir -p artifacts/car
cargo run -p splendor-operations --example car --offline > artifacts/car/build-report.json
node scripts/car-artifacts.cjs
npm --prefix viewer ci
node viewer/tests/car-readers.cjs artifacts/car
cargo run -p splendor-server --offline
# In another shell, with the server still running:
SPLENDOR_TEST_PARTS=25 SPLENDOR_TEST_PART='lower body' \
  SPLENDOR_TEST_SCREENSHOT=artifacts/car/viewer.png node viewer/tests/smoke.cjs
```

Open http://127.0.0.1:3210/. Default binding remains loopback. CI also uploads
`car-acceptance` containing the report, all eight exports and screenshot.

## Model and checks

A stylized 25-part Aster coupe, constructed entirely through the Rust public tool
dispatcher: body, hood, deck, cabin, roof, four tires/rims/hubs, lights, mirrors,
and grille. Dimensions **4320 × 2080 × 1560 mm**. This is overlapping mesh concept
geometry, not a functional car, analytic automotive CAD or a manufacturing model.
QA: 126 PASS, 32 WARN, 0 FAIL, 1 NOT_RUN. Overlap warnings are intentional; no
wall-thickness/manufacturability certification is implied.

| Format | Actual independent result | Limitation |
|---|---|---|
| GLB | Three.js: 25 parts, 7124 triangles, bounds checked after basis/unit conversion | Mesh review; not parametric CAD |
| STL | Three.js: 7124 triangles | No parts/materials/declared units |
| OBJ | Three.js: 25 parts, 7124 triangles, bounds checked | No companion MTL |
| STEP | OpenCascade WASM: 25 parts, 7124 triangles | Planar faceted solids, not analytic/NURBS/history; no solid certification |
| IGES | 7124 closed triangle outlines; fixed-record widths/count checked | Wireframe only. OCCT reports success but zero meshes, as expected for curves; not a solid-reader pass |
| FBX | Three.js: 25 parts, 7124 triangles, bounds checked | ASCII 7.4 subset, no animation/binary writer |
| USDA | OpenUSD: 25 mesh prims, 7124 faces | ASCII mesh subset, not USDZ/binary USD |
| 3MF | ZIP CRC and XML: 25 objects, 7124 triangles | Core package structure, not vendor slicer certification |

OpenUSD and Python ZIP/XML checks were run as external test-only validators,
not application backends; they are not yet installed in CI. Independent OCCT,
Three.js and IGES record checks are in `viewer/tests/car-readers.cjs` and CI.
Rust `export.verify` is format-specific structural checking, not an independent
CAD verifier; never use its success as a substitute for importing geometry.

## Coverage still missing

The suite exercises primitives/transforms/materials/QA/export in both recipes,
mesh booleans and immutable revisions in the enclosure, persistence/idempotency/
stale writes, job lifecycle, MCP stdio, API forbidden writes, and viewer camera/
visibility/selection controls. It does **not** exercise every tool input branch,
resource exhaustion, fuzzing, every browser/OS, malicious filesystem races,
full annotation persistence via browser, robust exact B-Rep, repair policies,
or the unimplemented catalog. Measurement buttons are smoke-clicked, not a proof
of correct picked-point distances. These gaps must remain explicit rather than
marking the platform VERIFIED.

## Phase 2B topology acceptance

See [TOPOLOGY_IDENTITY.md](TOPOLOGY_IDENTITY.md) for the audited baseline, scoped
identity contract, selectors, unknown-lineage policy, regression fixtures and
measured performance. Checkpoint e43f8cd passed all four jobs in GitHub run
48508545527, including the unchanged car eight-format and browser acceptance.
Local workspace tests: 37 passed; strict Clippy/check/fmt, optimized build and
viewer 4 tests/typecheck/deterministic build passed. Native OCCT enclosure read:
1 valid solid, 11 faces, 24 unique edges, 16 vertices, 47568 mm³ at documented
tolerances. This does not qualify split/merge naming or unchecked Truck geometry.
