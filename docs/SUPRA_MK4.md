# Supra Mk4 — actually built with Splendor

A **stylized A80/Supra Mk4-inspired mesh study**, made headlessly through Splendor's
public Rust operation dispatcher (the same dispatcher used by MCP). These are
screenshots of the real Three.js viewer and actual exported geometry—not generated
marketing renders, a mock viewport, or a downloaded third-party car model.

## The model

![Actual Splendor viewer: front three-quarter](assets/supra-mk4/front-three-quarter.png)

![Actual Splendor viewer: rear three-quarter](assets/supra-mk4/rear-three-quarter.png)

![Actual Splendor viewer: side view](assets/supra-mk4/side.png)

Features modeled: long rounded hood, swept glass canopy, roof panel/pillars, wing
and uprights/endplates, four round rear lamps, triple projector-style lights,
mirrors/arms, door handles, side skirts, front intake/ducts/splitter, exhaust tip,
four toroidal tires and five-spoke rims with brake discs/hubs. Two cross-body
Boolean cuts create wheel arches; unions join the nose/tail forms to the body.

- **81 visible parts**, 85 total entities including four hidden Boolean tools/forms.
- **15,636 display/export triangles**.
- Bounds: **4500 × 2050 × 1274 mm**, including mirrors; wheelbase 2550 mm.
- Coordinates: X forward, Y left, Z up. Scene units mm.
- Frozen scene version: `scene_v00260`.

This is recognizably a **primitive/CSG-based stylized study**, not an accurate Toyota
body-surface reconstruction or OEM CAD. The bubble canopy, simplified lamps and
box-based body proportions are visible limitations. No interior, powertrain,
suspension, panel-gap engineering, aerodynamic or manufacturing certification.

## Download the actual files

- [GLB model](assets/supra-mk4/model.glb) — quickest way to inspect/import the car.
- [Full project and all eight formats ZIP](assets/supra-mk4/supra-mk4-project.zip)
  — contains GLB, STL, OBJ, STEP, IGES, 3MF, FBX and USDA, screenshots, reports,
  a separate native B-Rep mount STEP, source recipes, plus a reopenable workspace.
- [Build/report and call log](assets/supra-mk4/build-report.json)
- [Feature exercise report](assets/supra-mk4/feature-exercise.json)
- [Independent mesh/STEP reader report](assets/supra-mk4/independent-mesh-readers.json)
- [Independent package/USD reader report](assets/supra-mk4/independent-package-readers.json)
- [Native B-Rep mount OCCT report](assets/supra-mk4/independent-brep-mount.json)
- [SHA-256 checksums](assets/supra-mk4/SHA256SUMS.json)

The ZIP's `workspace/` contains a **consistent SQLite backup**, immutable blobs,
review bundles and export files; it omits live WAL/SHM files. The archive was
extracted and reopened through the actual Rust CLI: all 81 visible parts remained,
and the persisted pre-edit B-Rep reference correctly resolved UNKNOWN after its
Boolean edit. This is not merely a bag of exports presented as editable history.
Run `python scripts/verify-supra-project.py` after building `splendor-cli` to
repeat checksum/ZIP/SQLite/reopen/reference checks on the checked-in project.

After extracting the archive into a fresh directory:

```sh
export SPLENDOR_DATA_DIR="$PWD/workspace"
splendor-server
# Open http://127.0.0.1:3210/ and select supra_mk4.
# Or inspect without a browser:
splendor-cli call scene.inspect '{"scene_id":"supra_mk4"}'
```

Native/faceted distinction: **the car's STEP is faceted mesh exchange**. Its IGES
contains triangle outline curves, not analytic automotive surfaces. The separate
`deliverables/brep-mount.step` is a genuine Truck boundary-solid enclosure fixture,
used for engineering exercises; it is not claimed to be the car body or an
accurate Supra component.

## What I actually exercised

