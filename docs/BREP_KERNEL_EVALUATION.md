# B-Rep kernel evaluation — 2026-12-09

Status: IN_PROGRESS. Selection for a bounded experimental adapter, **not** a
finding that any candidate is production CAD-grade. Source inspection and Linux
probe results below are evidence; unexecuted functionality is explicitly noted.

## Implementation audit before adapter changes

`GeometryPayload::Brep` currently stores a `BrepNode` recipe, descriptive faces
and a cached Manifold mesh. `AnalyticBrepKernel` evaluates the recipe using
Manifold. It is not trimmed B-Rep. Its inspection uses triangle volume/area and
mesh edge-incidence checks; its face IDs do not prove surviving topology.
`GeometryPayload::Sdf` stores an implicit AST with sampled meshing.

`Engine` has one `ManifoldMeshKernel` field. `parts`, `attach`, inspect,
transform and boolean all call that field. Entities hold `GeometryRef` resource
IDs, content hashes, representation and backend identity. Storage writes JSON
payloads under their SHA-256 and checks payload hashes on reload; backend/schema
compatibility still needs enforcement. Mutations build a scene candidate and
publish immutable versions, history and branch head under optimistic concurrency.
History is not yet an incremental dependency/reconstruction engine.

Exports preserve source entity IDs and scene versions but receive local/world
meshes. Existing STEP is faceted, not native CAD. QA receives triangle meshes;
it cannot certify trim validity. New B-Rep must route by payload/backend, persist
actual boundary incidence and geometry, tessellate explicitly for review, and
use a separate native STEP path. The Manifold path must remain unchanged.

Inspected implementations: kernel payload/trait, legacy B-Rep evaluator, mesh
construction/booleans/analysis, SDF evaluator, scene geometry/history references,
operations dispatcher, export/exchange serializers, QA suite, geometry storage,
request normalization and MCP catalog. Related requirements: catalog 13, 14,
20, 24, 26, 27, 37 and QA/export capabilities. This does not verify those entire
catalog entries.

## Source identities and licensing

| Candidate | Inspected source / release | License assessment |
|---|---|---|
| Truck | Current `dc6e45f4103d5dbfb345f17f3a99ba3c17476e82`; executable probe uses `truck-modeling-v0.6.0`, commit `487292c3686c4efd4b4c01acef9ff86136f6f630` (component versions: modeling/topology 0.6, geometry/base 0.5, shapeops/meshalgo 0.4, stepio 0.3) | Apache-2.0. Retain license, notices, source origins and modification notices. Permissive and compatible with the project's MIT OR Apache distribution. Dependency licenses need inventory too. |
| BREP_kernel | GitHub public snapshot `f427d9066f21495dcebb79b2f449b814ddb648a2`; manifest 0.36.0; crates index lists 0.36.0 published 2026-12-04 | **Custom license, not ordinary MIT.** LICENSE.md clause 1 requires modifications submitted to Autodrop3d LLC with irrevocable copyright assignment via PR, or a commercial license; noncompliance voids permissions. No agreement/assignment is authorized here. Rejected for integration until resolved by the project owner/legal review. No source is copied into shipped dependencies. |
| ogeom | Cloned commit `f38cd9af18b22f4a2dac34de9acaa039a6b96e26`; package 0.24.1, release v0.24.1. Commit timestamp reports 2026-12-10; do not interpret it as verified calendar chronology. | LGPL-2.1-only, COPYING and COPYING.LESSER reviewed. Library modifications must remain available under LGPL; distribution must preserve notices, source availability and users' ability to modify/relink the library. Static Rust linking needs a concrete relinking/source distribution plan; merely saying the application is open source is not that plan. Not selected in this sprint. |

Primary source links:
- https://github.com/ricosjp/truck/tree/487292c3686c4efd4b4c01acef9ff86136f6f630
- https://github.com/ricosjp/truck/blob/dc6e45f4103d5dbfb345f17f3a99ba3c17476e82/truck-shapeops/src/lib.rs
- https://github.com/mmiscool/next.BREP.io_RUST_BREP_KERNEL/blob/main/LICENSE.md
- https://github.com/gilbertorconde/ogeom-rs/tree/f38cd9af18b22f4a2dac34de9acaa039a6b96e26

This is an engineering license review, not legal advice. No claim of a complete
supply-chain or contributor-provenance audit is made.

