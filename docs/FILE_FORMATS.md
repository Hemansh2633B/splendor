# Output formats and saved project data

This page describes implemented outputs. The wider format table in the product
specification is a roadmap, not a list of currently available exporters.

## Model exports

| Output | Produced now? | Best use | Preserved / lost |
|---|---|---|---|
| **GLB (`.glb`), binary glTF 2.0** | Yes; recommended | Local viewer and mesh-based interchange | Part IDs in node extras, hierarchy, transforms, PBR factors, normals and UVs. Triangle meshes, not exact CAD surfaces or procedural history. |
| **STL (`.stl`), binary** | Yes | Triangle-mesh slicer/import workflows | World-space triangle soup. No standardized units, material, hierarchy, or stable part IDs. Check scale in the receiving application. |
| **OBJ (`.obj`), Wavefront text** | Yes | Named-object mesh interchange | World-space vertices, normals, face indices, named object groups. No companion `.mtl`/textures or full PBR/material preservation. No standardized units or parametric history. |
| Separate glTF JSON (`.gltf` + `.bin`) | No | — | The `gltf` format alias currently selects **GLB**, not separate JSON/bin output. |
| Mesh STEP/STP (`.step`, `export.create`) | Experimental | Faceted solid interchange | AP203 faceted B-Rep, mm, product IDs/names. Closed oriented positive-volume meshes required. Not analytic/NURBS solids or CAD history. OpenCascade WASM imports the car with 25 parts / 7124 triangles; not CAD certification. |
| IGES/IGS (`.iges`) | Experimental | Wireframe exchange | IGES 5.3 Type 106 form 12 closed triangle outlines in mm. **Not surfaces or solids**; shared edges are duplicated and parts/materials are lost. |
| 3MF (`.3mf`) | Experimental | Core mesh/build package | OPC ZIP with named triangle-mesh objects and build items in mm. Closed oriented positive-volume meshes required. No materials, print settings, or manufacturing extensions. |
| FBX (`.fbx`) | Experimental | DCC mesh interchange | ASCII FBX 7.4; world-space geometry, names, +Z and unit metadata. No materials, UVs, rigging, animation, or binary FBX. Importer support varies. |
| USD/USDA (`.usda`) | Experimental | OpenUSD mesh interchange | ASCII USDA; world meshes, entity-ID metadata, units/+Z and optional display color. No binary USDC, textures, full PBR network, hierarchy, or CAD history. |
| Native B-Rep STEP (`geometry.brep.export.step`) | Experimental | Truck boundary/surface interchange | Genuine surface/topology data, not mesh triangles. Planar enclosure independently valid in OCCT; curved cases not universally qualified. Single entity, no assembly/material/history. No native import tool. |
| USDZ, binary USDC/FBX, analytic IGES | No | — | Not implemented. Exported mesh data does not reconstruct exact analytic surfaces. |