**348 public-dispatcher invocations**: 281 model/build/export calls and 67 additional
feature-exercise calls. **337 successful calls and 11 intentional structured
refusals. Every one of the 38 advertised MCP tool names had at least one successful
invocation.** The extra refusal probes include two unadvertised operations.

This is tool-catalog coverage, **not every parameter combination**, every failure
branch, an end-to-end test in each third-party agent client, or verification of
every planned product capability. Unsupported/SDF/unstarted features are not
silently relabeled as successful. Existing real MCP stdio regression tests remain
part of the workspace suite; this modeling example calls the shared dispatcher.

| Tool family / exercised names | Actual use |
|---|---|
| `system.capabilities` | Read real backend limits before the engineering exercise |
| `scene.create`, `.list`, `.inspect`, `.bounds` | Separate car and B-Rep engineering scenes; check geometry and bounds |
| `scene.snapshot`, `.diff` | Snapshot car/mount, compare before/after mount subtraction |
| `geometry.primitive.create`, `.transform`, `.boolean`, `.inspect` | Body unions, arch differences, placement; mesh primitives including capsule/plate |
| `material.assign` | Assign paint/glass/rubber/metal colors to each visible component |
| `geometry.brep.primitive.create` | Actual box, cube, cylinder, cone, sphere and torus |
| `geometry.brep.extrude`, `.revolve` | Convex wing-mount profile and bounded hub-like revolution |
| `geometry.brep.boolean` | Difference, union and intersection on actual Truck solids |
| `geometry.brep.inspect`, `.validate`, `.mass_properties`, `.tessellate` | Topology, six-state validation, labeled mesh-integral estimate, explicit conversion report |
| `geometry.brep.topology.query`, `.resolve`, `.lineage` | Select top plane, save reference, edit, observe UNKNOWN correspondence and separate semantic candidates |
| `geometry.brep.face.inspect`, `.edge.inspect` | Inspect actual opaque face and edge IDs |
| `geometry.brep.feature.rebuild` | First build, 3-node reuse, upstream change rebuilding descendants while reusing unrelated node, guarded failure without publication |
| `geometry.brep.export.step` | Export native boundary mount STEP, independently read in OCCT |
| `export.create`, `.verify` | All eight car formats; native B-Rep refuses inappropriate faceted verification |
| `qa.run`, `.submit` | Synchronous assembly QA and actual async QA job |
| `jobs.list`, `.get`, `.cancel` | Inspect submitted job and request cancellation; cancellation may race completion, not proof of hard preemption |
| `viewer.bundle.create`, `.list` | Create real GLB-backed version-pinned review bundles |
| `viewer.annotation.create`, `.list` | Persist/retrieve a world-position wing inspection annotation tied to the frozen asset/version |

### Explicitly tested refusals

- Old opaque face ID after Boolean: TOPOLOGY_INVALID.
- Old resource precondition: STALE_TOPOLOGY_REFERENCE.
- Broad unique selector: TOPOLOGY_AMBIGUOUS.
- Unqualified convexity selector: UNSUPPORTED_CAPABILITY.
- Stale-version mutation: SCENE_VERSION_CONFLICT.
- Native B-Rep passed to faceted export verifier: UNSUPPORTED_CAPABILITY.
- Stale feature topology guard: UNRESOLVED_TOPOLOGY_DEPENDENCY; accepted version unchanged.
- Unimplemented fillet/sweep calls: UNSUPPORTED_CAPABILITY, no fake geometry.
- Generic STEP for B-Rep scene: UNSUPPORTED_CAPABILITY; use native explicit export.
- Mixed mesh/B-Rep Boolean: UNSUPPORTED_CAPABILITY; no mesh fallback.

The additional fixture is separate because forcing B-Rep operations onto the mesh
car would be an implicit, unsupported representation conversion. See
[TOPOLOGY_IDENTITY.md](TOPOLOGY_IDENTITY.md) for the exact identity guarantees.

## Validation: what passed and what did not

The assembled car QA report has **405 PASS, 187 WARN, 1 NOT_RUN, zero FAIL**.
Intentional decorative overlaps contribute warnings. These warnings are retained,
not hidden or treated as proof that the assembly is printable/manufacturable.

