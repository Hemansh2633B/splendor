# Phase 2B: topology identity and semantic selection

Status: **EXPERIMENTAL**, bounded implementation. This is not a solved general
persistent-naming system. Same-geometry identity is proven; Boolean split/merge/
delete history is not available in the pinned Truck API and is never invented.

## Starting point and audit

Fetched and verified main at `781751168f28a5b132ffe9c45b489809d619fcea` before code
changes. It matched the supplied starting SHA. Fast-forwarded the tracked Arena
branch to it. Platform branch restrictions require `arena/07b1e871-splendor`, not
`feat/topology-identity-v1`. Audit and design decision are in
[ADR-0006](decisions/ADR-0006-topology-identity.md).

Actual implementation findings:

- `truck_adapter::pack` persisted opaque random names per compressed shell,
  vertex, edge and face; SHA-256 covers those names and geometry. Storage reload
  retained them. Backend geometry edits generated new names. Scene placement did
  not edit local topology. All of that remains compatible.
- Truck's public `and`/`or` transverse API returns solids, not a durable operation
  history mapping. Internal shared topology cannot establish cross-edit identity.
- Feature cache keys include backend/version, mm units, feature IDs, parameters
  and dependency signatures. Stored results are checked before reuse. Candidate
  rebuild happens before attachment; limit remains 128 nodes.
- Dispatcher checks expected scene version; SQLite checks expected head in the
  publication transaction and records idempotent responses. Failed candidates
  cannot change accepted scene heads/metadata. Orphan immutable blobs may remain.
- MCP tools delegate to the shared operations dispatcher and schema builder.
  Existing raw enumeration and opaque-ID face/edge inspections continue to work.
- Closure/extraction and safe curve/surface consistency were implemented. Unsafe
  upstream intersection and revolution consistency paths remain skipped. UV
  trims, self intersection, outward orientation and full degeneracy are not
  certified. No mesh substitution is used for failed B-Rep operations.

## References and storage compatibility

`TopologyReference` schema 1 binds:

- scene ID and entity ID;
- immutable geometry resource ID **and** content hash;
- backend name/version and topology payload schema;
- vertex/edge/face/shell kind and opaque topology ID;
- optional originating feature ID (currently unset by enumeration);
- resolved scene version, or an explicit `resource:<resource_id>` version for
  parent-resource lineage records not issued from a historical scene head.

The reference's schema version is distinct from the unchanged topology payload
schema 1. Existing stored solids/scene documents are not migrated or edited in
place. References are ordinary serializable values: clients may save them with
selectors. Feature guards persist references inside the existing feature plan.
No mutable global face-ID table or array-index identity has been introduced.

`validate_reference` checks origin identity, payload SHA/backend/version, ID kind
and existence. MCP resolve additionally checks scene/entity scope and historical
entity-to-resource binding for scene-version references. Resource-version
references validate immutable resource identity, not historical scene membership.
These are integrity checks, not cryptographic issuance/authentication tokens.

Same textual ID in a different resource does **not** validate a reference. A
reloaded unchanged solid does. Scene placement preserves **local resource**
identity even though world coordinates changed; descriptors explicitly state
`resource_local`. Re-run world-placement logic separately when acting in world
coordinates. Back-end `apply_transform`, Booleans and parameter changes currently
repack topology and remain unknown correspondence.

## Outcomes and truthful lineage

`TopologyOutcome`: `valid`, `preserved`, `stale`, `deleted`, `split`, `merged`,
`unknown`, `invalid`. The model can represent all required outcomes, but runtime
resolution currently emits only `valid`/`preserved` for the same checked immutable
resource, and `unknown` for changed geometry. Invalid references fail with a
structured error. Resource precondition failure is a stale-reference error.
**There is no evidence-based deleted/split/merged map in this implementation**;
not finding an old ID in an edited solid does not prove deletion of that face.

