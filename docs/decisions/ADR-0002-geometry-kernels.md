# ADR-0002: Explicit representation boundaries and experimental kernels

- Status: Accepted, corrected after implementation inspection
- Date: 2026-12-09

## Decision

`GeometryKernel` separates mesh, B-Rep, and SDF payloads and capability reports.
The original dispatcher exposed only `ManifoldMeshKernel`. ADR-0005 now adds
an explicit experimental Truck adapter with real boundary topology; the legacy
recipe payload described below remains distinct.
It creates and inspects polygon solids and performs mesh union/difference/intersection.
An indexed topology audit checks boundaries, edge incidence, and degeneracy.
Manifold results are not exact analytic CAD solids.

`splendor-kernel-brep` is **EXPERIMENTAL**: its payload is an analytic primitive/CSG
recipe with descriptive surface metadata and tessellation through the mesh kernel.
It is NOT a complete trimmed boundary-representation implementation. Descriptors
are not proof of surviving faces after booleans. Persistent topology naming and
exact analytic boundary intersection capabilities MUST remain false. Exact analytic STEP export is unsupported. The separate mesh exchange writer
now emits experimental AP203 faceted STEP; see ADR-0004. A future B-Rep backend must provide real trimmed faces, edges,
vertices, intersection curves, and independent validity tests.

`splendor-kernel-sdf` is **EXPERIMENTAL**: it evaluates an implicit expression
AST and extracts a sampled isosurface. Boolean combinations and smooth blends
are implicit fields, not necessarily exact Euclidean signed distances. Grid
extraction is lossy, and no exact B-Rep topology is implied.

## Consequences

The representation tag is not a capability guarantee. Callers MUST inspect
capabilities and conversion loss. The legacy recipe and SDF remain unexposed; bounded genuine Truck B-Rep tools
are exposed experimentally under geometry.brep.* (ADR-0005). Tests cover narrow mesh, descriptor, and isosurface cases, not
universal robustness or exactness. The original aspirational claims about STEP,
persistent topology, fillets, and exact SDF distances are withdrawn.
