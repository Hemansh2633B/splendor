# Genuine B-Rep engineering report — 2026-12-09

**Status: IN_PROGRESS; bounded adapter EXPERIMENTAL.** The real boundary-solid
vertical slice works. The entire requested CAD milestone is not declared
complete. In particular native STEP input, full geometric QA, reliable split/
merge naming, general sweeps, fillets and exact mass/inertia remain open.

## Selection and licensing

Truck was investigated first and selected after compiling/running actual Linux
boundary-solid probes. Apache-2.0, native Rust, genuine topology/parametric
geometry and an executed enclosure Boolean made it the lowest-friction bounded
adapter. Modeling source is pinned to `487292c3686c4efd4b4c01acef9ff86136f6f630`;
component versions and new dependency source commits/licenses/checksums are
recorded in BREP_VENDOR_SOURCES.json and vendored SPLENDOR-SOURCE.json files.
Local STEP writer fixes are explicitly recorded, not described as upstream code.

BREP_kernel 0.36.0 was not selected: custom modification-submission and copyright-
assignment obligations are unresolved. ogeom 0.24.1 was not selected: LGPL-2.1-only
static-link/relink/source distribution obligations need an explicit project
plan. Their offline build attempts failed on missing dependencies; no performance
or numerical superiority/inferiority is inferred. Their sources are not shipped.
See [source evaluation](BREP_KERNEL_EVALUATION.md) and ADR-0005.

## Architecture and public Rust APIs

The existing `GeometryKernel` trait is preserved. New `TruckBrepKernel` implements
primitive creation, rigid transformation, real boundary booleans, inspection and
tessellation. Additional APIs: `extrude`, `revolve`, `validate`, `topology_query`,
`face_inspect`, `edge_inspect`, `mass_properties`, `conversion_report`,
`export_step`, `verify_native_step_structure`. `fillet` explicitly returns an
unsupported capability; it is not an advertised working MCP tool.

`GeometryPayload::BrepSolid` is a **new versioned variant**, not a reinterpretation
of the legacy `Brep` recipe. It stores Truck compressed boundary vertices,
parametric edge curves, oriented edge uses, wire/loop incidence, faces with
surface geometry, shells and solids, plus opaque persisted IDs and parent/edit
provenance. There is **no cached mesh or CSG recipe standing in for the solid**.
Internal compression indices encode incidence only. Surface representations are
planes, B-splines, rational NURBS and surfaces of revolution, not a fabricated
analytic descriptor list. Curved primitives may use equivalent rational/revolution
geometry rather than preserving a named Cylinder/Cone enum.

Backend name/version, payload schema and SHA-256 are checked before reconstruction.
Connectivity bounds and ID-map uniqueness are checked before Truck extraction;
checked extraction enforces connected closed manifold shells. Geometry resource
IDs can no longer be overwritten with different payload/backend identity. Existing
content-addressed JSON/SQLite publication is reused. Failed candidates may leave
unreferenced immutable blobs, but never replace the accepted scene head.

`Engine` selects mesh versus Truck by payload/backend; it does not retry a failed
B-Rep operation through Manifold. Old recipe/SDF payloads remain distinct and are
not silently promoted to boundary solids. SDF capabilities are reported separately
as unexposed experimental functionality. The viewer remains unchanged: it receives
lossy display meshes, not authoritative topology.

## New MCP tools

All share existing CLI/HTTP/MCP dispatch, discoverable JSON schemas and request
normalization. Only working operations are advertised; unknown/unqualified
capabilities fail explicitly. Broad strict runtime JSON-schema enforcement remains
a platform gap; domain fields and feature plans are deserialized/validated.

