# Feature catalog and traceability

## Status legend

Every capability below is part of the requested target scope. **Current implementation evidence is tracked in [FEATURE_STATUS.md](FEATURE_STATUS.md).** Specifications below remain target requirements, not implementation claims. The phase column maps each requirement to the proposed roadmap:

- **P1** — first agent-to-model-to-viewer vertical slice;
- **P2** — robust parametric and spatial modeling;
- **P3** — mesh, materials, and asset pipeline;
- **P4** — QA automation, VLM critique, and candidate evaluation;
- **P5** — rigging, simulation, and manufacturing analysis;
- **P6** — advanced/research capabilities.

Some features span phases. A feature is complete only when its API, tests, diagnostics, and documentation are shipped.

## I. Headless runtime and agent execution architecture (1–12)

| # | Capability | Requirement / behavior | Phase |
|---:|---|---|---|
| 1 | Zero-GUI headless core | Run as daemon, CLI, or container service; geometry construction must not require viewport rendering. | P1 |
| 2 | Native MCP and tool-call server | Expose modeling, validation, and rendering through deterministic, schema-described MCP/JSON-RPC tools. | P1 |
| 3 | Copy-on-write state snapshots | Branch scene metadata and references efficiently; publish measured snapshot latency rather than guarantee sub-millisecond behavior for all scene sizes. | P2 |
| 4 | DAG scene version tree | Support branches, merges, cherry-picks, diffs, and independent candidate exploration. | P1–P2 |
| 5 | Deterministic replay log | Record atomic geometry mutations, stable operation IDs, inputs, seeds, backend versions, and replay outcome. | P1 |
| 6 | Parallel multi-agent scene locking | Allow agents to work on scoped, separate subassemblies with explicit conflict detection. | P2 |
| 7 | Token-compressed scene serialization | Serialize selected semantic hierarchy and attributes compactly for bounded LLM context. | P1 |
| 8 | Asynchronous batch job queue | Schedule expensive booleans, simulations, bakes, and renders; expose job state/progress and optional callbacks. | P1 |
| 9 | Resource and compute guardrails | Enforce per-task limits for geometry complexity, memory, render depth, output size, and time. | P1 |
| 10 | Deterministic seed control | Store global/per-node seeds for repeatable procedural generation. | P1 |
| 11 | Sandbox isolation | Run untrusted procedural code in restricted WebAssembly or micro-VM environments. | P1–P2 |
| 12 | Streaming delta updates | Emit compact committed state changes and sequence IDs instead of retransmitting the full scene. | P2 |

## II. Machine-native geometry kernels (13–26)

| # | Capability | Requirement / behavior | Phase |
|---:|---|---|---|
| 13 | Hybrid B-Rep + mesh + SDF kernel | Preserve exact CAD, polygon mesh, and implicit representations in a unified semantic scene; conversions must disclose loss. | P1–P2 |
| 14 | Exact boolean engine | Robust union, subtract, and intersect with tolerance diagnostics and rollback on failure. | P1 basic; P2 robust |
| 15 | Implicit SDF blending and smooth union | Support volumetric blending for organic transitions, fillets, and weld-like unions. | P6 |
| 16 | Parametric sketch and constraint solver | Solve tangent, concentric, parallel, symmetric, equal-length, dimensional, and related constraints. | P2 |
| 17 | Procedural node-graph compiler | Compile typed JSON/text DAGs for procedural geometry such as architecture, terrain, mechanisms, and plants. | P2 |
| 18 | Neural 3D latent-to-mesh bridge | Import supported neural outputs, SDFs, and Gaussian splats into editable representations with conversion metadata. | P6 |
| 19 | Feature-history auto-reconstruction | Infer editable feature trees from imported triangle meshes where inference is reliable; report ambiguity. | P6 |
| 20 | Analytic curve and surface sweeps | Implement loft, sweep, revolve, and multi-rail generation with declared continuity/tolerance results. | P2 |
| 21 | Volumetric voxel remesher | Support sparse voxel remeshing for complex watertight assemblies. | P6 |
| 22 | Subdivision surface engine | Support Catmull-Clark and Loop subdivision with crease controls. | P3 |
| 23 | Deformation lattice and cage modifiers | Provide parameterized free-form deformation, bend, twist, taper, and spline-wrap operators. | P3 |
| 24 | Shelling and wall-thickness offsetter | Offset solids/surfaces with self-intersection checks and failure diagnostics. | P2 |
| 25 | Pattern and array generators | Generate linear, radial, spline-driven, and Poisson-disk patterns with collision-aware culling. | P2–P3 |
| 26 | Non-destructive modifier stack | Preserve parameterized bevel, boolean, mirror, and array operations until explicit bake. | P2 |

