# Canonical scene format

For current native SQLite/JSON storage versus derived model files, see [FILE_FORMATS.md](FILE_FORMATS.md). The structures below are target contracts and conceptual examples, not a stable import format.


## 1. Purpose

The canonical scene is the authoritative editable representation. It must preserve semantic identity, construction history, representation type, coordinate frames, physical units, materials, constraints, and provenance. Render meshes and interchange files are derived artifacts; they are not automatically the source of truth.

The format is versioned independently from the MCP protocol. Readers must reject unsupported major versions and may migrate supported older minor versions.

## 2. Top-level structure

A scene document contains:

- schema version and scene identity;
- unit system and world coordinate convention;
- immutable version ID and parent version IDs;
- semantic entities and hierarchy;
- geometry resource references;
- procedural feature history and constraints;
- material definitions and assignments;
- named coordinate frames, sockets, and mates;
- provenance and validation references;
- optional animation, rig, and simulation metadata.

Illustrative shape:

    {
      "schema_version": "1.0.0",
      "scene_id": "scene_project_01",
      "version_id": "scene_v00042",
      "units": {
        "length": "mm",
        "angle": "deg",
        "mass": "kg",
        "time": "s"
      },
      "coordinates": {
        "handedness": "right",
        "up_axis": "+Z",
        "forward_axis": "-Y"
      },
      "entities": [],
      "geometry_resources": [],
      "materials": [],
      "constraints": [],
      "provenance": [],
      "validation_reports": []
    }

The snippet is conceptual. The implementation must publish a formal JSON Schema and compatibility tests before claiming the format is stable.

## 3. Entity identity and hierarchy

Every entity has a stable ID that is never reused within a scene lineage. A name is display metadata and may change; IDs are the references used by agents and annotations.

Recommended entity fields:

| Field | Meaning |
|---|---|
| id | Stable unique identifier |
| kind | part, assembly, feature, mesh, surface, light, camera, rig, joint, etc. |
| name | Human-readable label for reports and viewer |
| parent_id | Parent assembly or null |
| child_ids | Ordered child references |
| tags | Machine-searchable semantic labels |
| local_transform | Transform relative to parent frame |
| geometry_refs | One or more geometry representations |
| feature_history | Construction operations and dependencies |
| material_refs | Assigned materials |
| connectors | Named sockets, ports, mate frames |
| constraints | Dimensional, geometric, and relational rules |
| provenance_refs | Requirement, prompt/task, and operation links |
| metadata | Namespaced application-specific data |

Assembly hierarchy and geometric ownership must be unambiguous. A part may refer to several representation resources, but one representation must be explicitly marked as authoritative for each operation domain.

## 4. Transforms and frames

Use a right-handed world frame with +Z up as the default. Imports with a different up-axis or handedness must be normalized through an explicit transform recorded in provenance. Units must never be guessed silently.

A transform contains translation, quaternion rotation, and scale. Quaternion order is [x, y, z, w]. Scale is dimensionless. Matrices, when serialized, must declare row/column-major convention and composition order.

Named frames are first-class entities. A frame definition includes:
- stable frame ID and semantic name;
- owning entity;
- origin and orientation relative to the owner;
- frame convention;
- intended use (mounting, joint, measurement, connector, camera, etc.).

A socket or mate connector references a frame, not an unlabelled point or raw face index.

## 5. Geometry representations

The scene must support multiple representation families without conflating them.

### B-Rep
Store a reference to an exact solid/surface resource, kernel identifier/version, topology summary, tolerance, and persistent naming map. Face/edge IDs must use a persistent naming strategy where supported. Raw kernel indices are ephemeral and must be marked as such.

### Polygon mesh
Store a reference to a mesh resource with vertex/index buffers, normals, UV sets, material groups, color/attribute layers, and topology metadata. Record whether the mesh is manifold, watertight, oriented, and whether attributes are verified.

### SDF / implicit
Store field type, bounds, resolution or analytic definition, sign convention, sampling parameters, units, and source operations. Record discretization error where measurable.

### Curves and surfaces
Store curve/surface type, control data or resource reference, parameter domains, continuity metadata, and tolerance. Imported tessellations must not overwrite the original analytic representation.

### Procedural node graph
Store typed node definitions, versioned operations, parameters, edges, seeds, dependency graph, and compiled resource references. Graph compilation must be repeatable for a pinned backend and version.

## 6. Feature history and constraints

A feature-history node records:
- feature ID and operation type;
- input entity/resource IDs;
- typed parameters with units;
- dependency references;
- operation ID and backend version;
- generated output references;
- validity state and diagnostic findings.

Constraints use named references and typed values. Examples include coincident, tangent, concentric, parallel, perpendicular, symmetric, equal length, fixed distance, angle, and mate alignment. A solver result includes status, residuals, degrees of freedom where supported, and unsatisfied constraints.

Do not label a model parametric merely because it has a list of edits. Its feature dependencies and parameters must remain inspectable and recomputable.

## 7. Materials and textures

Materials use a physically based parameter model with explicit color space and units where applicable. At minimum, retain base color, metallic, roughness, alpha mode, normal map, emissive properties, and texture references. Advanced materials may include IOR, subsurface, thin-film, anisotropy, and MaterialX graph data.

Texture assets are content-addressed. Every texture records color space, dimensions, channel packing, compression, source/generator, and hash. Procedural texture seeds and parameters must be recorded for reproducibility.

## 8. Topology and persistent references

Selectors and annotations must resolve against stable semantic references. Topology indices are permitted for backend-level operations, but are not stable IDs. A persistent reference should combine a kernel persistent-name token with a geometric signature and parent feature context.

When an edit invalidates a topological reference, the runtime must report it as unresolved or ambiguous. It must not silently attach it to a different face.

## 9. Provenance

Each generated entity or resource should link to:
- requirement ID or originating request;
- prompt/task identifier, if supplied;
- operation ID(s);
- parent entities and source resources;
- backend and version;
- deterministic seed, if applicable;
- input hashes and output hash;
- assumptions and confidence metadata.

Provenance is an audit record, not a dump of private chain-of-thought. Record machine-verifiable decisions, inputs, parameters, and concise rationale summaries only.

## 10. Versioning and migration

Use semantic versioning for the scene schema:
- major: incompatible structural or semantic change;
- minor: backward-compatible additions;
- patch: clarification or non-semantic correction.

Migrations must be explicit, testable, and preserve unknown namespaced metadata where safe. A migration must emit a report listing changed fields, conversions, dropped fields, and uncertainty.

## 11. Derived representations

A GLB, preview mesh, collision mesh, UV bake, or render cache is derived from a specific scene version. Store the source version and conversion parameters in the artifact manifest. A derived mesh must not be used to overwrite the exact source geometry unless the agent explicitly requests a destructive conversion.