| Tool | Contract |
|---|---|
| `geometry.brep.primitive.create` | box/cube, cylinder, cone/frustum, sphere, torus |
| `geometry.brep.boolean` | union/difference/intersection on two Truck solids; no mixed operands |
| `geometry.brep.extrude` | strictly convex CCW XY polygon, positive height |
| `geometry.brep.revolve` | full revolution of convex XY polygon about X, entirely positive Y |
| `geometry.brep.inspect` | topology counts, tessellated measurement estimates, partial validity report |
| `geometry.brep.validate` | structural checks and explicitly INCONCLUSIVE/NOT_RUN geometric checks |
| `geometry.brep.mass_properties` | labeled boundary-mesh volume/area/centroid/bounds estimates; inertia unsupported |
| `geometry.brep.topology.query` | opaque solid-scoped IDs, oriented edge uses, face/edge/vertex adjacency |
| `geometry.brep.face.inspect` / `edge.inspect` | scoped opaque ID lookup; deleted/invalidated IDs refused |
| `geometry.brep.tessellate` | mesh plus explicit source/target/method/tolerance/loss/backend report |
| `geometry.brep.export.step` | single-entity world-space native surface/topology export, not faceted mesh STEP |
| `geometry.brep.feature.rebuild` | version-aware immutable candidate DAG reconstruction for an existing entity |

Create/Boolean/extrude/revolve/feature rebuild are scene mutations and require
expected_scene_version. Placement/material tools retain existing version rules.
Native export does not mutate the scene; artifacts are tied to the read version.
Initial B-Rep tools require millimeter scenes. Mixed mesh/B-Rep Boolean calls are
refused. CLI/MCP stderr may contain backend diagnostics; stdout remains JSON-RPC.

## Topology identity and feature reconstruction

Opaque vertex/edge/face/shell IDs survive saving and reopening the **same immutable
solid**. Scene placement leaves the solid unchanged. Backend geometry transforms
and booleans generate new IDs and record invalidation/parent resources. Split and
merge correspondences are UNKNOWN, not guessed by geometric similarity. Adjacency
is inspectable, but complete independent UV pcurve storage and compounds are not
implemented. A wire is currently represented by each face's ordered oriented edge
uses, not an independently named public wire object.

`BrepFeaturePlan`, `BrepFeature`, `BrepFeatureHistory`, `BrepFeatureCache` and
`BrepReconstruction` implement a bounded (128-node) geometric DAG. Supported
features: primitive, convex extrusion, bounded revolution, Boolean, rigid
transform. Nodes have stable feature IDs, explicit parent references, parameters,
mm units, execution status/error slot, backend/version, signature and result
resource reference. Signatures depend on canonical feature/parent signatures.
Changing a parameter rebuilds descendants, reuses unrelated resources and does
not change accepted metadata until the candidate succeeds and publishes.
Cycles/missing parents and invalid dimensions refuse publication. Same-version
geometric equivalence is intended, not byte-identical randomly allocated topology
IDs across independent replays. Material assignments are recorded by scene history
but **not replayed by this geometric DAG**. General modifier/sketch/constraint and
cross-version feature migrations remain unsupported.

Example feature plan for `geometry.brep.feature.rebuild`:

```json
{
  "scene_id": "my_scene",
  "entity_id": "my_part",
  "expected_scene_version": "scene_v00002",
  "plan": {
    "features": {
      "base": {"kind":"primitive","spec":{"primitive":"box","size":[100,70,30]}},
      "placed": {"kind":"transform","input":"base","transform":{"translation":[0,0,20],"rotation":[0,0,0,1],"scale":[1,1,1]}}
    },
    "output": "placed"
  }
}
```

Use the actual current scene version, not the illustrative one above.

## Numerical and validity boundary