## III. Spatial reasoning and semantic addressing (27–38)

| # | Capability | Requirement / behavior | Phase |
|---:|---|---|---|
| 27 | Semantic topological query language | Select parts/faces/edges through typed predicates such as normal, area, convexity, and tags. | P2 |
| 28 | Relative spatial placement verbs | Provide place-on-top, flush-align, center-inside, mount-against, and offset-from operations. | P2 |
| 29 | Socket and mate connectors | Define named 6-DoF frames for components, ports, and attachment points; solve alignment. | P2 |
| 30 | Automatic grounding and contact solver | Move objects into true surface contact along declared gravity/contact directions. | P2 |
| 31 | Bounding-box and OBB inference | Compute local/world AABBs, OBBs, principal axes, and clearance envelopes. | P1–P2 |
| 32 | Spatial occlusion and line-of-sight | Evaluate visibility, obstruction, and clearance of motion or sight paths. | P2 |
| 33 | Symmetry and mirror-plane detection | Detect bilateral/radial symmetry and propagate edits through explicit symmetry constraints. | P2 |
| 34 | Semantic part auto-tagging | Classify and label subassemblies/features such as handles, hinges, supports, and holes. | P2–P4 |
| 35 | Dimensional proportion rules engine | Check domain ratios and constraints such as clearances, ergonomic dimensions, and minimum thickness. | P2–P5 |
| 36 | Room/scene layout graph solver | Solve floorplan/scene packing constraints including zones, snapping, and non-overlap. | P2 |
| 37 | Coordinate frame normalization | Normalize units, handedness, and up-axis conventions during imports with explicit transforms. | P1 |
| 38 | Proximity and clearance field queries | Compute minimum distance between selected components and return locations/uncertainty. | P2 |

## IV. Automated mesh optimization, UVs, and baking (39–50)

| # | Capability | Requirement / behavior | Phase |
|---:|---|---|---|
| 39 | Quad-dominant auto-retopology | Generate edge-flow-aligned quad topology from supported source meshes; provide quality metrics. | P6 |
| 40 | Feature-preserving decimation | Meet triangle targets while protecting sharp edges, silhouette, and UV boundaries. | P3 |
| 41 | Automated UV unwrap and island packing | Generate UV layouts with configurable distortion, padding, and texel density. | P3 |
| 42 | Multi-UDIM allocation | Allocate surface regions to UDIM tiles according to area and resolution policy. | P3 |
| 43 | Automated LOD chain generator | Generate LOD0–LOD4 or configured levels with screen-size thresholds and silhouette checks. | P3 |
| 44 | High-to-low poly map baker | Bake normal, AO, curvature, thickness, position, and world-normal maps in headless jobs. | P3 |
| 45 | Manifold and watertight auto-repair | Detect and repair supported holes, internal faces, duplicate vertices, and winding defects. | P3 |
| 46 | Sliver and degenerate triangle eliminator | Remove zero-area and poorly conditioned triangles while preserving documented geometry tolerances. | P3 |
| 47 | Vertex normal and smoothing solver | Generate weighted normals and sharp-edge splits from configured angle/crease policies. | P3 |
| 48 | Mesh instancing deduplicator | Identify repeated geometry and replace eligible copies with instances. | P3 |
| 49 | Cage and collision hull generator | Generate convex decomposition and primitive collision proxies for supported assets. | P3 |
| 50 | Texel density equalizer | Normalize texture resolution across parts using declared target density and platform budget. | P3 |

## V. Procedural materials, shaders, and lighting (51–62)

