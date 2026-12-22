# AI tool protocol

> Target specification. Current shipped behavior, executed tests, and gaps are documented in [IMPLEMENTATION.md](IMPLEMENTATION.md).


## 1. Protocol principles

The protocol is designed for autonomous tool selection and iterative construction. Tools must be small enough to compose, explicit enough to validate, and predictable enough to replay.

- MCP is the preferred discovery and invocation surface.
- Stdio is the default local MCP transport; optional HTTP transport binds to loopback only.
- Tool inputs and outputs are JSON-schema validated and versioned.
- Tool names describe operations, not UI buttons.
- All distances, angles, mass, time, and coordinate systems are explicit.
- Mutations require an idempotency key and a scene-version precondition.
- Long tasks return a job ID instead of holding a tool call open indefinitely.
- A tool response never claims an operation succeeded until the engine has committed it.

## 2. Request envelope

All mutating tools SHOULD accept this common envelope:

    {
      "protocol_version": "1.0",
      "request_id": "req_01J...",
      "branch_id": "branch_main",
      "expected_scene_version": "scene_v00042",
      "operation": {
        "operation_id": "op_01J...",
        "seed": 12345
      }
    }

The actual tool schema also contains operation-specific parameters. request_id is an idempotency key. Repeating the same key and same payload returns the original result; reusing it with a different payload returns IDEMPOTENCY_KEY_REUSED.

If expected_scene_version is stale, reject the mutation with SCENE_VERSION_CONFLICT and include the current branch head. Do not silently apply edits to newer state.

### Implemented envelope (version 1.0)

CLI, MCP and HTTP accept either the published request envelope
([`tool-request.schema.json`](../schemas/tool-request.schema.json)) or flat calls that put
the envelope fields next to the tool arguments. A call is an envelope when `operation` is an
object; `geometry.boolean` also has a flat string argument named `operation`.

| Field | Constraint |
|---|---|
| `protocol_version` | `"1.0"` |
| `request_id` | 8–128 characters of `[A-Za-z0-9_-]`; generated if absent |
| `scene_id`, `branch_id`, `expected_scene_version` | 1–128 characters; `branch_id` defaults to `main` |
| `agent_id` | 1–256 characters; recorded in the operation log |
| `dry_run` | boolean |
| `timeout_ms` | integer, 100–3,600,000 |
| `operation_id` | 8–128 characters; `operation.operation_id` is required in envelope form |
| `seed` | non-negative integer (the published schema caps it at 4,294,967,295) |
| `parameters` | envelope form only: top level or inside `operation`, not both |

Fields are never coerced or silently ignored: wrong types, unknown fields and unknown tool
arguments return `INVALID_ARGUMENT` with every problem in `details.field_errors`. JSON
`null` counts as absent.

A write commits together with its idempotency record. Repeating a `request_id` returns the
original response, even from another process or after a newer scene version. The same
`request_id` with different content returns `IDEMPOTENCY_KEY_REUSED`; `dry_run` and a
generated `operation_id` are not part of that comparison. Without a `request_id` a retry
cannot be recognised. Reads record nothing. `dry_run` works for every write tool: it
computes and validates the result, returns `data.dry_run: true` and persists nothing.

Responses use `status` (`ok` or `error`), `resulting_scene_version` and
`error{code, message, retryable, details, recovery_hint}`, not the `ok`/`result` shape
illustrated in section 3.

## 3. Response envelope

Successful synchronous mutation:

    {
      "ok": true,
      "request_id": "req_01J...",
      "operation_id": "op_01J...",
      "branch_id": "branch_main",
      "scene_version": "scene_v00043",
      "result": {
        "created_entity_ids": ["part_gearbox"]
      },
      "diagnostics": [],
      "warnings": []
    }

Asynchronous operation:

    {
      "ok": true,
      "request_id": "req_01J...",
      "job": {
        "job_id": "job_01J...",
        "state": "queued",
        "poll_tool": "jobs.get"
      }
    }

Failure:

    {
      "ok": false,
      "request_id": "req_01J...",
      "error": {
        "code": "SCENE_VERSION_CONFLICT",
        "message": "The branch head changed after the request was prepared.",
        "retryable": true,
        "details": {
          "expected": "scene_v00042",
          "actual": "scene_v00043"
        }
      }
    }

## 4. Tool namespace

The following names are the initial logical contract. Exact JSON Schemas should be maintained alongside implementation and exposed through MCP discovery.