## Capability comparison (source evidence, not README promises)

| Criterion | Truck | BREP_kernel | ogeom |
|---|---|---|---|
| Rust / build | Native Rust; Linux probe compiled and ran with Rust 1.99.0 | Native/WASM APIs; build attempted, blocked on absent `rayon` in existing offline vendor | Rust 2024 / MSRV 1.90; build attempted, blocked on absent `foldhash` |
| Topology | `truck-topology`: vertices, oriented edges, wires, faces, shells, solids; compressed incidence serialization and checked extraction | `BREP_topology/src/topology.rs`, arena, analytic topology and solid codec | `ogeom-topo`: model/shape identities, node data, orientation/location, shared topology |
| NURBS | `truck-geometry` rational curves/surfaces; modeling Surface enum includes plane, B-spline, NURBS and revolution | Geometry and topology expose rational surfaces and parametric trim data | `ogeom-geom` curve/surface representations and rational math |
| Trimmed faces | Oriented wires bound parametric surfaces; no persisted independent pcurve guarantee in modeling compressed payload | Trim/soundness modules present | Curve/pcurve agreement explicitly checked by `ogeom-algo/src/check.rs` |
| Booleans | `shapeops::and/or`, difference by complement + and; real face intersection/reconstruction. **Transverse cases only**, tangent/coplanar robustness not established | Separate Boolean/construction/blend modules; not executed here | General fuse rebuilds curves/pcurves from per-face arrangements; explicit same-domain refusal paths; not executed here |
| Validity | Checked solid construction: connected/closed/manifold shells. `is_geometric_consistent` exists but **panics on intersection curves**, reproduced below | Structural/soundness checks exist; execution not verified | Diagnosis separates Broken/Suspect; checks pcurve gaps and tolerance relationships; execution not verified |
| Fillet/chamfer | Released probe version has no shapeops fillet API. Current source restricts fillets to one edge with trivalent endpoints, not continuous chains. Unsupported in initial adapter | Blend/offset APIs present; licensing prevents selection | Dedicated fillet/offset crates; not benchmarked or validated here |
| Extrude/revolve | `builder::tsweep/rsweep/cone`, real topological construction | Construction module APIs | Primitive/sweep construction modules |
| Loft/sweep | Homotopy/translation/revolution construction, not a universal guide-curve sweep guarantee | Construction/surface-offset APIs, untested | Sweep/fill/fit modules, untested |
| STEP | `stepio::out` writes topology and parametric surfaces; input uses ruststep. Independent OCCT imports probe files, **with unresolved-reference warnings** | Exchange modules present; no run/round-trip evidence here | STEP/IGES readers/writers and real corpus tests in repository; not run here |
| Tessellation | `meshalgo::triangulation(tol)` on boundary faces. Numerical tolerance, not a certified global Hausdorff bound | Display mesh API; not run | Deflection-aware mesher; not run |
| Mass properties | Existing volume/centroid API is a **polygon integral**, not exact B-Rep integration. Adapter must label estimates | Mass/measurement routines present; unexecuted | `ogeom-algo/src/mass.rs`, chart integration; unexecuted |
| Naming | Runtime identity is pointer-backed, not durable naming across edits. Persisted IDs need application mapping; Boolean references must be invalidated without history evidence | Solid names/codec present; cross-edit stability unverified | History and reshape modules present; cross-edit stability unverified |
| Reliability | Option-returning Boolean refusals and some panic/unimplemented paths. Guard backend entrypoints; never fallback to Manifold | Public publish snapshot omits internal tests; independent assurance needed | Large test/corpus/stress tooling present; no executed local assurance |
| Performance | Measured narrow probe below, no broad claim | Not measured | Not measured |
| Maintenance | Current source contains a 2026-12-08 dependency update; component releases remain independently versioned | Current public snapshot 0.36.0 | Release activity through 0.24.1; rapid changes increase pinning importance |

## Executed Truck probe

The released source was used instead of silently taking changing master. Network
access permits GitHub but not the crates distribution hosts. A research-only
source vendor was assembled from pinned upstream Git repositories. Linux library
manifests were normalized: dev/unused platform/optional dependencies removed,
std Arc selected instead of optional rclite, unused VTK disabled, chrono native
features, array-macro minimum lowered to the inspected GitHub 2.1.5 source and
Spade minimum to tagged 2.12.0. No fake dependency stubs or geometry algorithms
were substituted. This requires source provenance and local checksums before
integration; it is not registry-release identity.

