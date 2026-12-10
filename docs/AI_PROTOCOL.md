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