### Runtime and scene
- system.capabilities — runtime version, supported kernels, formats, limits, and protocol versions.
- scene.create — create an empty scene with units and axis convention.
- scene.inspect — compact semantic summary or selected detail.
- scene.serialize — token-efficient hierarchy, optionally filtered by tags/branch.
- scene.snapshot — create immutable checkpoint.
- scene.diff — compare scene versions.
- scene.branch.create, scene.branch.list, scene.branch.merge, scene.branch.rollback.
- scene.delta.subscribe / scene.delta.get — stream or retrieve committed deltas.

### Geometry and feature history
- geometry.primitive.create — box, sphere, cylinder, cone, torus, plane, and supported primitives.
- geometry.sketch.create, geometry.sketch.constrain, geometry.extrude, geometry.revolve, geometry.loft, geometry.sweep.
- geometry.boolean — union, subtract, intersect.
- geometry.fillet, geometry.chamfer, geometry.shell, geometry.offset.
- geometry.sdf.create, geometry.sdf.blend, geometry.sdf.boolean.
- geometry.node_graph.compile, geometry.feature_history.inspect, geometry.feature_history.reconstruct.
- geometry.import — import supported geometry with explicit conversion options and provenance.

### Spatial and semantic queries
- spatial.query — semantic selector over parts/faces/edges/vertices.
- spatial.measure — dimensions, bounds, area, volume, mass where material data exists.
- spatial.place — placement verbs and relative constraints.
- spatial.connector.create, spatial.mate, spatial.align.
- spatial.contact, spatial.clearance, spatial.occlusion, spatial.symmetry.
- spatial.layout.solve — solve supported layout constraints.

### Mesh, materials, rigging, and simulation
- mesh.repair, mesh.remesh, mesh.retopologize, mesh.decimate, mesh.subdivide.
- mesh.uv.unwrap, mesh.uv.pack, mesh.lod.generate, mesh.bake.
- mesh.collision.generate, mesh.normals.recompute, mesh.instances.deduplicate.
- material.create, material.assign, material.texture.generate, material.graph.compile.
- rig.infer_joints, rig.skeleton.generate, rig.skin, rig.ik.solve.
- simulation.rigid_body, simulation.motion_sweep, simulation.fea, simulation.cloth, simulation.fluid_check, simulation.stability.

### Validation, rendering, jobs, and export
- qa.run, qa.get_report, qa.explain_finding, qa.repair.propose, qa.repair.apply.
- render.diagnostic, render.contact_sheet, render.turntable, render.exploded_view.
- jobs.get, jobs.cancel, jobs.list.
- export.create, export.list, export.verify.
- viewer.bundle.create, viewer.annotation.list, viewer.annotation.resolve, viewer.approval.record.

## 5. Geometry operation example

Example intent: create a named enclosure, create a cutout tool, subtract it, then validate the result. This is a protocol illustration, not a promise that every listed operation is already implemented.

    {
      "protocol_version": "1.0",
      "request_id": "req_demo_001",
      "branch_id": "branch_main",
      "expected_scene_version": "scene_v00001",
      "operation": {"operation_id": "op_demo_001", "seed": 7},
      "parameters": {
        "entity_id": "part_enclosure",
        "primitive": "box",
        "size": {"value": [120, 80, 35], "unit": "mm"},
        "transform": {"position": [0, 0, 17.5], "rotation": [0, 0, 0, 1]},
        "tags": ["enclosure", "housing"]
      }
    }

The boolean operation references stable entity IDs, declares its operation and tolerances, and returns a new scene version. It must not use unstable array positions as its only inputs.

## 6. Semantic selector language

Selectors are parsed, typed queries—not arbitrary code. A conceptual selector:

    part("chassis").faces(normal="+Z", area=">10cm2").edges(convex=true)

The implementation must define grammar, units, comparison behavior, topology scope, and stable result references. A selector result should return entity IDs, geometric descriptors, and a version token so later edits can detect stale references.

## 7. Placement verbs

Prefer intent-bearing operations over raw coordinate guessing:

- place_on_top(target, support, clearance)
- center_inside(target, container, axes)
- flush_align(target, reference, faces)
- mount_against(target, support, offset)
- align_axes(target, source_frame, target_frame)
- offset_from(target, reference, vector)

Every verb must resolve into explicit transform/constraint data and report residual error. The agent may inspect the resolved transform before committing.

## 8. Tool discovery and capability negotiation

system.capabilities MUST report:
- protocol and tool-schema versions;
- available geometry backends and their versions;
- supported operation names and limitations;
- supported import/export formats;
- coordinate conventions and unit systems;
- resource limits and configured timeouts;
- enabled optional capabilities.