Lineage schema 1 includes source reference, destination resource, result references,
relation, operation ID, backend/version, mapping method, confidence, evidence and
explanation. Source/destination topology IDs reside inside the references; unknown
maps have no fabricated destination IDs. Supported methods in actual execution:

- `proven_identity`: identical immutable resource and SHA, including reload or
  scene-only placement. Results contain the current-version reference.
- `unknown`: geometry changed. Results empty; parent provenance is evidence of
  derivation, **not** a correspondence map.

`kernel_history` and `semantic_reresolution` are reserved serializable methods,
not advertised as implemented identity mappings. Semantic candidates are returned
in a separate selection field and never promoted into lineage identity.

The kernel API uses a stable `resource-operation:<destination>` ID. MCP uses the
actual scene feature-history operation ID when available, otherwise that explicit
resource-operation fallback. Lineage is reconstructed deterministically from
immutable parent provenance, source topology and accepted scene history; there is
no separate mutable lineage database. Queries support direct parents, current
resource or a supplied reference; transitive path composition is future work.

## Semantic selector contract

Typed `TopologySelector` schema 1; `deny_unknown_fields` rejects expressions and
unrecognized fields. Populated predicates are ANDed. Set `units:"mm"`, explicit
`distance_tolerance_mm` (0.01–1 mm) and nonnegative `area_tolerance_mm2`.
All angular predicates require `angular_tolerance_rad` in [0, π], never an implicit
degree default. Range min/max are inclusive with the declared tolerance.

| Predicate | Supported meaning |
|---|---|
| `kind` | vertex, edge, face, shell |
| `geometry_type` | faces: plane/bspline/nurbs/surface_of_revolution; edges: line/bspline/nurbs/intersection; vertex: point; shell: closed_shell |
| `normal` | oriented unit plane normal; directed angle to supplied nonzero direction |
| `plane_offset_mm` | signed `normal · point` for plane faces |
| `area_mm2` | planar trimmed-face polygon integral; curved trims sampled and explicitly labeled estimate |
| `length_mm` | straight endpoint length; other curves sampled and labeled estimate |
| `direction` | unoriented line axis (parallel or antiparallel); undefined on nonlinear curves |
| `position_mm` | planar face area centroid, vertex point, or edge endpoint midpoint inside a supplied box |
| `bounds_mm` | entire available descriptor bounds contained inside supplied box |
| `distance_from` | distance from the descriptor position to supplied point inside range_mm |
| `adjacent_ids` | all listed current-resource IDs must be adjacent |
| `adjacent_face_surface_type` | at least one adjacent face has the requested available surface type |
| `convexity` | explicitly UNSUPPORTED_CAPABILITY; no guessed convexity/concavity |

Face adjacency includes boundary vertices/edges and edge-sharing neighboring faces.
Edge adjacency includes endpoint vertices and incident faces; vertex adjacency
includes incident edges/faces. Shell adjacency lists faces. Every adjacency list
and result list is sorted by opaque ID, independent of hash iteration.

Nonplanar face area/centroid/bounds/normals are unavailable, not sampled from an
untrimmed parametric patch and mislabeled as the face. Refine `geometry_type` to
`plane` before using plane-only predicates. Applying an undefined measurement to
a remaining candidate gives UNSUPPORTED_CAPABILITY, **not** a false no-match.
Bounds of sampled curved trims are estimates, not certified extrema; there is no
global approximation error guarantee. The descriptor states the method/tolerance.

Every match returns a resolved reference, descriptors, units, coordinate frame,
measurement method and list of satisfied predicates. `require_unique:false`
returns all matches (possibly empty). `require_unique:true` rejects zero matches
with TOPOLOGY_NO_MATCH and multiple matches with TOPOLOGY_AMBIGUOUS; error details
include candidates/count. No arbitrary first match is selected. An ambiguous
selector can be refined explicitly; it is never resolved using nearest centroid.

## MCP tools

### `geometry.brep.topology.query`

