# 105-feature implementation status

Updated 2026-12-21. No whole catalog capability is marked VERIFIED: narrow tests do not establish the entire feature requirement. See [implementation boundary and executed gates](IMPLEMENTATION.md). Allowed statuses: NOT_STARTED, IN_PROGRESS, EXPERIMENTAL, IMPLEMENTED, VERIFIED, DEFERRED, BLOCKED.

| # | Capability | Status | Evidence / limitation |
|---:|---|---|---|
| 1 | Zero-GUI headless core | EXPERIMENTAL | Rust CLI/server and headless enclosure acceptance test. |
| 2 | Native MCP and tool-call server | EXPERIMENTAL | rmcp stdio handshake, annotation retrieval and catalog parity tested; tool arguments are strictly validated at runtime. |
| 3 | Copy-on-write state snapshots | EXPERIMENTAL | Immutable SQLite versions; whole-document serialization, not structural copy-on-write. |
| 4 | DAG scene version tree | EXPERIMENTAL | Scene diff/merge library and immutable versions; merge/cherry-pick transport absent. |
| 5 | Deterministic replay log | EXPERIMENTAL | Operation log recorded; deterministic replay runner absent. |
| 6 | Parallel multi-agent scene locking | EXPERIMENTAL | Lease data model exists; dispatcher lock enforcement incomplete. |
| 7 | Token-compressed scene serialization | EXPERIMENTAL | Compact serializer library exists; no bounded context tool. |
| 8 | Asynchronous batch job queue | EXPERIMENTAL | Bounded queue with heartbeats, abandonment detection and cross-process cancel; only QA runs as a job. |
| 9 | Resource and compute guardrails | EXPERIMENTAL | Body/segment/entity/polygon, coordinate, request, artifact and job-queue limits; hard memory isolation absent. |
| 10 | Deterministic seed control | EXPERIMENTAL | Seed recorded; no general procedural seed system. |
| 11 | Sandbox isolation | NOT_STARTED | No implemented acceptance path. |
| 12 | Streaming delta updates | NOT_STARTED | No implemented acceptance path. |
| 13 | Hybrid B-Rep + mesh + SDF kernel | EXPERIMENTAL | Truck boundary solids added alongside legacy CSG recipes, Manifold and implicit SDF; native interchange/QA remain bounded. |
| 14 | Exact boolean engine | EXPERIMENTAL | Manifold mesh and Truck transverse B-Rep booleans tested; not robust universal exact CAD. |
| 15 | Implicit SDF blending and smooth union | EXPERIMENTAL | Implicit blend library test; no production tool. |
| 16 | Parametric sketch and constraint solver | NOT_STARTED | No implemented acceptance path. |
| 17 | Procedural node-graph compiler | NOT_STARTED | No implemented acceptance path. |
| 18 | Neural 3D latent-to-mesh bridge | NOT_STARTED | No implemented acceptance path. |
| 19 | Feature-history auto-reconstruction | NOT_STARTED | No implemented acceptance path. |
| 20 | Analytic curve and surface sweeps | EXPERIMENTAL | Truck convex-profile extrusion and bounded full revolution tested; `geometry.loft` skins cross-sections into a tessellated mesh solid (not analytic surfaces). No sweep or surface-continuity contract. |
| 21 | Volumetric voxel remesher | NOT_STARTED | No implemented acceptance path. |
| 22 | Subdivision surface engine | NOT_STARTED | No implemented acceptance path. |
| 23 | Deformation lattice and cage modifiers | NOT_STARTED | No implemented acceptance path. |
| 24 | Shelling and wall-thickness offsetter | EXPERIMENTAL | Limited shell library; no general offset robustness proof. |
| 25 | Pattern and array generators | NOT_STARTED | No implemented acceptance path. |
| 26 | Non-destructive modifier stack | EXPERIMENTAL | Bounded B-Rep feature DAG rebuild/reuse with atomic candidate publication tested; materials/general modifier reconstruction unfinished. |
| 27 | Semantic topological query language | EXPERIMENTAL | Versioned resource/hash-scoped references, deterministic typed selectors and resolve/lineage MCP tools tested; same-resource identity proven, Boolean split/merge history unknown. See TOPOLOGY_IDENTITY.md. |
| 28 | Relative spatial placement verbs | EXPERIMENTAL | AABB placement library; no transport. |
| 29 | Socket and mate connectors | EXPERIMENTAL | Connector frames represented; mate solver absent. |
| 30 | Automatic grounding and contact solver | NOT_STARTED | No implemented acceptance path. |
| 31 | Bounding-box and OBB inference | EXPERIMENTAL | Local/world AABB only; OBB absent. |
| 32 | Spatial occlusion and line-of-sight | NOT_STARTED | No implemented acceptance path. |
| 33 | Symmetry and mirror-plane detection | NOT_STARTED | No implemented acceptance path. |
| 34 | Semantic part auto-tagging | NOT_STARTED | No implemented acceptance path. |
| 35 | Dimensional proportion rules engine | NOT_STARTED | No implemented acceptance path. |
| 36 | Room/scene layout graph solver | NOT_STARTED | No implemented acceptance path. |
| 37 | Coordinate frame normalization | EXPERIMENTAL | Units/frame primitives and GLB basis conversion; import normalization absent. |
| 38 | Proximity and clearance field queries | EXPERIMENTAL | Mesh clearance library; no exposed query tool. |
| 39 | Quad-dominant auto-retopology | NOT_STARTED | No implemented acceptance path. |
| 40 | Feature-preserving decimation | EXPERIMENTAL | Simplification library only; acceptance policies not tested. |
| 41 | Automated UV unwrap and island packing | EXPERIMENTAL | Basic generated UVs, not unwrap/packing. |
| 42 | Multi-UDIM allocation | NOT_STARTED | No implemented acceptance path. |
| 43 | Automated LOD chain generator | NOT_STARTED | No implemented acceptance path. |
| 44 | High-to-low poly map baker | NOT_STARTED | No implemented acceptance path. |
| 45 | Manifold and watertight auto-repair | EXPERIMENTAL | Mesh repair helper; no broad repair acceptance tests. |
| 46 | Sliver and degenerate triangle eliminator | EXPERIMENTAL | Degenerate topology detection; complete elimination policy unfinished. |
| 47 | Vertex normal and smoothing solver | NOT_STARTED | No implemented acceptance path. |
| 48 | Mesh instancing deduplicator | NOT_STARTED | No implemented acceptance path. |
| 49 | Cage and collision hull generator | NOT_STARTED | No implemented acceptance path. |
| 50 | Texel density equalizer | NOT_STARTED | No implemented acceptance path. |
| 51 | Semantic PBR material synthesizer | EXPERIMENTAL | PBR factors and presets; no full material pipeline. |
| 52 | Curvature and AO-driven edge wear | NOT_STARTED | No implemented acceptance path. |
| 53 | Triplanar and box projection | NOT_STARTED | No implemented acceptance path. |
| 54 | Substance/MaterialX graph compiler | NOT_STARTED | No implemented acceptance path. |
| 55 | Procedural texture generator | NOT_STARTED | No implemented acceptance path. |
| 56 | Physical optical and emissive presets | NOT_STARTED | No implemented acceptance path. |
| 57 | Three-point and IBL studio rigging | NOT_STARTED | No implemented acceptance path. |
| 58 | Color harmony and contrast validator | NOT_STARTED | No implemented acceptance path. |
| 59 | Subsurface and thin-film presets | NOT_STARTED | No implemented acceptance path. |
| 60 | Decal and trim-sheet projector | NOT_STARTED | No implemented acceptance path. |
| 61 | Weathering and aging parameter | NOT_STARTED | No implemented acceptance path. |
| 62 | Texture atlas packer | NOT_STARTED | No implemented acceptance path. |
| 63 | Automated kinematic joint inference | NOT_STARTED | No implemented acceptance path. |
| 64 | Auto-skeleton and skin-weight solver | NOT_STARTED | No implemented acceptance path. |
| 65 | Inverse kinematics and constraint rigging | NOT_STARTED | No implemented acceptance path. |
| 66 | Rigid-body and center-of-mass stability solver | NOT_STARTED | No implemented acceptance path. |
| 67 | Kinematic motion and clearance sweeper | NOT_STARTED | No implemented acceptance path. |
| 68 | FEA stress linter | NOT_STARTED | No implemented acceptance path. |
| 69 | Cloth and soft-body drape solver | NOT_STARTED | No implemented acceptance path. |
| 70 | 3D printability / DFM analyzer | NOT_STARTED | No implemented acceptance path. |
| 71 | Mass, volume, and inertia calculator | NOT_STARTED | No implemented acceptance path. |
| 72 | Fluid/airflow bounding volume check | NOT_STARTED | No implemented acceptance path. |
| 73 | Spring and mechanism motion previewer | NOT_STARTED | No implemented acceptance path. |
| 74 | Ragdoll and physics collider auto-rigging | NOT_STARTED | No implemented acceptance path. |
| 75 | Geometric linter and compiler diagnostics | EXPERIMENTAL | Topology checks and explicit NOT_RUN manufacturing checks; no full wall-thickness validation. |
| 76 | Volumetric intersection/clipping detector | EXPERIMENTAL | Mesh intersection QA (open meshes are INCONCLUSIVE); no contact proof. |
| 77 | Floating component detector | EXPERIMENTAL | AABB support heuristic only. |
| 78 | Multi-angle diagnostic contact sheets | EXPERIMENTAL | Deterministic SVG contact sheet; no perspective/PNG acceptance test. |
| 79 | False-color diagnostic passes | EXPERIMENTAL | Wireframe only, no full diagnostic pass suite. |
| 80 | VLM self-critique and defect localization | NOT_STARTED | No implemented acceptance path. |
| 81 | Prompt-to-geometry alignment scorer | NOT_STARTED | No implemented acceptance path. |
| 82 | Scale and metric sanity checker | EXPERIMENTAL | Bounding extent checks only. |
| 83 | Polygon and draw-call budget enforcer | EXPERIMENTAL | Polygon caps; no draw-call optimization. |
| 84 | Candidate tournament and ranking engine | NOT_STARTED | No implemented acceptance path. |
| 85 | Regression test suite for 3D assets | EXPERIMENTAL | Enclosure and kernel regression tests, not general asset assertion API. |
| 86 | Self-healing retry loop | EXPERIMENTAL | Repair proposals only; no bounded execution. |
| 87 | Executive AI build report | EXPERIMENTAL | QA manifest and checkpoint report; no executive report generator. |
| 88 | Uncertainty and risk heatmap | NOT_STARTED | No implemented acceptance path. |
| 89 | Interactive zero-install web review bundle | EXPERIMENTAL | Local bundle/server implemented; browser automation blocked. |
| 90 | 360-degree turntable and exploded-view videos | NOT_STARTED | No implemented acceptance path. |
| 91 | Interactive cross-section slicer | EXPERIMENTAL | Z-axis clipping, perspective/orthographic cameras; arbitrary slicing absent. Browser acceptance blocked. |
| 92 | 3D spatial pins and markup | EXPERIMENTAL | Annotation persistence and MCP retrieval tested; markers reload by exact asset/version. Pure coordinate tests pass; browser acceptance blocked. |
| 93 | Pin-to-AI targeted revision loop | EXPERIMENTAL | Rust annotation/revision test and MCP retrieval; no autonomous interpretation engine. |
| 94 | Side-by-side visual and geometric diff | EXPERIMENTAL | Semantic diff library; no visual comparison. |
| 95 | Automated 2D engineering blueprints | NOT_STARTED | No implemented acceptance path. |
| 96 | BOM and part tree exporter | EXPERIMENTAL | Part manifest; no BOM aggregate/export tool. |
| 97 | Provenance and decision audit trail | EXPERIMENTAL | Operation records and primitive history; complete entity rationale linking absent. |
| 98 | Multi-format packaging | EXPERIMENTAL | GLB/STL/OBJ plus experimental faceted STEP, wireframe IGES, core 3MF, ASCII FBX/USDA. No analytic CAD/history exchange; full CAD-reader validation blocked. |
| 99 | Engine-ready prefab packaging | NOT_STARTED | No implemented acceptance path. |
| 100 | Checklist-driven human sign-off gate | EXPERIMENTAL | Transient viewer checklist and approval storage types; durable gate absent. |
| 101 | Reference overlay comparison | NOT_STARTED | No implemented acceptance path. |
| 102 | Scale-reference ghost props | NOT_STARTED | No implemented acceptance path. |
| 103 | Lighting and environment stress tester | NOT_STARTED | No implemented acceptance path. |
| 104 | Automated changelog generator | EXPERIMENTAL | Semantic diff; no automatic narrative/visual changelog. |
| 105 | Approval lock and immutable release hash | EXPERIMENTAL | Artifact hashes only; no approval lock. |

### B-Rep acceptance boundary

The new Truck adapter remains EXPERIMENTAL. Individual regression tests are not
proof that entire catalog entries are VERIFIED. See BREP_ENGINEERING.md for
closed-shell checks versus INCONCLUSIVE geometric validation, estimated mass,
and explicitly unsupported import/fillet/pcurve/history capabilities.
