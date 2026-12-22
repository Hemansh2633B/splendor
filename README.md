# Splendor

**An AI-native, headless 3D construction system with a local web review viewer.**

Splendor is specified as a machine-operated 3D modeling environment. Its primary users are autonomous agents and orchestration systems—not people operating a traditional DCC interface. Agents create, inspect, revise, validate, version, and export models through deterministic tools and structured data. A lightweight local webpage provides a zero-install way for people to inspect completed work and leave spatial feedback.

> **Project status: experimental Rust implementation.** A headless mechanical-enclosure recipe, immutable scene storage, mesh booleans, QA, GLB review bundles, native MCP stdio, and a bundled local viewer now run. This is not completion of the full product specification. See [run instructions and exact limitations](docs/IMPLEMENTATION.md) and the [105-feature status matrix](docs/FEATURE_STATUS.md).

## Built with Splendor: Supra Mk4 study

![Real Splendor viewer — deep-blue Supra Mk4 study](docs/assets/supra-mk4/front-three-quarter.png)

[Model, screenshots, all eight exports and reopenable project](docs/SUPRA_MK4.md).
Built headlessly through public operations, with lofted bodywork, Boolean wheel
openings and primitive hardware; all 39 advertised MCP tool names exercised
successfully across the model and a separate B-Rep engineering scene. A stylized
study, not accurate Toyota CAD; limitations and refusals are recorded rather than
hidden.

## Connect your coding agent

Install once, then generate settings for **Claude Code, Codex, OpenCode or Hermes**:

```sh
cargo install --path apps/splendor-cli --locked --offline
splendor-cli mcp-config claude --data-dir ./splendor-models
# Replace claude with codex, opencode or hermes.
```

Merge the output into your client's configuration and restart it. No cloud account,
API key or running web server is needed. Absolute paths are generated automatically;
existing settings are never overwritten. [Client-specific setup and troubleshooting →](docs/MCP_SETUP.md)

## Quick start

From the repository root on Linux, with Rust **1.99.0** (pinned in `rust-toolchain.toml`),
a C/C++ compiler, and standard build tools (Ubuntu: `build-essential pkg-config`):

```sh
rustup toolchain install 1.99.0 --profile minimal --component rustfmt,clippy
cargo build --workspace --offline
# Use a fresh directory for this one-time example build.
export SPLENDOR_DATA_DIR="$PWD/.splendor-data/my-first-enclosure"
cargo run -p splendor-operations --example enclosure --offline
cargo run -p splendor-server --offline
```

Open **http://127.0.0.1:3210/** to review the enclosure. The server runs until Ctrl+C.
Use the same data directory to reopen it; do not rerun the fixed-ID recipe there.
No Node.js backend, cloud account, or CDN is required. Browser assets are bundled.

**Start here:** [User guide](docs/USER_GUIDE.md) — setup, review controls, CLI/MCP,
version-aware edits, annotations, saved work, and troubleshooting.

**Build/test troubleshooting and a reproducible 25-part car:** [Acceptance report](docs/ACCEPTANCE.md).
This vendor snapshot is Linux-only; native Windows/macOS builds are not supported.

## Experimental genuine B-Rep

Truck boundary solids now coexist with the Manifold mesh backend. Run the real
hollow enclosure and persistence/reload check without opening a browser:

```sh
export SPLENDOR_DATA_DIR="$PWD/.splendor-data/my-brep-enclosure"
cargo run -p splendor-operations --example brep_enclosure --offline
cargo run -p splendor-cli -- call geometry.brep.inspect '{"scene_id":"brep_enclosure","entity_id":"outer"}'
```

Use a fresh directory. This is bounded experimental CAD: transverse B-Rep
booleans, explicit topology queries, native STEP export and lossy display meshes.
It is **not** full CAD qualification, exact mass integration or persistent naming
across Boolean edits. Read the [kernel evaluation](docs/BREP_KERNEL_EVALUATION.md)
and [engineering report, tools and limitations](docs/BREP_ENGINEERING.md).

## What file format does Splendor produce?

- **GLB (`.glb`, binary glTF 2.0)** — recommended for review and mesh interchange;
  includes part hierarchy and materials, but not editable exact CAD history.
- **Binary STL (`.stl`)** — triangle-mesh export; importer units must be set explicitly.
- **Wavefront OBJ (`.obj`)** — named mesh objects; no companion MTL/material export.
- **Experimental exchange:** STEP (`.step`, faceted solids), IGES (`.iges`, triangle
  wireframe outlines), 3MF (`.3mf`, mesh package), ASCII FBX (`.fbx`), and ASCII
  USD (`.usda`). These do not preserve exact editable CAD history.