Create exports explicitly with `export.create`, selecting `glb`, `stl`, `obj`, `step`, `iges`, `3mf`, `fbx`, or `usda` (`usd` is an alias).
See the [user guide](USER_GUIDE.md#4-inspect-and-export-through-the-cli) for commands.
Files are written to `<data-dir>/exports/<export_id>/model.<extension>`. The response
records source scene/version, format, relative path, SHA-256, byte size, and losses.
The visible parts are exported; boolean cutter entities hidden by the recipe do not
appear as separate review/export parts. Viewer-only hiding does not change the saved
scene or its exported visibility.

### Units and coordinate systems

Current CLI-created scenes default to **mm**, degrees, right-handed **+Z up**.
GLB uses a root basis node to convert document lengths into glTF-standard **meters**
and **+Y up**. The local viewer reverses that basis for review coordinates. STL and
OBJ coordinates remain in the document's length unit and world frame; importers
must be configured accordingly. STEP/3MF/IGES normalize coordinates to mm; USDA and FBX declare the source unit
with their format metadata. No current export retains a complete editable CAD
feature tree; `export.create` STEP uses faceted mesh B-Rep; `geometry.brep.export.step` is the separate native boundary/surface path.

## Review bundle: a directory, not a ZIP or single model file

The enclosure recipe and `viewer.bundle.create` produce:

```text
<data-dir>/bundles/<asset_id>/
  model.glb           # 3D model for the local viewer
  manifest.json       # asset ID, scene version, units, parts, file hashes/sizes
  report.json         # QA findings and summary for the pinned scene version
  contact_sheet.svg   # deterministic four-view diagnostic image
```

Manifest version is `1.0.0`. Its contract is
[`review-manifest.schema.json`](../schemas/review-manifest.schema.json).
Findings follow [`qa-finding.schema.json`](../schemas/qa-finding.schema.json).
The contact sheet is **SVG**, not PNG, JPEG, PDF, or a video. Review bundle creation
always includes GLB; it does not automatically also produce STL or OBJ.

An exported bundle alone does not include the browser application, native editable
project, or saved reviewer annotations. The Rust server serves the locally bundled
viewer assets. There is no implemented arbitrary-bundle import tool; to reopen the
full reviewed project, preserve the entire data directory. For exchange with another
application, choose its supported model format above.

## Native editable storage

```text
<data-dir>/
  splendor.sqlite       # scenes/versions, operation records, annotations, jobs, metadata
  splendor.sqlite-wal   # may exist while SQLite WAL mode is active
  splendor.sqlite-shm   # may exist while SQLite WAL mode is active
  blobs/<sha256>.json   # immutable geometry payloads referenced by the database
  exports/              # explicitly requested model exports
  bundles/              # version-pinned review artifacts
  renders/              # diagnostic-render storage directory
```

Native scene documents and geometry resources use internal JSON structures with
version fields; SQLite links them to operation and version history. They are not a
stable public CAD interchange format, nor a single `.splendor` file. `scene.inspect`
returns a JSON **tool envelope** containing the document in `data`; redirecting that
response to a JSON file is not a complete reloadable project backup.

Annotations are stored in SQLite, not automatically written as `annotations.json` in
the bundle. Retrieve them through `viewer.annotation.list`; their interchange shape
is [`review-annotation.schema.json`](../schemas/review-annotation.schema.json).
Copying only `model.glb` loses scene history, reports, and feedback. Copying only the
database loses external geometry blobs. `splendor-cli storage backup DIR` writes a
verified copy of the whole data directory, even while it is in use; see the
[user guide](USER_GUIDE.md#7-configuration-and-saved-work).

## Verification limits

`export.verify` checks the stored artifact hash and basic structure. GLB parsing
also checks buffer/accessor ranges and triangle indices. Exchange subsets additionally check STEP references, IGES record
layout/parameter pointers, FBX/USDA structure, and 3MF ZIP CRC/directory integrity.
STEP and 3MF reject visibly open or inconsistently oriented input, but do not prove
self-intersection freedom, correct shell nesting, or manufacturing readiness. These checks do not prove
universal importer compatibility, exact geometry equivalence, manufacturing
readiness, or CAD editability. QA findings disclose checks that were not run.


## Exchange acceptance evidence

The car produces 25 mesh parts / 7124 triangles. OpenCascade WASM independently
imports its STEP, Three.js imports GLB/FBX/OBJ/STL, and OpenUSD reads USDA. ZIP/XML
checks find 25 objects and 7124 triangles in 3MF. IGES contains 7124 closed triangle
polylines; no surface/solid validation is claimed. The independent STEP check
caught and fixed an earlier boundary-only FACE bug: faces now include explicit
supporting planes. These are experimental profiles, not universal application
compatibility promises. See [acceptance report](ACCEPTANCE.md) and
[ADR-0004](decisions/ADR-0004-mesh-exchange-formats.md).

For a repeatable independent FBX importer check after exporting, run:

```sh
npm --prefix viewer ci
# Replace the path with the actual exported artifact. Counts are for the unmodified enclosure.
node viewer/tests/exchange-fbx.cjs /absolute/path/to/model.fbx 6 1064
```

This importer check runs without Chromium. OpenUSD/steputils/ZIP/XML checks used
external test-only tools; these are not application backends or runtime dependencies.

## B-Rep exports

In a B-Rep scene, generic STEP/IGES export is refused instead of silently
triangulating and labeling it CAD. Use `geometry.brep.export.step` with an entity
ID. Native output carries topology/parametric surfaces, but intersection leaders
can be tolerance-fit/polylines; do not claim universal exact analytic interchange.
Its metadata `verified:false` deliberately does not equate internal structural
reference checks with independent CAD verification. The external enclosure test
checks OCCT validity, solids, surface types, bounds and volume. GLB/STL/OBJ/3MF/
FBX/USDA use a declared lossy Truck 0.05 mm tessellation. The native B-Rep payload
remains authoritative and survives export failure. See BREP_ENGINEERING.md.