Requested tessellation/Boolean tolerance is restricted to **0.01–1.0 mm**, default
0.05 mm. This is a bounded numerical contract, not symbolic exact arithmetic or a
certified global Hausdorff error bound. Truck applies the tolerance to each surface
direction separately and tests sample points, so facets on doubly curved surfaces can
lie somewhat further inside than requested (0.07 mm at a 0.05 mm tolerance on a 400 mm
sphere). The vendored `truck-geometry` is patched to size surfaces of revolution by
their radius; upstream uses its square root. Angular/UV tessellation guarantees are not
claimed. Extrusion height is 0.01–10000 mm; profiles have 3–256 points, no holes,
self intersections, repeated closing point, collinear or reflex corners.
Only unit-scale rigid backend transforms are qualified. Meshing and Booleans that
would exceed 1 million triangles are refused with `RESOURCE_LIMIT_EXCEEDED` before
Truck allocates them; other polygon budget checks are partly post-allocation; native process isolation and hard memory admission
are unfinished. Do not treat this as a hostile-import sandbox.

Upstream transverse intersection routines can refuse or panic. Unwindable panics
become errors; aborts/stack overflows cannot be contained in-process. Two known
validity hazards are avoided: intersection-curve IncludeCurve is unimplemented;
released line-generated revolution IncludeCurve recursively overflows. For those
surfaces the checker returns INCONCLUSIVE without calling the unsafe path.
Closed-shell manifoldness does not prove self-intersection absence, correct trim
parameterization or outward orientation. Those fields remain NOT_RUN; overall
validity is not silently PASS. Inertia, general mesh-to-B-Rep fitting, B-Rep-to-SDF,
fillets/chamfers and general guide-curve sweeps are unsupported, with no fallback.

## STEP interoperability

Native STEP output preserves supported boundary/surface data, not tessellated
triangles. Export is gated by envelope and unique/resolved reference checks.
Four targeted writer fixes address second-intersection-surface IDs, header list
nesting, AP214 schema identification and typed uncertainty. Conversion limitations
remain: numerical intersection leaders can be tolerance-fit/polylines; no history,
materials/assemblies or universal exact analytic exchange guarantee.

Independent OpenCascade **8.0.1.1.0** read the actual exported enclosure:

- One solid, eleven planar faces.
- `BRepCheck_Analyzer.IsValid()` = true.
- Volume = **47568.0 mm³**, tolerance **0.001 mm³**.
- Bounds = (-50,-35,-15) to (50,35,15) mm within **1e-5 mm**.
- No unresolved-reference warning after writer fixes.

See `scripts/validate-brep-step.py` and the recorded JSON under `docs/benchmarks/`.
This independent-reader check is test-only Python, not an application backend.
Native Truck STEP input is **not implemented/exposed**; no claim of a full native
import round trip. Runtime export metadata remains `verified:false`: structural
checks are not independent CAD certification for arbitrary files. Generic
`export.verify` refuses native files rather than applying the faceted verifier.
Generic STEP/IGES export refuses B-Rep scenes; GLB/STL/OBJ/3MF/FBX/USDA explicitly
report lossy Truck tessellation at 0.05 mm. Source entities/versions remain tied
to artifact metadata and the original geometry stays intact on export failure.

## Regression suite and commands

```sh
cargo test --workspace --offline
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --offline -- -D warnings
cargo build --workspace --release --offline
npm --prefix viewer ci
npm --prefix viewer test
npm --prefix viewer run typecheck
npm --prefix viewer run build
```

B-Rep tests cover: 210000 mm³ box and real topology counts; 47568 mm³ hollow
enclosure; cylinder subtraction (tessellated volume within 25 mm³ at 0.05 mm);
union/intersection and sequential Boolean validation/refusal; rational NURBS
surface evaluation and derivatives against finite differences (1e-6), parameter
subdivision; primitive/extrude/revolve construction; explicit unsupported fillet;
STEP entity integrity; persistent opaque IDs, SHA corruption/invalid connectivity/
backend-version rejection; immutable resource IDs; feature dependency reuse,
cycle/refusal and unchanged accepted scene. There is no claim every numerical
failure branch has coverage. The car/enclosure, mesh booleans, annotations, jobs,
HTTP security and MCP stdio tests remain in the workspace suite. MCP now also
creates and inspects a Truck solid over real stdio.