- **Review bundle directory** — `model.glb`, `manifest.json`, `report.json`, and
  `contact_sheet.svg`. The example creates this automatically.

Explicit exports are saved under `$SPLENDOR_DATA_DIR/exports/<export_id>/`;
review bundles under `$SPLENDOR_DATA_DIR/bundles/<asset_id>/`.
Editable native work stays in **SQLite plus JSON geometry blobs**, not a single
portable project file (`splendor-cli storage backup DIR` makes a verified copy of it). **Native B-Rep STEP is available experimentally via a separate explicit tool;
analytic IGES, binary FBX/USDC, and USDZ remain unsupported.**
See [file formats, units, and conversion losses](docs/FILE_FORMATS.md).

## Target product contract

1. **Headless by default.** Geometry construction and validation run without opening or rendering an interactive viewport.
2. **Machine-native interface.** Every capability is exposed through typed, discoverable, versioned tools. MCP is the preferred agent integration; a local JSON-RPC/HTTP interface and CLI may also be provided.
3. **Reproducible edits.** Mutations are atomic operations with stable IDs, deterministic inputs, replay records, and explicit scene versions.
4. **Branchable scenes.** Agents can snapshot, branch, compare, merge, and promote scene states without overwriting one another.
5. **Geometry with semantics.** A model is not just triangles: it retains part identity, units, coordinate frames, constraints, features, materials, provenance, and validation results.
6. **Review in a browser.** A local web viewer opens completed models, supports inspection and annotation, and works without uploading assets to a cloud service.
7. **Honest validation.** Geometry checks, visual similarity scores, simulations, and manufacturing checks report their methods, assumptions, confidence, and limitations.

## Documentation map

| Document | Purpose |
|---|---|
| [User guide](docs/USER_GUIDE.md) | Practical instructions for the current experimental implementation |
| [Output formats](docs/FILE_FORMATS.md) | Supported model files, review bundles, units, and native storage |
| [Implementation checkpoint](docs/IMPLEMENTATION.md) | Current behavior, test results, and known gaps |
| [Product requirements](docs/PRODUCT_REQUIREMENTS.md) | Goals, actors, scope, system-level requirements, acceptance criteria |
| [Architecture](docs/ARCHITECTURE.md) | Runtime boundaries, data flow, versioning, jobs, and concurrency |
| [AI tool protocol](docs/AI_PROTOCOL.md) | MCP/tool surface, request envelopes, operations, events, and errors |
| [Scene format](docs/SCENE_FORMAT.md) | Canonical scene graph, geometry references, units, transforms, and provenance |
| [Local viewer](docs/LOCAL_VIEWER.md) | Local web app behavior, API, security, and review workflow |
| [QA and export](docs/QA_AND_EXPORT.md) | Automated validation, scoring, reports, and interchange formats |
| [Security](docs/SECURITY.md) | Sandbox boundaries, resource limits, trust model, and local network rules |
| [Roadmap](docs/ROADMAP.md) | Delivery phases and dependency order |
| [Feature catalog](docs/FEATURE_CATALOG.md) | Traceability for all 105 requested capabilities |

## Intended high-level workflow

    Agent / orchestrator
           | MCP tools or local JSON-RPC
           v
    Headless runtime ---- operation log / scene DAG
           |                         |
           v                         v
    Geometry + semantic scene     snapshots / branches
           |
           v
    QA, diagnostics, renders, exports
           |
           +----> local review bundle
                        |
                        v
              http://127.0.0.1:3210/ (select bundle)
                 browser viewer
                        |
                        v
              spatial review annotations
                        |
                        +----> targeted agent revision

The browser viewer is a review and feedback surface, not a requirement for building geometry. An agent must be able to complete and validate a model with the viewer closed.

## Initial implementation principle

Build one complete vertical slice before attempting the full feature catalog:

- start the headless service;
- create and edit a small parametric scene through MCP;
- save a deterministic operation log and scene snapshot;
- run geometry validation;
- export a GLB review artifact and manifest;
- open it at a localhost URL in the browser;
- add a spatial annotation and return it to the agent as structured data.

The roadmap defines the acceptance tests for this slice. Advanced CAD kernels, neural geometry ingestion, simulation, and automatic retopology should be added behind stable interfaces rather than blocking the first usable workflow.
