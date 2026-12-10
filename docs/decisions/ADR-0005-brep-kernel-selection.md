# ADR-0005: Truck boundary-topology adapter, with bounded experimental claims

- Date: 2026-12-09
- Status: Accepted for experimental integration, not production CAD qualification
- Evidence: [BREP_KERNEL_EVALUATION.md](../BREP_KERNEL_EVALUATION.md)

## Decision before adapter implementation

Use the Apache-2.0 Truck source pinned to modeling-v0.6.0 commit
`487292c3686c4efd4b4c01acef9ff86136f6f630`, with its geometry/topology/shapeops/
meshalgo/stepio components, for a bounded Rust adapter. The executed source probe
constructs actual boundary solids and subtracts the enclosure interior without
Manifold. Do not replace the existing mesh backend.

BREP_kernel's custom modification-submission/copyright-assignment terms are
unresolved; it is not selected or redistributed. ogeom's LGPL static-linking/
relinking distribution obligations are not resolved for this project; it is not
selected or redistributed. Their blocked offline builds are not evidence of
geometric inferiority. No complete new CAD kernel will be written.

## Representation and persistence

Introduce a distinct, versioned topology-bearing payload, not a reinterpretation
of existing `BrepNode` recipe data. Store Truck compressed vertices, edge curves,
oriented edge uses/wires, surface-bounded faces, shells and solids. Serialization
indices are internal connectivity, never public topology identifiers. Reconstruct
and validate connectivity before using payloads; check schema/backend identity
and content hash. Preserve older recipe compatibility without claiming it is
true B-Rep. JSON blobs and existing immutable scene publication are reused.

Backend objects are reconstructed from persisted topology, not cached process
pointers. Public face/edge IDs are persisted with the solid. Across a boolean
all input topology references are conservatively invalidated unless an actual
backend history mapping exists. Similarity is not an identity proof. Split and
merge lineage must be reported unknown rather than guessed.

## Capabilities and numerical policy

Expose only working tools. Route operations explicitly by representation/backend;
never retry a failed B-Rep operation as a mesh operation. Unsupported conversions,
fillets and sweeps return UNSUPPORTED_CAPABILITY. Display/export tessellation
records source/target, backend, method, requested tolerance and loss. Numerical
B-Rep is not symbolic exact arithmetic; intersection curves can be tolerance-fit.

Mass properties derived from a tessellated boundary are estimates and must be
labeled as such, not exposed as exact solid integration. Closure/manifold checks
do not prove self-intersection absence or valid trims. Intersection-curve
geometric validation is INCONCLUSIVE: the upstream routine has a reproduced
unimplemented panic. Guard upstream panic boundaries, preserve the accepted
scene on refusal, and keep resource/process isolation as explicit remaining work.

## STEP and rollout boundary

Native Truck STEP output is separate from existing faceted mesh STEP. Do not
route B-Rep STEP requests through the mesh writer. Surface/topology content and
loss/limitations must be stated. Initial independent OCCT transfer recovers
geometry but reports unresolved references; no conformance/solid round-trip
certification is claimed. The initial warnings have since been diagnosed and fixed in the pinned writer;
the planar enclosure passes independent OCCT solid validity/volume/bounds checks.
Native import is deferred until parser and round-trip
checks execute successfully. No advertised import tool before then.

Feature-history DAG reconstruction, robust persistent naming, full analytic
surface-type preservation, exact mass/inertia, fillets, general sweep and complete
CAD QA remain future acceptance work, not inferred from a successful enclosure.
The overall requested milestone remains IN_PROGRESS until all its acceptance
criteria have executable evidence.
