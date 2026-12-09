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
| STEP/STP, IGES, 3MF, FBX, USD/USDA/USDZ | No | Future CAD/manufacturing/DCC interchange | Unsupported; do not rename a GLB/STL to these extensions. |

Create exports explicitly with `export.create`, selecting `glb`, `stl`, or `obj`.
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
must be configured accordingly. No current export retains a complete editable CAD
feature tree, and no exact B-Rep exchange format is supported.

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
database loses external geometry blobs. Stop all writers and preserve the whole
data directory for an experimental project backup.

## Verification limits

`export.verify` checks the stored artifact hash and basic structure. GLB parsing
also checks buffer/accessor ranges and triangle indices. These checks do not prove
universal importer compatibility, exact geometry equivalence, manufacturing
readiness, or CAD editability. QA findings disclose checks that were not run.