Required: `scene_id`, `entity_id`. Optional: `selector`, `expected_scene_version`,
`expected_resource_id`, normal request/branch fields. With a selector, returns
`TopologySelection` (`schema_version`, `scope`, `candidates`). Without one, retains
old `shells`/parent/invalidation fields and adds all descriptor/reference kinds.

Example: top plane of a 100×70×30 mm centered box:

```json
{
  "scene_id":"housing", "entity_id":"body",
  "selector":{
    "schema_version":1, "kind":"face", "units":"mm",
    "distance_tolerance_mm":0.01, "area_tolerance_mm2":0.01,
    "geometry_type":"plane",
    "normal":{"direction":[0,0,1],"angular_tolerance_rad":0.001},
    "plane_offset_mm":{"min":15,"max":15},
    "require_unique":true
  }
}
```

Normal +Z alone is deliberately insufficient after hollowing: the interior floor
and upper rim can both face upward. The plane-offset condition expresses intent;
it does not turn a resulting match into proof of old-face identity.

### `geometry.brep.topology.resolve`

Required: `scene_id`, `entity_id`, `reference`. Optional: same current-version/
resource preconditions and `selector` to offer fresh semantic candidates.
Returns original reference, outcome, optional current proven reference, lineage
and optional `semantic_candidates`. Changed geometry yields `unknown`, `current:null`.
An agent must explicitly choose how to proceed, even if one semantic candidate
matches. It cannot use the stale reference as the current geometry target.

### `geometry.brep.topology.lineage`

Required: `scene_id`, `entity_id`. Optional `source_resource_id` (current or direct
parent), `operation_id` filter/precondition, expected scene/resource preconditions.
Without a source, enumerates direct parents. Returns versioned records per source
topology item, destination resource, operation ID and explicit uncertainty.
Primitives have no source parents and return an empty record list. Historical
resources not current must be queried by resolving their issued references;
there is no global operation-ID search endpoint.

All three tools are read-only: no scene mutation or allocation of scene versions.
There is no standalone reference registry; existing request/idempotency storage
may retain serialized read responses, including their reference values. Existing `face.inspect`/`edge.inspect` remain scoped opaque-ID
inspection of the **current** resource; they do not provide cross-edit identity.
MCP stdout remains JSON-RPC only. Setup generator for all four clients is unchanged.

## Feature DAG dependency integration

New `topology_guard` feature:

```json
{"kind":"topology_guard","input":"base","reference":{"...":"full issued reference"}}
```

It asserts the reference binds to that input feature's exact checked geometry,
then returns that same handle. This is a no-op assertion feature, **not a fake
fillet/chamfer**. Guard verification runs before cache reuse. An upstream parameter
change invalidates the reference; reconstruction returns
UNRESOLVED_TOPOLOGY_DEPENDENCY with feature ID/reason. No automatic semantic
rebind occurs. Existing feature IDs/signatures remain unchanged for existing
feature variants; unchanged independent nodes reuse resources. Failed rebuilds
leave accepted scene metadata/history/head untouched. General topology-consuming
modeling features remain future work; this guard is the explicit dependency
contract they can reuse. The 128-node cap is retained.

## Errors

- INVALID_TOPOLOGY_REFERENCE: malformed version/scope, wrong resource/hash/backend,
  topology kind/ID mismatch, foreign resource or missing lineage parent.
- STALE_TOPOLOGY_REFERENCE: supplied current resource precondition differs.
- SCENE_VERSION_CONFLICT: stale current scene precondition (also for reads).
- ENTITY_NOT_FOUND / SCENE_NOT_FOUND: entity or historical scene/version absent.
- TOPOLOGY_AMBIGUOUS / TOPOLOGY_NO_MATCH: unique-selection policy cannot be met.
- UNSUPPORTED_CAPABILITY: unavailable/unknown geometry predicate, convexity, etc.
- INVALID_ARGUMENT: invalid selector schema/units/range/tolerances, JSON shape.
- UNRESOLVED_TOPOLOGY_DEPENDENCY: feature topology guard no longer valid.
- TOPOLOGY_INVALID / GEOMETRY_KERNEL_FAILURE: bad payload/unsafe backend failure.