Linux Rust 1.99.0 local debug tests, strict Clippy and optimized workspace build
have executed. The final handoff records exact test totals and remote CI status;
this report does not substitute local results for GitHub evidence.

## Reproduce enclosure and benchmarks

```sh
# Fresh directory; do not rerun fixed-ID example into an existing scene.
export SPLENDOR_DATA_DIR="$PWD/.splendor-data/brep-enclosure"
mkdir -p artifacts/brep
cargo run -p splendor-operations --example brep_enclosure --offline > artifacts/brep/build-report.json
python3 scripts/collect-brep-artifacts.py
cargo run -p splendor-operations --example brep_bench --offline -- 3 > artifacts/brep/benchmarks.json
# In an isolated environment with cadquery-ocp-novtk==8.0.1.1.0 and system libGL:
python scripts/validate-brep-step.py artifacts/brep/enclosure.step
```

Measured baseline: Linux x86_64, Rust 1.99.0 **debug**, 3 trials each of 1/2/4
rectangular through-cuts; 9/9 trials succeeded. Times are median microseconds,
not guarantees. Native STEP import is unsupported and has no fabricated timing.
Raw records: [brep-2026-12-09.json](benchmarks/brep-2026-12-09.json).

| Stage | 1 cut | 2 cuts | 4 cuts |
|---|---:|---:|---:|
| Primitive creation | 929.9 | 978.3 | 1060.7 |
| Sequential booleans total | 8607.8 | 22682.5 | 71422.1 |
| Tessellation | 5852.4 | 14251.7 | 27634.1 |
| Mass estimate (includes tessellation) | 5785.0 | 13970.3 | 27599.6 |
| STEP export + structural check | 2854.7 | 4857.5 | 8780.4 |
| Geometry persistence | 2112.3 | 3844.0 | 6476.1 |
| Geometry reload | 2129.7 | 3407.9 | 6288.3 |
| Application reopen | 590.6 | 598.5 | 918.1 |
| Scene metadata reload | 354.3 | 430.8 | 654.9 |
| Scene geometry reconstruction/inspection | 7754.5 | 17067.6 | 33674.7 |

First samples produced 48/124/196 display triangles respectively. Tessellation
counts can vary with backend ordering/numerics; benchmark records carry actual
input/output complexity. Maximum process VmHWM over the three samples per case
was 18000/20232/25092 KiB. This is **cumulative process high-water RSS**, not a
per-operation allocation metric. No premature optimization or performance claim
against unbuilt candidates is made.

## Executed verification checkpoint

Initial integration `0d1ebdb` passed all four GitHub jobs in run
[48485414692](https://github.com/Hemansh2633B/splendor/actions/runs/48485414692):
Rust, viewer, car acceptance (all eight formats), B-Rep/independent OCCT acceptance.
A subsequent provenance fix persists transformed operands and propagates original
invalidated topology IDs; its targeted tests and strict workspace Clippy passed.
Final CI status is reported at handoff rather than inferred from the earlier run.
Local viewer smoke rendered the real single enclosure with camera/wireframe/bounds/
selection/isolation and no page errors. Local viewer tests (4), typecheck/build,
and unchanged checked-in bundle passed. The Rust workspace suite has 29 passing
tests. Benchmark records above were regenerated after the provenance fix (9/9).

## Phase 2B — resource identity and semantic selection

[TOPOLOGY_IDENTITY.md](TOPOLOGY_IDENTITY.md) and ADR-0006 supersede the earlier
inspection-only naming contract. Versioned references, typed deterministic face/
edge/vertex selectors, evidence-limited resolve/lineage tools and a topology_guard
feature dependency are implemented experimentally. Old payloads remain schema 1
and are not rewritten. Boolean lineage remains UNKNOWN; semantic matches are not
identity evidence. Structural QA now explicitly reports incidence, relative
orientation and bounded line/planar-face degeneracy checks; overall geometric
certification is still INCONCLUSIVE. No exact mass/inertia or fillets were added.