| # | Capability | Requirement / behavior | Phase |
|---:|---|---|---|
| 51 | Semantic PBR material synthesizer | Map physical descriptors such as anodized aluminum or weathered wood to explicit PBR parameters. | P3 |
| 52 | Curvature and AO-driven edge wear | Generate configurable edge wear, cavity dirt, dust, and rust using baked masks. | P3 |
| 53 | Triplanar and box projection | Apply seamless projection mapping before or without UV unwrap where supported. | P3 |
| 54 | Substance/MaterialX graph compiler | Exchange supported material graphs and compile to renderer-compatible outputs. | P3 |
| 55 | Procedural texture generator | Generate tileable albedo, roughness, metallic, height, and subsurface maps with seeds. | P3 |
| 56 | Physical optical and emissive presets | Provide IOR, blackbody temperature, and photometric profile parameters with units. | P3 |
| 57 | Three-point and IBL studio rigging | Generate calibrated diagnostic lighting environments for visual comparison. | P1 basic; P3 full |
| 58 | Color harmony and contrast validator | Flag implausible or out-of-policy albedo ranges using configurable material profiles. | P3 |
| 59 | Subsurface and thin-film presets | Provide supported shader profiles for translucent and iridescent materials. | P3 |
| 60 | Decal and trim-sheet projector | Project labels, serial markings, panel lines, and surface detail onto target geometry. | P3 |
| 61 | Weathering and aging parameter | Use a normalized aging parameter to coordinate roughness, chipping, fading, and dirt. | P3 |
| 62 | Texture atlas packer | Combine compatible materials into atlases to reduce draw calls. | P3 |

## VI. Rigging, articulation, and physics simulation (63–74)

| # | Capability | Requirement / behavior | Phase |
|---:|---|---|---|
| 63 | Automated kinematic joint inference | Infer candidate hinges, sliders, ball joints, and gears; expose confidence and editable definitions. | P5 |
| 64 | Auto-skeleton and skin-weight solver | Generate supported character/mechanical skeletons and geodesic or alternative weights. | P5 |
| 65 | Inverse kinematics and constraint rigging | Configure pole targets, look-at constraints, and joint rotation limits. | P5 |
| 66 | Rigid-body and center-of-mass stability solver | Analyze center of mass, support polygon, and tipping under declared assumptions. | P5 |
| 67 | Kinematic motion and clearance sweeper | Sweep joints through motion ranges and report self/inter-part collisions. | P5 |
| 68 | FEA stress linter | Run supported structural checks and identify stress/thickness concerns with full solver assumptions. | P5 |
| 69 | Cloth and soft-body drape solver | Simulate supported cloth, cushions, cables, and flexible bodies. | P5 |
| 70 | 3D printability / DFM analyzer | Check overhang, wall thickness, trapped volumes, draft, and selected manufacturing profile. | P5 |
| 71 | Mass, volume, and inertia calculator | Calculate physical properties only when units, material density, and geometry prerequisites are met. | P5 |
| 72 | Fluid/airflow bounding volume check | Validate supported enclosed volumes and ducts; full CFD remains a separate integration. | P5 |
| 73 | Spring and mechanism motion previewer | Generate keyframe previews of articulated mechanisms with constraint data. | P5 |
| 74 | Ragdoll and physics collider auto-rigging | Bind collision primitives to supported skeletal bones and expose proxy quality. | P5 |

## VII. Automated QA and self-critique loops (75–86)

| # | Capability | Requirement / behavior | Phase |
|---:|---|---|---|
| 75 | Geometric linter and compiler diagnostics | Return JSON diagnostics for topology, normals, wall thickness, and geometry validity. | P1 |
| 76 | Volumetric intersection/clipping detector | Detect and measure unintended overlap between components when supported by their representations. | P2 |
| 77 | Floating component detector | Identify parts lacking contact, support, or valid parent connector, with exceptions for intended free bodies. | P2 |
| 78 | Multi-angle diagnostic contact sheets | Render synchronized orthographic and perspective views for VLM/agent inspection. | P1–P4 |
| 79 | False-color diagnostic passes | Provide wireframe, normals, UV checker, thickness, and collision overlays. | P3–P4 |
| 80 | VLM self-critique and defect localization | Convert image inspections into structured findings with view, coordinates, entity, and confidence. | P4 |
| 81 | Prompt-to-geometry alignment scorer | Compare requirement features against scene evidence and report coverage, ambiguity, and confidence. | P4 |
| 82 | Scale and metric sanity checker | Compare dimensions to declared constraints or semantic priors; explain uncertain assumptions. | P2–P4 |
| 83 | Polygon and draw-call budget enforcer | Enforce target platform budgets and trigger configurable optimization proposals. | P3 |
| 84 | Candidate tournament and ranking engine | Generate/evaluate N branches, apply hard gates, score candidates, and retain evidence. | P4 |
| 85 | Regression test suite for 3D assets | Run geometric, dimensional, kinematic, and semantic assertions after changes. | P2–P4 |
| 86 | Self-healing retry loop | Roll back failed operations, try bounded alternatives, and preserve the original branch. | P4 |

