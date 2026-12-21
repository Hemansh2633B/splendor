# ADR-0006: Resource-scoped topology references and evidence-limited selection

Status: Accepted for bounded experimental implementation, 2026-12-09.

## Audit before implementation

Verified remote main: `781751168f28a5b132ffe9c45b489809d619fcea`.
The Arena branch fast-forwarded to that commit before code changes; the requested
branch name cannot be used because this session is restricted to its tracked branch.

Read Truck adapter, feature graph, legacy adapter, operations dispatcher, MCP
catalog, scene transforms, core errors/handles, compressed topology extraction,
storage publication and relevant regression/schema/documentation paths.

- `pack` generates random opaque IDs per compressed shell/vertex/edge/face.
  Payload SHA includes these names; reload keeps them. All backend transforms and
  booleans repack names. Scene placement leaves the immutable local resource alone.
- Compressed indices are private incidence, not public identities. Face loops are
  oriented uses. Stored parent resource IDs and invalidated IDs survive reload.
- Pinned Truck transverse Boolean API returns solids, not a public history map.
  Internal shared topology is not a durable cross-operation identity guarantee.
- Feature signatures hash backend/version/units/feature ID/parameters and parent
  signatures. Cache resources are loaded, checked and reused; candidate geometries
  are computed before attaching metadata. Limit remains 128 nodes.
- Dispatcher normalizes version/idempotency envelopes. Storage checks expected head
  inside a SQLite transaction. Unsuccessful candidates do not publish scene heads;
  immutable orphan blobs are possible. Read queries load accepted documents.
- MCP catalog delegates schemas and calls to operations; existing topology query
  enumerates local shell names/incidence without scene-scoped reference objects.
- Validation checks compressed extraction/closed manifoldness; safe surface/curve
  consistency only. Intersection and revolution paths are guarded out because of
  known upstream panic/recursion. Self intersection, outward orientation, full UV
  trims and degeneracy were NOT_RUN; overall INCONCLUSIVE unless a tested failure.

## Decision and plan

Add versioned typed references, descriptor/selector types and explicit outcomes
without changing schema-1 stored solids. References bind scene/entity/resource/hash/
backend/schema and resolution version. Validate the origin resource before resolving
against current geometry. Same immutable resource permits preserved identity;
changed geometry never receives a guessed mapping. Lineage is derived from immutable
parent records with stable resource-operation IDs and unknown correspondence for
edits; no pretend Truck history or inferred deletion/split/merge.

Implement deterministic semantic enumeration with explicit mm/mm²/radian tolerances,
unique/no-match errors and supported-predicate refusal. Descriptors and selectors are
local-resource coordinates; scene placement/version is separately explicit. Semantic
reselection offers candidates only and never mutates a reference into identity.
Add a feature guard dependency that fails on changed resources before publication.
Expose query/resolve/lineage through existing dispatcher/catalog and typed schemas.
Test persistence, failure and resource isolation and retain mesh/viewer/MCP setup.

## Consequences

No claim of solved persistent naming. Unknown history remains unknown even if a
semantic selector finds exactly one geometrically plausible candidate. Curved-face
area/bounds require separately qualified integration and must not masquerade as
exact polygon measurements. New models/schemas are additive; existing payloads
are never rewritten. Independent STEP validity does not validate correspondence.
