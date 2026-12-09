# Quality assurance, diagnostics, and export

For current GLB/STL/OBJ and experimental STEP/IGES/3MF/FBX/USDA profiles, file locations, units, and losses, see [FILE_FORMATS.md](FILE_FORMATS.md). The format table below describes target scope; it is not a support matrix.


> Target specification. Current shipped behavior, executed tests, and gaps are documented in [IMPLEMENTATION.md](IMPLEMENTATION.md).


## 1. QA contract

Quality assurance is a machine-readable pipeline, not a single pass/fail score. Each check reports its method, input scene version, prerequisites, tolerances, backend version, result, affected entities, and limitations.

Allowed result states:

- PASS — the check ran and met the configured criterion.
- WARN — the check ran but found a non-blocking issue or uncertain result.
- FAIL — the check ran and violated a required criterion.
- NOT_RUN — the check was not executed.
- NOT_APPLICABLE — the check does not apply to this representation or task.
- INCONCLUSIVE — available evidence is insufficient to determine the result.

A missing check must never be presented as a pass.

## 2. Geometric validation

The baseline geometry linter should inspect, where relevant:

- non-manifold edges and vertices;
- open boundaries and watertightness;
- inconsistent or inverted normals;
- duplicate vertices/faces and internal faces;
- zero-area or degenerate triangles;
- self-intersections and invalid shells;
- coplanar/sliver boolean artifacts;
- zero-thickness and minimum-thickness regions;
- invalid B-Rep topology and tolerance failures;
- intersecting or unintentionally overlapping parts;
- disconnected or unsupported components;
- floating parts and unsatisfied connectors.

Every finding includes a stable finding ID, entity ID, location or affected topology reference, measured value, expected range, tolerance, severity, and repair hints where possible.

## 3. Spatial and physical checks

Spatial checks include bounds, oriented bounds, dimensions, clearance, contact, occlusion, line-of-sight, center of mass, support polygon, and symmetry.

Physical checks require explicit assumptions. Mass requires density and valid volume. Stability depends on gravity, support contact, and load assumptions. Kinematic collision checks need joint limits and motion paths. FEA requires material properties, loads, constraints, and mesh-quality prerequisites. A fast heuristic must be labelled a heuristic and must not be marketed as certified engineering analysis.

## 4. Manufacturing and asset checks

3D printing / DFM checks may include overhang angle, minimum wall thickness, trapped volume, drainage, part orientation, support needs, and mold draft. These findings are dependent on process profiles and should report the selected printer/material/process profile.

Real-time asset checks include polygon and draw-call budgets, LOD continuity, texture sizes, UV overlap, texel density, collision hull quality, and material compatibility. Export validation checks that output files can be reopened and that hierarchy, units, materials, and transforms survive within documented tolerances.

## 5. Visual and prompt alignment

Diagnostic renders should include synchronized front, back, left, right, top, bottom, and isometric views. Additional passes may include wireframe, normals, UV checker, ambient occlusion, curvature, thickness, collision overlap, and semantic labels.

A VLM critic may return a localized defect proposal with:
- target entity and scene version;
- image/view and projection metadata;
- normalized image coordinates and/or world-space estimate;
- defect category and description;
- confidence and evidence;
- proposed repair operation;
- expected side effects.

Visual prompt-alignment scores are evidence for review, not geometric proof. A feature can be visually plausible but structurally absent, occluded, or dimensionally incorrect. Every requested feature should map to an explicit requirement record and, where practical, a geometric or semantic assertion.

## 6. Candidate tournament

When multiple candidate branches are generated, evaluate them against a declared rubric. Keep raw metrics separate from weighted scores. Example dimensions:

- requirement coverage;
- dimensional and constraint compliance;
- topology validity;
- spatial fit and clearance;
- material/UV/render quality;
- physical or manufacturing checks, if applicable;
- resource and asset budgets;
- visual alignment and reviewer feedback.

The scoring profile, weights, hard gates, model/version, and raw measurements must accompany the ranking. A hard-gate failure cannot be hidden by a high aesthetic score.

## 7. Self-healing and repair

A repair loop must:
1. capture a scene snapshot;
2. identify the failing finding and its version;
3. generate one or more bounded repair candidates;
4. apply each candidate on a separate branch;
5. rerun the relevant checks and regression suite;
6. compare side effects and preserve the best valid branch;
7. return a concise explanation of changes and remaining uncertainty.

Never run an unbounded retry loop. Each repair task has a maximum attempt count, wall-clock limit, compute budget, and rollback point. The engine must preserve the original branch when repairs fail.

## 8. Reports

The executive build report is generated from structured data and contains:
- source requirements and coverage;
- scene and branch/version identifiers;
- part inventory and key dimensions;
- inferred values and assumptions;
- geometry and spatial QA;
- diagnostics and representative views;
- warnings, inconclusive checks, and risk hotspots;
- exports and hashes;
- operation provenance and backend versions;
- release status and approval state.

Do not include hidden model reasoning. Include concise, auditable decisions, explicit assumptions, measured outputs, and links to operations.

## 9. Export formats

| Format | Intended use | Important caveat |
|---|---|---|
| GLB / glTF | Browser review, real-time display, web/game assets | Tessellated polygon representation; not a full exact CAD history |
| OpenUSD | Scene composition, hierarchy, instances, materials, interchange | Feature support varies by importer/exporter |
| STEP | Exact CAD solids and surfaces where kernel supports it | Verify topology and units after round-trip |
| IGES | Legacy CAD surface/curve exchange | Surface sewing and topology may need repair |
| STL | Simple triangle-mesh fabrication | No standard material or unit metadata |
| 3MF | Additive manufacturing with richer metadata | Consumer support varies |
| FBX | Animation and DCC/game interchange | Feature support depends on target application |
| Engine package | Unity, Unreal, or Godot delivery | Requires engine-specific validation |

Every export is tied to a specific scene version. The exporter must state which features were preserved, converted, omitted, or approximated. An export succeeds only after format validation and hash generation.

## 10. Release gate

A model may be marked READY_FOR_REVIEW, CONDITIONALLY_READY, or APPROVED only under a declared policy. Approval is a reviewer or authorized workflow decision, not an automatic consequence of rendering or a VLM score. An immutable release record includes source version, export hashes, QA report hash, approval identity/time, and release policy version.
