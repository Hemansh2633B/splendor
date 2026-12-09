# Local web viewer

For step-by-step setup and review instructions, see the [user guide](USER_GUIDE.md). For bundle contents and supported exports, see [output formats](FILE_FORMATS.md).


> Target specification. Current shipped behavior, executed tests, and gaps are documented in [IMPLEMENTATION.md](IMPLEMENTATION.md).


## 1. Purpose and boundary

The viewer is a required local webpage for inspecting completed models. It is not the modeling engine and is not the primary authoring interface. It must open a generated review bundle without requiring Blender, CAD software, a cloud account, or uploading the model to an external service.

Default address: a runtime-selected port on 127.0.0.1, for example http://127.0.0.1:<port>/viewer/<asset-id>.

The headless engine must remain fully usable when the viewer is closed or unavailable.

## 2. Review bundle

A review bundle is a portable directory or package containing:

- optimized GLB/glTF preview geometry;
- a manifest with asset ID, scene version, units, coordinate convention, part hierarchy, bounds, and material summary;
- per-part metadata and stable entity IDs;
- optional thumbnails and contact-sheet images;
- optional diagnostic overlays and section metadata;
- validation report and risk/uncertainty summary;
- annotation schema and review-session metadata;
- provenance and artifact hashes.

Never assume the GLB includes every exact CAD property. The manifest identifies the canonical source and representation limitations.

## 3. Viewer capabilities

### Required first release
- load the model and display a loading/error state;
- orbit, pan, zoom, frame selected object, reset camera;
- view front/back/left/right/top/bottom and perspective/isometric presets;
- display assembly and part tree using stable entity IDs;
- select parts and show name, tags, dimensions, material, and validation state;
- toggle edges/wireframe and isolate/hide/show selected parts;
- show units, axis triad, ground/grid, and scale information;
- present a compact validation summary and links to detailed findings;
- display the source scene version and artifact identity;
- save no silent edits to the canonical scene.

### Review and inspection extensions
- cross-section planes along X/Y/Z and arbitrary plane frames;
- spatial pins and text annotations attached to a world position and optional entity/face reference;
- reference image or blueprint overlay where available;
- side-by-side version comparison and geometric delta visualization;
- exploded view and turntable playback;
- studio, daylight, night, and engine-preview lighting presets;
- uncertainty/risk overlays and false-color diagnostic layers;
- scale-reference ghost objects and measurement tools;
- BOM and technical drawing previews;
- approval checklist and immutable release metadata.

Viewer controls must be discoverable to assistive technology, but the viewer should remain visually lightweight and avoid duplicating the full modeling toolset.

## 4. Local serving model

The runtime creates a review bundle and starts or reuses a local static/API server. It prints the exact URL and asset/version ID to the agent response and CLI output.

Recommended route contract:

| Method | Route | Purpose |
|---|---|---|
| GET | /api/v1/health | Health and viewer API version |
| GET | /api/v1/assets | List available local review assets |
| GET | /api/v1/assets/{asset_id}/manifest | Manifest and scene metadata |
| GET | /api/v1/assets/{asset_id}/model.glb | Preview geometry |
| GET | /api/v1/assets/{asset_id}/thumbnail | Preview image |
| GET | /api/v1/assets/{asset_id}/report | Validation report |
| GET | /api/v1/assets/{asset_id}/tree | Semantic hierarchy |
| GET | /api/v1/assets/{asset_id}/annotations | Review annotations |
| POST | /api/v1/assets/{asset_id}/annotations | Create a spatial annotation |
| POST | /api/v1/assets/{asset_id}/review | Record a review decision |
| GET | /api/v1/versions/{version_a}/diff/{version_b} | Version comparison data |

This is a proposed API contract. Implementations must version it and validate every payload. Static assets may use cache headers keyed by content hash.

## 5. Annotation data contract

Each annotation must include:
- annotation ID;
- asset ID and exact scene version;
- author/session identifier, which may be anonymous/local;
- creation timestamp;
- world-space position and coordinate frame;
- optional normal and camera pose;
- optional semantic entity ID and persistent topology reference;
- text/comment and optional category/severity;
- status such as open, acknowledged, resolved, or rejected;
- optional linked revision operation and resolution note.

If the referenced scene version changes, the annotation remains pinned to its original version. The runtime may attempt to remap it, but must mark the remap confidence and ask for revalidation when ambiguous.

Annotations are review instructions, not direct geometry mutations. An agent explicitly interprets and applies them through normal validated operations.

## 6. Rendering implementation guidance

Use a browser 3D renderer with glTF/GLB support. WebGL2 should be the baseline compatibility path; WebGPU may be an optional accelerated path. The viewer must provide a useful fallback for unsupported hardware and report when a diagnostic layer is unavailable.

Do not load scripts, fonts, models, telemetry, or analytics from third-party CDNs. Bundle required frontend assets locally. Large models should use progressive loading, compressed geometry/textures, and visibility-aware part loading where feasible.

## 7. Performance and resilience

- Show an immediate shell and progress state while assets load.
- Keep the UI responsive for large assemblies using instancing, level of detail, and culling.
- Provide a low-memory mode that reduces texture and render resolution.
- Handle missing textures, unsupported materials, and partial artifact corruption with explicit warnings.
- Never report a model as validated merely because it rendered successfully.
- Preserve the user's selected camera and visibility state during harmless metadata updates.

## 8. Security and privacy

The server binds to loopback only by default and serves only files under the approved artifact root. It must reject path traversal and arbitrary filesystem reads. Mutating review endpoints require a short-lived local session token plus same-origin/CSRF protections. The viewer must not expose MCP mutation tools directly to arbitrary webpages.

No asset, annotation, or telemetry leaves the machine unless the user explicitly configures an external integration. The browser should display a local-only indicator and the source asset/version.

## 9. Definition of done

A viewer release is complete when a locally generated review bundle opens through the printed localhost URL; the user can inspect and select parts; metadata and validation findings match the bundle; an annotation can be saved and retrieved by an agent; no network request to an external service is required; and automated browser tests verify the workflow.

## Experimental review controls (implementation update)

The current local viewer includes a Perspective/Orthographic toggle, camera presets,
hide/isolate/show controls, and a two-point **Measure** mode. In measurement mode,
double-click two visible, unclipped surface points. The readout reports straight-line
world distance and signed ΔX/ΔY/ΔZ in the manifest length unit; this is NOT a surface
geodesic, minimum clearance, or wall-thickness measurement. Clear measurement removes
its temporary markers and line. Measurements are review-only and are not persisted.

Outside measurement mode, double-click a surface, enter feedback, and save it. Saved
pins reload only for the exact `asset_id` and `scene_version`; their text is inserted
as DOM text, never HTML. Amber markers indicate unresolved pins and green markers
resolved pins. Pending feedback uses a pink marker. Markers are drawn over the model
for discoverability and do not prove line-of-sight. Selecting an annotation entry
centers the orbit target at its position. Existing annotations are read-only here;
status editing and approval/release locking are not implemented.

Review coordinates are restored from glTF meters/+Y into the document unit/+Z before
picking, measurement, and marker placement. Annotation writes with an explicit length
unit MUST match the pinned manifest unit (omitted units inherit it). Other-unit stored
pins can be displayed using an explicit conversion; unsupported units are not guessed.
Pure unit/measurement/projection tests and strict TypeScript checking run locally and
in the viewer CI job. Interactive browser acceptance is still blocked in the sandbox
by Chromium's missing `libnspr4.so`; these controls are not marked VERIFIED.