Unsupported capabilities must be omitted or marked unsupported—not exposed as successful no-op tools.

## 9. Event model

Events have event_id, branch_id, branch_sequence, scene_version, event_type, timestamp, and payload. Key types include operation.started, operation.committed, operation.failed, scene.delta, job.progress, job.completed, qa.finding, export.created, and review.annotation.created.

Clients must detect gaps in branch_sequence and request a full state summary or delta resynchronization.

## 10. Error codes

Initial stable codes include:

| Code | Meaning | Retry policy |
|---|---|---|
| INVALID_ARGUMENT | Schema or parameter validation failed | Correct inputs |
| UNSUPPORTED_CAPABILITY | Runtime does not implement requested feature | Choose another method/backend |
| SCENE_VERSION_CONFLICT | Branch head changed | Refresh and rebase |
| ENTITY_NOT_FOUND | Stable entity ID is unavailable in this version | Re-query |
| LOCK_CONFLICT | Another agent owns overlapping scope | Wait or choose disjoint scope |
| GEOMETRY_KERNEL_FAILURE | Kernel rejected or failed the operation | Inspect diagnostics; do not blindly retry |
| TOPOLOGY_INVALID | Output fails a required topology invariant | Repair or change construction |
| RESOURCE_LIMIT_EXCEEDED | Configured compute or output budget reached | Reduce scope or obtain authorized budget |
| JOB_TIMEOUT | Job exceeded its deadline | Inspect job state and inputs |
| SANDBOX_VIOLATION | Script attempted a prohibited action | Reject and audit |
| IDEMPOTENCY_KEY_REUSED | Same request ID used with different content | Generate a new ID |
| INTERNAL_ERROR | Unexpected failure | Return correlation ID; retry only when safe |
| SCENE_NOT_FOUND | No scene with this ID | List or create scenes |
| BRANCH_NOT_FOUND | Scene has no such branch | Use an existing branch (`main` by default) |
| JOB_CANCELLED | Job was cancelled | Submit again if still wanted |
| INVALID_GEOMETRY | Geometry is non-finite or cannot be stored and reloaded | Use dimensions within limits |
| EXPORT_VALIDATION_FAILED | Output failed format checks, or nothing is exportable | See details.diagnostics |
| STORAGE_ERROR | Store I/O failed | Check disk space and permissions |
| STORAGE_CORRUPTION | A stored record or blob fails verification | `storage verify`, then restore a backup |
| UNAUTHORIZED | Missing write session or wrong origin (HTTP) | Obtain a session token |
| PATH_TRAVERSAL_DENIED | A path escapes the data directory | Reject |

The runtime marks `SCENE_VERSION_CONFLICT`, `LOCK_CONFLICT` and `JOB_TIMEOUT` retryable.
It currently returns `LOCK_CONFLICT` when another process holds the store's write lock for
more than 10 s; retry with the same `request_id`. Scoped agent locks are not enforced.

Error details must be structured and should include backend error codes, affected IDs, measured values, and relevant tolerance settings where available.

## Versioned B-Rep topology references (experimental, schema 1)

Use `geometry.brep.topology.query` with a typed selector to obtain resource/hash/
backend/schema-scoped references and local-coordinate geometric descriptors.
`require_unique:true` rejects ambiguous matches; it never picks an arbitrary face.
Use `geometry.brep.topology.resolve` after edits. `current:null` and `unknown`
means there is no proven current identity, even if separate semantic candidates
look plausible. `geometry.brep.topology.lineage` exposes immutable parent evidence;
Boolean split/merge/deletion is unknown in the pinned Truck adapter.

Read preconditions `expected_scene_version` and `expected_resource_id` reject
stale query contexts without mutating the scene. New structured errors:
INVALID_TOPOLOGY_REFERENCE, STALE_TOPOLOGY_REFERENCE, TOPOLOGY_AMBIGUOUS,
TOPOLOGY_NO_MATCH, UNRESOLVED_TOPOLOGY_DEPENDENCY. Existing ENTITY_NOT_FOUND,
SCENE_VERSION_CONFLICT, INVALID_ARGUMENT and UNSUPPORTED_CAPABILITY still apply.
A `topology_guard` feature asserts a reference binds to its DAG input and refuses
changed resource/hash/backend/kind/ID before reuse/publication. It is not a modifier.

Canonical schemas: `schemas/topology-reference-v1.json`,
`schemas/topology-lineage-v1.json`, `schemas/topology-selector-v1.json`.
See [TOPOLOGY_IDENTITY.md](TOPOLOGY_IDENTITY.md) for contracts and uncertainties.