Commands: `cargo check --offline`, then `cargo run --offline` in the standalone
Truck research consumer with Rust 1.99.0 and the sandbox BFD linker override.
Tolerance 0.05 mm. Output:

| Fixture | Shells | Faces | Closed-shell check | Tessellated volume mm³ | Observed operation + tessellation elapsed |
|---|---:|---:|---|---:|---:|
| 100 × 70 × 30 box | 1 | 6 | PASS | 210000 | 1 ms |
| 3 mm wall/bottom open enclosure | 1 | 11 | PASS | 47567.99999999998 | 7 ms |
| Overlapping box union | 1 | 12 | PASS | 526500 | 7 ms |
| Overlapping box intersection | 1 | 6 | PASS | 115500 | 6 ms |
| Through radius-5 cylinder cut | 1 | 9 | PASS | 207663.17170875598 | 7783 ms |

These are single debug-build observations, include measurement/tessellation work,
exclude compilation and STEP write (timer is printed before it), and are **not**
statistical benchmarks. Expected enclosure volume is 210000 − 94×64×27 = 47568.
Expected hole volume is 210000 − π×25×30 ≈ 207643.80551; the tessellation estimate
is ~19.37 mm³ high. Do not call that an exact measurement.

Important reproduced failure: invoking `is_geometric_consistent` on the enclosure
Boolean result panics at modeling/geometry.rs `IncludeCurve::IntersectionCurve =>
unimplemented!()`. Current master still contains those arms. Structural closure
is therefore **not** full geometric validity. Adapter validation must return
INCONCLUSIVE/NOT_RUN for those checks, not PASS.

Independent `occt-import-js` WASM imported box/enclosure/union/intersection/hole
STEP with one mesh each (12/28/36/12/220 triangles). OCCT also printed unresolved
reference warnings. This is partial interoperability, **not** a certified solid
round trip, volume comparison or STEP conformance pass. Native STEP input is
not yet built; ruststep and its dependencies remain to be evaluated.

## Decision

Proceed with **Truck as an EXPERIMENTAL, bounded adapter**, preserving its true
boundary topology and curves/surfaces, with explicit refusal and diagnostics.
Do not claim the complete milestone is accepted: exact mass integration, durable
cross-edit naming, comprehensive geometric validation, robust tangent/coplanar
booleans, fillets, incremental reconstruction and STEP round-trip certification
remain open. See ADR-0005. If production robustness is required now, evaluate a
Rust binding to OpenCascade behind the same abstraction, accepting the native
C++/FFI build and LGPL-2.1 + exception obligations rather than writing a kernel.

## Integration follow-up (after selection)

The adapter and public dispatcher now create genuine Truck boundary solids;
payloads survive SQLite/blob reload. See [B-Rep engineering report](BREP_ENGINEERING.md)
for APIs, tests, measured benchmarks and explicit remaining acceptance gaps.

The initial STEP warnings above were **investigated, not waived**. The released
writer reused `surface0_idx` when writing the second intersection surface,
creating duplicate/undefined entities. It also double-wrapped header author/
organization lists, named a generic schema inconsistent with its application
protocol, and emitted an untyped uncertainty measure. Targeted vendored fixes
(with hashes/provenance) now pass unique/resolved entity checks and independent
OpenCascade 8 import. The enclosure is one geometrically/topologically valid
solid, 11 planar faces, volume 47568.0 mm³ and bounds within 1e-5 mm of expected.
This does not qualify all curved STEP cases or provide native Truck STEP input.

A second released-source validity defect was reproduced: `IncludeCurve` on a
line-generated revolution recursively calls itself and overflows the stack.
The adapter never calls that checker for revolution surfaces, just as it skips
the unimplemented intersection-curve checker. It reports INCONCLUSIVE instead.
Catching Rust panics is not process isolation and cannot contain arbitrary stack
overflow/abort; untrusted CAD inputs and general backend isolation remain open.

All new source packages record upstream repository, full commit, local manifest
changes, license files and SHA-256 file checksums. See BREP_VENDOR_SOURCES.json.
A healing path's stdout diagnostics are redirected to stderr to preserve MCP.
