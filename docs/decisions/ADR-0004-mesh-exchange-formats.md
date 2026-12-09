# ADR-0004: Limited mesh-based exchange profiles

- Status: Accepted, experimental
- Date: 2026-12-09

## Context and decision

Add requested interchange file types without pretending triangle geometry is exact
analytic CAD. All writers and package handling are Rust. No converter subprocess,
cloud service, Python backend, or Node backend is required. New exports consume
world-space mesh payloads; hierarchy is flattened and explicit conversion limitations
are returned in artifact metadata. Existing GLB remains the preferred review format.

- STEP: AP203 `CONFIG_CONTROL_DESIGN`, `FACETED_BREP` / `CLOSED_SHELL` / `FACE` /
  `FACE_OUTER_BOUND` / `POLY_LOOP` / `CARTESIAN_POINT`. Product/shape definitions and
  geometric units/context are emitted. Coordinates normalize to mm. Reject open,
  degenerate, inconsistent-edge-winding, or non-positive-volume meshes. Not NURBS,
  analytic intersection geometry, feature history, or certified shell validation.
- IGES: 5.3 fixed 80-column records, Type 106 form 12 three-dimensional closed
  triangle polylines in mm. Wireframe only: not trimmed surfaces or solids. One
  polyline per triangle, duplicated shared edges; part identity is not preserved.
- 3MF: Core triangle meshes, named objects/build items, mm coordinates, OPC content
  types and root relationships. ZIP method 0 (stored), CRC-32, central directory,
  and EOCD are written in Rust. Same closed-mesh prerequisites as STEP. No ZIP64,
  materials, textures, print settings, or manufacturing extensions.
- FBX: ASCII 7.4 geometry/model/connection subset. World vertices/triangle polygon
  indices, +Z up, centimeter-relative UnitScaleFactor. No material/normal/UV,
  animation, rigging, or binary FBX support. Importers vary; tested with Three.js.
- USD: ASCII USDA with `metersPerUnit`, +Z up, triangle Mesh prims, stable entity-ID
  custom attributes, optional constant display color/opacity. No binary USDC,
  USDZ, PBR network, full hierarchy, explicit normals, or texture support. Use `.usda`
  even when the requested format is `usd`.

## Validation and consequences

Each profile has bounded subset structural checks in `export.verify`, not complete
standards certification. Hash success alone is insufficient; truncated payload,
CRC, bad references, invalid indices and closed-mesh rejection cases are tested.
External test-only readers opened generated enclosure USDA (OpenUSD) and FBX
(Three.js), each with 6 meshes / 1064 triangles. Standard ZIP/XML readers checked
3MF, and steputils parsed STEP. IGES fixed records/parameter pointers and 1064
closed polylines were checked. Full STEP/IGES OpenCascade transfer/solid validation
was attempted but blocked by missing `libGL.so.1`. No such success is claimed.
Source geometry self-intersection, connected shell nesting and arbitrary downstream
application compatibility remain unverified. File-type availability does not mark
the full feature catalog's interchange requirement VERIFIED.