Independent readers recovered **81 parts and 15,636 triangles** from GLB/OBJ/FBX
(Three.js) and faceted STEP (OpenCascade WASM); STL recovered the same triangle
count. IGES received fixed-record/outline-count checking only. 3MF passed ZIP CRC,
XML structure, part/triangle counts and index bounds; this is not slicer validation.
Pixar USD `usd-core` independently opened USDA and recovered all 81 meshes and
15,636 triangles, Z-up and 0.001 meters-per-unit.

Native mount STEP independently read by OpenCascade 8.0.1.1.0: **one valid solid,
11 planar faces, 24 unique edges, 16 vertices, 47568 mm³**, volume tolerance
0.001 mm³, bounds tolerance 1e-5 mm. Truck geometric validation remains
INCONCLUSIVE for unchecked paths; independent success does not prove naming.

Real Chromium viewer exercise passed camera/projection presets, wireframe, bounds,
selection, hide/show, isolate, measurement controls, and same-origin write guards,
with **no page exceptions**. Screenshots were captured separately with clean
shading. The side screenshot uses the viewer's Front preset (looking along -Y),
which shows the longitudinal side of this X-forward car.

## Reproduce from source

Requires the repository's pinned Rust toolchain. Start with a fresh workspace;
fixed scene IDs intentionally reject duplicate creation.

```sh
export SPLENDOR_DATA_DIR="$PWD/.splendor-data/my-supra"
mkdir -p artifacts/supra
cargo run -p splendor-operations --example supra_mk4 --offline > artifacts/supra/build-report.json
node scripts/car-artifacts.cjs artifacts/supra
cargo run -p splendor-operations --example supra_feature_exercise --offline > artifacts/supra/feature-exercise.json
node viewer/tests/car-readers.cjs artifacts/supra 15636 81
cargo run -p splendor-server --offline
# Another terminal with viewer dependencies installed:
node viewer/tests/supra-review.cjs
SPLENDOR_TEST_PARTS=81 SPLENDOR_TEST_PART='high rear wing' node viewer/tests/smoke.cjs
```

`supra_feature_exercise` currently reads the report at `artifacts/supra/build-report.json`
and runs once per fresh workspace. Install viewer dependencies with
`npm --prefix viewer ci` first. Test-only `scripts/validate-supra-packages.py`
requires `usd-core==26.11`; the application does not. Native mount verification
uses the existing test-only OCCT script after copying the native export path
recorded in the feature report to `artifacts/supra/brep-mount.step`.
`package-supra.py` collects existing reports/screenshots and makes a consistent
backup; generate all its input files first. It does not create or fake geometry.

## Honest remaining limits

No general fillet/chamfer, sweep/loft, native STEP import, exact inertia/mass,
world-coordinate semantic selector, robust coplanar/tangent Boolean guarantee,
full self-intersection certification or exposed SDF modeling was added. This
exercise does not turn the broader NOT_STARTED product catalog into working CAD.
The result is a reproducible visual mesh assembly plus real, separate B-Rep
engineering/identity exercises with downloadable evidence.

## Executed quality gates

Local workspace suite: **37 Rust tests passed**. Strict workspace all-target/
all-feature Clippy, formatting, vendor integrity (**177 packages**), viewer
**4 tests**, TypeScript typecheck and deterministic bundle build passed. The
new `supra-acceptance` CI job rebuilds both examples, exercises the entire public
tool catalog, independently reads the exports, reopens the checked-in project,
and captures/checks the real browser viewer. Final CI status is reported in the
handoff, not inferred from these local results.

During execution, the first feature harness exposed that asynchronous job
submission needs an active Tokio runtime. The example was fixed to use Tokio's
entry point; the actual CLI/server already have one. A local link also hit disk
exhaustion; only ignored old build-probe/incremental artifacts were removed, then
the build and exercise succeeded. Neither issue was hidden by weakening assertions.