Kernel descriptor evaluation catches unwindable panics and returns structured
errors; this is not process isolation and cannot contain stack overflow/abort or
unbounded allocation. No known unsafe IncludeCurve path was enabled.

## Validation improvements

Retains PASS/WARN/FAIL/NOT_RUN/NOT_APPLICABLE/INCONCLUSIVE vocabulary. Added explicit
vertex-edge connectivity, wire closure, shell closure (checked reconstruction),
face-edge incidence and relative orientation (two opposing oriented face uses per
edge), zero-length straight-edge checks, and signed-area degeneracy checks for planar
faces with exclusively straight trim edges. New checks can make overall FAIL;
otherwise overall remains INCONCLUSIVE without complete geometric certification.
Connected **boundary shells** are checked, but counting material components versus
cavities is NOT_RUN. Curve/surface checks retain the existing safe subset. Curved
edge/face degeneracy, full UV consistency, outward orientation and self intersection
remain NOT_RUN. These are not inferred from structural closure. Exact mass/inertia
remain unsupported; existing mesh-integral estimates stay labeled estimates.

## Independent acceptance

Local OpenCascade 8.0.1.1.0, actual newly exported enclosure STEP:
read IFSelect_RetDone, one transferred root, one valid solid, 11 planar faces,
24 unique edges, 16 unique vertices, volume 47568.00000000001 mm³. Volume tolerance
0.001 mm³; bounds tolerance 1e-5 mm. Truck says structural PASS and geometric
INCONCLUSIVE; OCCT says validity PASS. This is additional format/geometry evidence,
not proof of Truck lineage/selection or universal CAD validity. Validator remains
test-only Python; Rust application runtime does not depend on OCCT/Python.
Raw report: `docs/benchmarks/topology-occt-2026-12-09.json`.

## Reproduction and benchmarks

```sh
cargo test --workspace --offline
cargo fmt --all -- --check
cargo check --workspace --offline
cargo clippy --workspace --all-targets --all-features --offline -- -D warnings
python scripts/check-vendor.py
npm --prefix viewer ci
npm --prefix viewer test
npm --prefix viewer run typecheck
npm --prefix viewer run build
git diff --exit-code -- viewer/bundle
cargo run -p splendor-operations --example topology_bench --offline
cargo run -p splendor-kernel-brep --example topology_schemas --offline
```

Canonical reference/lineage/selector schema snapshots are in `docs/schemas/`;
regression tests compare them with actual Rust-generated schemas. The example
emits all three schemas as one object; `$id` is added to snapshots as a schema
identifier only (no network request).

Single-sample Linux x86_64 Rust 1.99 debug baseline, progressively 0/1/2/4 rectangular
through-cuts, at 0.05 mm. This is instrumentation evidence, **not** a performance
claim or statistically robust median. Construction is excluded. Times in µs:

| Stage | 0 cuts | 1 cut | 2 cuts | 4 cuts |
|---|---:|---:|---:|---:|
| Topology items (v/e/f/shell) | 27 | 51 | 75 | 123 |
| Face / edge candidates | 6 / 12 | 10 / 24 | 14 / 36 | 22 / 60 |
| Enumeration | 970 | 2359 | 4231 | 7872 |
| Face selection | 958 | 2353 | 4284 | 7811 |
| Edge selection | 868 | 2283 | 4219 | 9610 |
| Adjacency selection | 925 | 2356 | 4226 | 8105 |
| Single-reference lineage | 1382 | 3493 | 5700 | 10547 |
| Geometry + reference persistence | 911 | 2079 | 3969 | 6737 |
| Reload + reference validation | 1695 | 4047 | 6850 | 12445 |

