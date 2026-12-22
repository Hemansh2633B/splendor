# Splendor user guide

This guide covers the **current experimental Linux implementation**, not every
capability described in the product specifications. Author models through Rust,
CLI, or an MCP agent; use the browser to review them, not to draw or edit solids.
See [implementation limitations](IMPLEMENTATION.md) before engineering use.

## Contents

1. [Install and build](#1-install-and-build)
2. [Create the example enclosure](#2-create-the-example-enclosure)
3. [Review in the browser](#3-review-in-the-browser)
4. [Inspect and export through the CLI](#4-inspect-and-export-through-the-cli)
5. [Make a version-aware change](#5-make-a-version-aware-change)
6. [Connect an MCP agent](#6-connect-an-mcp-agent)
7. [Configuration and saved work](#7-configuration-and-saved-work)
8. [Troubleshooting and safety](#8-troubleshooting-and-safety)
9. [Genuine B-Rep](#9-genuine-b-rep-enclosure-and-tools)

For the supported format profiles, see [Output formats](FILE_FORMATS.md).
For a shorter first run, see the [README quick start](../README.md#quick-start).

## 1. Install and build

From the repository root, you need:

- Linux (x86_64 is the tested platform).
- Rust 1.99.0, pinned in `rust-toolchain.toml` (older MSRV not revalidated).
- A C compiler/toolchain for bundled SQLite.
- A WebGL-capable browser for review only. Geometry construction needs no browser.

```sh
cargo build --workspace --offline
cargo test --workspace --offline
```

Dependencies and compiled frontend assets are included in this checkout. A Rust
toolchain still needs to be installed separately. See [vendor caveats](VENDOR_NOTES.md):
this dependency snapshot is experimental and not a production supply-chain audit.
Node/npm is needed only to rebuild the frontend or run its development tests.

## 2. Create the example enclosure

Run these commands from the repository root in a POSIX shell:

```sh
# Choose a NEW directory for the first recipe run; keep this variable in the shell.
export SPLENDOR_DATA_DIR="$PWD/.splendor-data/my-first-enclosure"
cargo run -p splendor-operations --example enclosure --offline
cargo run -p splendor-server --offline
```

Open **http://127.0.0.1:3210/**. The example makes a hollow 100 × 70 × 30 mm base,
four drilled mounting bosses, and a separate 3 mm lid. It runs QA, saves a snapshot,
and produces a review bundle. The JSON printed by the recipe includes the asset ID,
scene version, file hashes, part list, and QA summary.

The server stays running; stop it with Ctrl+C. In a second terminal, set
`SPLENDOR_DATA_DIR` to that **same absolute directory** before calling CLI tools.
The default, if unset, is `.splendor/` relative to the process working directory.

**Do not rerun the recipe in the same data directory:** its fixed scene ID
`mechanical_enclosure` already exists. To start over, choose a fresh directory,
rather than deleting your work. To reopen existing work, start only the server.

## 3. Review in the browser

1. Select the desired scene/version from the top dropdown.
2. Orbit with left-drag, pan with right-drag, and zoom with the wheel/trackpad.
3. Use Front/Back/Left/Right/Top/Bottom/Isometric presets and the
   Perspective/Orthographic toggle.
4. Select a part in the Assembly list. Hide selected, Isolate, and Show all control
   visibility; Wireframe and Bounds help inspect shape.
5. Move Section Z to inspect the interior. This is a clipping view, not a geometry edit.
6. Enable Measure and double-click two visible, unclipped surface points. The
   result is straight-line distance and signed XYZ deltas in the scene unit.
   Clear measurement removes the temporary line/markers. Turn measuring off to pin feedback.
7. Double-click a surface, type a note, then choose Save pinned annotation.
   Saved notes reload under Saved annotations for that exact asset and version.
   Select a note to center the orbit target on it.

Annotations do not change geometry. An agent must retrieve and apply them explicitly.
Pink markers are pending; amber are unresolved; green are resolved. Marker visibility
is not proof of unobstructed line-of-sight. Checklist checkboxes and measurements are
not persisted; checklist ticks do **not** approve or lock a release.

Chromium interaction smoke, pure viewer-math tests and TypeScript checks pass.
Smoke coverage is not exhaustive; see [acceptance evidence and limitations](ACCEPTANCE.md).

## 4. Inspect and export through the CLI

Use the same data directory as the server. Run one command at a time:

```sh
cargo run -p splendor-cli --offline -- call system.capabilities '{}'
cargo run -p splendor-cli --offline -- call scene.list '{}'
cargo run -p splendor-cli --offline -- call scene.bounds '{"scene_id":"mechanical_enclosure"}'
cargo run -p splendor-cli --offline -- call geometry.inspect '{"scene_id":"mechanical_enclosure","entity_id":"removable_lid"}'
cargo run -p splendor-cli --offline -- call qa.run '{"scene_id":"mechanical_enclosure"}'
```

### Which file format does it produce?

**GLB (`.glb`) is the recommended default for review and sharing.** It is binary
glTF 2.0 containing polygon meshes and materials, not an editable exact CAD solid.
You can also explicitly export **binary STL (`.stl`)** or **Wavefront OBJ (`.obj`)**:

```sh
cargo run -p splendor-cli --offline -- call export.create '{"scene_id":"mechanical_enclosure","format":"glb"}'
cargo run -p splendor-cli --offline -- call export.create '{"scene_id":"mechanical_enclosure","format":"stl"}'
cargo run -p splendor-cli --offline -- call export.create '{"scene_id":"mechanical_enclosure","format":"obj"}'
```

### Experimental exchange formats

```sh
cargo run -p splendor-cli --offline -- call export.create '{"scene_id":"mechanical_enclosure","format":"step"}'
cargo run -p splendor-cli --offline -- call export.create '{"scene_id":"mechanical_enclosure","format":"iges"}'
cargo run -p splendor-cli --offline -- call export.create '{"scene_id":"mechanical_enclosure","format":"3mf"}'
cargo run -p splendor-cli --offline -- call export.create '{"scene_id":"mechanical_enclosure","format":"fbx"}'
cargo run -p splendor-cli --offline -- call export.create '{"scene_id":"mechanical_enclosure","format":"usda"}'
```

STEP is **faceted** CAD exchange, not analytic/NURBS geometry. IGES exports triangle
**wireframe outlines only**, not surfaces/solids. STEP and 3MF reject open or
inconsistently oriented mesh inputs. FBX and USDA flatten world-space mesh parts;
FBX is ASCII 7.4 and USD outputs `.usda`, not binary USD or USDZ. Material/UV/history
losses vary; inspect the response limitations and [format reference](FILE_FORMATS.md).
These formats remain experimental; full downstream CAD application validation is unfinished.

Each response contains `data.export_id`, `data.relative_path`, `data.sha256`,
`data.scene_version`, and conversion limitations. Resolve `relative_path` against
`SPLENDOR_DATA_DIR`, **not** the repository root. For example:

```text
$SPLENDOR_DATA_DIR/exports/export_<generated-id>/model.glb
```

To verify an artifact, copy its actual returned export ID into this command:

```sh
# Replace export_ID_FROM_RESPONSE with data.export_id from export.create.
cargo run -p splendor-cli --offline -- call export.verify '{"export_id":"export_ID_FROM_RESPONSE"}'
```

Hash/basic structural verification is not manufacturing certification or a full
independent importer round-trip. See [output formats](FILE_FORMATS.md) for losses,
units, native storage, and unsupported formats.

## 5. Make a version-aware change

First retrieve the current document:

```sh
cargo run -p splendor-cli --offline -- call scene.inspect '{"scene_id":"mechanical_enclosure"}'
```

Copy `data.version_id` from the response. Then replace `CURRENT_VERSION` below
with that exact value. This example sets the lid's absolute translation to Z=33.5 mm:

```sh
cargo run -p splendor-cli --offline -- call geometry.transform '{"scene_id":"mechanical_enclosure","expected_scene_version":"CURRENT_VERSION","request_id":"guide_lid_revision_001","operation_id":"guide_lid_operation_001","entity_id":"removable_lid","transform":{"translation":[0,0,33.5],"rotation":[0,0,0,1],"scale":[1,1,1]}}'
```

The edit creates a new scene version without modifying the old one. Retry the same edit
with the same `request_id` and input: it is applied once, even across processes. For a
different edit, use new IDs and fetch the current version again. A stale version is
rejected; do not bypass the check by guessing a newer ID. Separate processes may write
concurrently; scoped lock enforcement remains unfinished.

After editing, rerun QA and create a **new** review bundle:

```sh
cargo run -p splendor-cli --offline -- call qa.run '{"scene_id":"mechanical_enclosure"}'
cargo run -p splendor-cli --offline -- call viewer.bundle.create '{"scene_id":"mechanical_enclosure"}'
```

Refresh the viewer page and select the new bundle. Old annotations intentionally
stay attached to the old bundle/version; they are not automatically remapped.

## 6. Connect an MCP agent

Build once, then configure your MCP client's stdio server with:

- Executable: the absolute path to `target/debug/splendor-cli`.
- Arguments: `["mcp"]`.
- Environment: `SPLENDOR_DATA_DIR` set to the absolute project data directory.

Use your client's documented configuration shape; it varies between clients.
Ask the client to list tools. Current tools include geometry creation/transforms/
booleans, scene inspection, QA, exports, bundles, and annotation retrieval. MCP
stdout contains protocol messages only. Inspect tool schemas rather than assuming
that all operations in the target specification exist.

For annotation retrieval through CLI or MCP, use the actual bundle asset ID:

```sh
# Replace asset_ID_FROM_MANIFEST with manifest.asset_id.
cargo run -p splendor-cli --offline -- call viewer.annotation.list '{"asset_id":"asset_ID_FROM_MANIFEST"}'
```

MCP/HTTP long-lived runtimes support `qa.submit` with `jobs.get`, `jobs.list`, and
`jobs.cancel`. Prefer `qa.run` for short-lived CLI commands: exiting the CLI does
not keep its background Tokio jobs alive. Cancellation is cooperative, not hard isolation.

## 7. Configuration and saved work

| Environment variable | Default | Meaning |
|---|---|---|
| `SPLENDOR_DATA_DIR` | `.splendor` | SQLite, geometry blobs, exports, and bundles |
| `SPLENDOR_PORT` | `3210` | HTTP viewer/API port |
| `SPLENDOR_BIND` | `127.0.0.1` | Listener IP address |
| `SPLENDOR_ALLOW_REMOTE` | unset | Set to `1` only to explicitly permit a non-loopback bind |
| `SPLENDOR_ALLOWED_HOST` | unset | One additional allowed Host; intended for explicit development proxy use |

For another local port: `SPLENDOR_PORT=3211 cargo run -p splendor-server --offline`.
Keep loopback defaults for ordinary use. Non-loopback exposure requires extra security
review; it is not a supported authenticated multi-user deployment.

To preserve editable work, make a verified backup of the **entire data directory**
(database, blobs and artifacts), not just `splendor.sqlite` or `model.glb`. It can run
while the server is in use:

```sh
cargo run -p splendor-cli --offline -- storage backup /path/to/new-backup
cargo run -p splendor-cli --offline -- storage restore /path/to/new-backup /path/to/restored
cargo run -p splendor-cli --offline -- storage verify
cargo run -p splendor-cli --offline -- storage gc            # preview unreferenced files
cargo run -p splendor-cli --offline -- storage gc --apply    # remove those older than 1 h
```

`backup`, `verify` and `gc` use `SPLENDOR_DATA_DIR`; `restore` writes only into the
target directory you name, which you then select with `SPLENDOR_DATA_DIR`. Each command
prints a JSON report and exits non-zero if it found problems. Do not manually modify blob
files or database rows. There is no stable portable `.splendor` single-file project
archive.

## 8. Troubleshooting and safety

| Problem | What to check |
|---|---|
| Viewer has no bundles | Same absolute data directory in the recipe and server? Run `viewer.bundle.create`, then refresh. |
| Scene already exists | Recipe uses a fixed ID; use the existing scene or a new data directory. |
| Address already in use | Stop the old server or set another `SPLENDOR_PORT`. |
| Version conflict | Inspect the current scene, review the intervening change, and submit a new intentional edit. |
| Idempotency key reused | Same request ID was sent with different input; use a new ID for a new operation. |
| `LOCK_CONFLICT` | Another process held the store's write lock for over 10 s; retry with the same request ID. |
| `STORAGE_CORRUPTION` | Run `splendor-cli storage verify` and restore from a backup. |
| HTTP 403 | Use the printed local URL; browser writes need the same origin and session header. The built-in viewer handles this. |
| Unsupported format | Choose a format listed by `system.capabilities`; binary FBX/USD, USDZ and analytic CAD export are not implemented. |
| Empty/failed viewport | Check WebGL support and browser console. Geometry can still be inspected/exported headlessly. |
| Slicer imports STL at wrong size | Set importer units to the scene unit (the example uses mm); STL has no standardized units. |

Do not treat QA PASS, a correct-looking rendering, or the example recipe as proof
that a part is safe to manufacture. Local wall-thickness and process-specific
printability checks are NOT_RUN. Exact analytic B-Rep CAD, general parametric rebuild,
constraint solving, and release approvals are unfinished. For the complete boundary,
read [IMPLEMENTATION.md](IMPLEMENTATION.md) and [FEATURE_STATUS.md](FEATURE_STATUS.md).

## 9. Genuine B-Rep enclosure and tools

The earlier enclosure/car recipes stay mesh-first. To construct a separate real
boundary solid without a browser:

```sh
export SPLENDOR_DATA_DIR="$PWD/.splendor-data/my-brep-enclosure"
cargo run -p splendor-operations --example brep_enclosure --offline
cargo run -p splendor-cli -- call geometry.brep.validate '{"scene_id":"brep_enclosure","entity_id":"outer"}'
cargo run -p splendor-cli -- call geometry.brep.topology.query '{"scene_id":"brep_enclosure","entity_id":"outer"}'
cargo run -p splendor-cli -- call geometry.brep.mass_properties '{"scene_id":"brep_enclosure","entity_id":"outer","tolerance_mm":0.05}'
cargo run -p splendor-server --offline
```

The example emits a report, native STEP metadata, a GLB and review bundle, then
closes/reopens the runtime and inspects the persisted B-Rep. Native STEP is saved
under the report's relative_path; it does not overwrite the source scene. The
expected wall/bottom-3 mm enclosure volume is 47568 mm³. Mass output is labeled a
tessellated estimate; INCONCLUSIVE validation is intentional, not an all-clear.

An MCP agent discovers `geometry.brep.*` tools through `tools/list` and examines
Truck's `system.capabilities` limitations before use. Mutations require the
current expected_scene_version and support idempotent request IDs. Initial B-Rep
tools require millimeter scenes. Query opaque face/edge IDs instead of treating
array positions as persistent references. Failed Booleans/rebuilds do not publish
scene changes; there is no silent mesh fallback. Use `geometry.brep.export.step`,
not generic `export.create` STEP, for boundary data. Native STEP input, general
sweeps and fillets are not exposed. See [engineering report](BREP_ENGINEERING.md)
for all APIs, supported feature plans, numerical limits and remaining gaps.

## Connect a coding agent

Use `splendor-cli mcp-config claude|codex|opencode|hermes` (choose one client)
to generate local stdio settings with absolute paths. See [MCP setup](MCP_SETUP.md)
for installation, per-client config locations and verification.