## VIII. Human review-later handoff and inspection suite (87–105)

| # | Capability | Requirement / behavior | Phase |
|---:|---|---|---|
| 87 | Executive AI build report | Summarize requirements, dimensions, assumptions, decisions, exports, and QA outcomes. | P4 |
| 88 | Uncertainty and risk heatmap | Highlight faces/parts with low confidence, tight tolerance, unresolved input, or high risk. | P4 |
| 89 | Interactive zero-install web review bundle | Export a self-contained review package and open it in the local browser viewer. | P1 |
| 90 | 360-degree turntable and exploded-view videos | Generate review animations in MP4/WebM or another declared supported format. | P3 |
| 91 | Interactive cross-section slicer | Let reviewers inspect internals using axis-aligned and arbitrary clipping planes. | P1–P3 |
| 92 | 3D spatial pins and markup | Attach natural-language feedback to a world-space point and optional part/topology reference. | P1 |
| 93 | Pin-to-AI targeted revision loop | Translate annotations into scoped agent tasks that preserve untouched geometry. | P2–P4 |
| 94 | Side-by-side visual and geometric diff | Compare versions with added/removed/shifted entities and geometric delta overlays. | P2–P4 |
| 95 | Automated 2D engineering blueprints | Generate orthographic drawings with dimensions, callouts, and supported tolerances. | P2–P5 |
| 96 | BOM and part tree exporter | Export part inventory, quantities, dimensions, volumes, and materials as CSV/JSON. | P2 |
| 97 | Provenance and decision audit trail | Link parts and operations to requirements, inputs, parameters, backend, and concise rationale. | P1–P4 |
| 98 | Multi-format packaging | Package supported OpenUSD, glTF/GLB, STEP/IGES, FBX, and STL/3MF outputs with explicit capability reporting. | P2–P5 |
| 99 | Engine-ready prefab packaging | Package meshes, collision hulls, LODs, and PBR materials for supported Unity/Unreal/Godot workflows. | P3 |
| 100 | Checklist-driven human sign-off gate | Record required reviewer checks for dimensions, fit, appearance, and output policy. | P1–P4 |
| 101 | Reference overlay comparison | Display source concept art, photo, or blueprint with adjustable opacity and alignment metadata. | P1–P3 |
| 102 | Scale-reference ghost props | Toggle human/hand or generic metric scale references without implying the reference is a measurement standard. | P1 |
| 103 | Lighting and environment stress tester | Toggle studio, sunlight, night, and engine-preview conditions to expose material/render issues. | P3 |
| 104 | Automated changelog generator | Summarize semantic and visual changes between review rounds with before/after evidence. | P2–P4 |
| 105 | Approval lock and immutable release hash | Lock a reviewed release and hash its scene, reports, and export artifacts for downstream use. | P1–P4 |

## 10. Cross-cutting capabilities added by this specification

The following requirements are not separate entries in the supplied 105-item list, but are necessary to make the system reliable:

- stable entity and operation IDs;
- versioned formal schemas and capability negotiation;
- explicit units, coordinate handedness, and frame conventions;
- idempotency and optimistic concurrency;
- error taxonomy and job cancellation;
- import validation and archive/path safety;
- local viewer same-origin and loopback protections;
- format round-trip tests and artifact hashes;
- backend capability/version reporting;
- structured evidence and limitations for visual/physics assessments.

These are foundational constraints, not optional polish.