Feature benchmark is a separate fixed three-node DAG (not complexity-scaled with
the cut solid): all-reused 2618–2722 µs; changed upstream+descendant rebuilt,
unrelated reused 5534–6035 µs. Raw per-case records, candidate counts, changed/
reused node IDs and cumulative process VmHWM are in
`docs/benchmarks/topology-2026-12-09.json`. RSS is process high-water, not incremental
allocation or per-operation memory. CI emits a fresh topology benchmark artifact.

## Test scope and remaining gaps

Dedicated regressions cover box normals/areas/top-bottom-side selectors, broad and
unique queries, edge directions/lengths, vertex positions/adjacency, cylinder
planar/curved distinction and end face, subtraction/union unknown history, corrupt/
foreign/wrong-version references, serialization, deterministic repeated selection,
feature guard stale failure and unrelated reuse, engine close/reopen, stale
resource/scene preconditions, failed rebuild atomicity, real stdio discovery/query/
resolve/lineage and schema snapshot drift. Existing mesh/car/enclosure tests remain.

Remaining gaps: no backend geometry-transform map, genuine Boolean split/merge/
delete history, transitive lineage composition, arbitrary historical operation
search, exact curved descriptors, topology-consuming modifiers, world-coordinate
selector transformation, self-intersection certification, or cross-backend naming.
No entire semantic-topology catalog item is marked VERIFIED from these fixtures.

## Executed verification checkpoint

Implementation checkpoint `e43f8cda16133d97a3b06d84e7879c8ec05081c4` passed all four
GitHub jobs in [run 48508545527](https://github.com/Hemansh2633B/splendor/actions/runs/48508545527):
Rust format/check/tests/strict Clippy/vendor integrity, viewer tests/typecheck/
deterministic bundle, car eight-format/browser acceptance, and B-Rep independent
OCCT acceptance. Final-head CI is reported in the handoff, not inferred from this
checkpoint. A follow-up test strengthens multi-reference reload and full accepted
scene equality after failed guarded reconstruction.

Local executed commands (Rust 1.99, Linux; local build uses BFD linker):

- `cargo test --workspace --offline`: **37 passing**, no failed tests.
- `cargo clippy --workspace --all-targets --all-features --offline -- -D warnings`: passed.
- `cargo check --workspace --offline`, `cargo fmt --all -- --check`: passed.
- `cargo build --workspace --release --offline`: passed.
- `python scripts/check-vendor.py`: **177 packages passed**, no vendor edits.
- `npm --prefix viewer ci`, `npm --prefix viewer test` (**4 tests**),
  `npm --prefix viewer run typecheck`, `npm --prefix viewer run build`: passed.
- `git diff --exit-code -- viewer/bundle`: passed (deterministic bundle unchanged).
- `cargo run -p splendor-operations --example topology_bench --offline`: four
  fixture sizes completed, no failed stages. Cumulative process VmHWM at 0/1/2/4
  cuts: **11300/11860/12172/12864 KiB**, not per-stage memory usage.
- `cargo run -p splendor-kernel-brep --example topology_schemas --offline`: emitted
  canonical schemas; snapshot regression compares them with runtime Rust types.
- Fresh-directory `brep_enclosure`, artifact collector and test-only native OCCT
  validator executed successfully. Script needed a binding-compatible IsSame
  enumeration rather than the unavailable OCCT8 Python IndexedMap alias; this
  counts unique subshapes without confusing repeated oriented uses with edges.

Changed modules: core error codes; kernel topology-dependency error; B-Rep typed
models, descriptor/selector/resolve implementation, safe QA and feature guard;
operations routes/schemas; MCP catalog/stdio regression; new kernel/engine tests;
benchmark/schema examples; test-only OCCT script and CI artifact benchmark stage.
Documentation/schema snapshots and measured reports are additive. Scene/storage
formats, mesh/SDF implementations, viewer and MCP setup generator are unchanged.
