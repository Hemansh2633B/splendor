# System architecture

> Target specification. Current shipped behavior, executed tests, and gaps are documented in [IMPLEMENTATION.md](IMPLEMENTATION.md).


## 1. Design overview

Use a modular, headless runtime with a stable control plane and replaceable geometry backends. The geometry engine is a library/service boundary, not a GUI application. The local viewer is a separate client that consumes review artifacts and a narrow local review API.

    AGENT HOSTS / ORCHESTRATOR
             | MCP / JSON-RPC
             v
    +----------------------------------------------+
    | CONTROL PLANE                                |
    | MCP adapter | JSON-RPC adapter | CLI | auth  |
    +----------------------+-----------------------+
                           |
                           v
    +----------------------------------------------+
    | APPLICATION CORE                             |
    | scene service | operation engine | scheduler |
    | DAG/versioning | locks | delta publisher     |
    | provenance | policy                            |
    +----------------------+-----------------------+
                           |
              +------------+-------------+
              v            v             v
        Geometry layer  Spatial layer  QA / render
        B-Rep adapter   semantic query  validation
        mesh adapter    placement       diagnostic jobs
        SDF adapter     contacts        scorecards
        node compiler   dimensions      repair proposals
              |            |             |
              +------------+-------------+
                           |
                           v
               Canonical scene + artifact store
                           |
                           v
                    Review bundle
                           |
                           v
                 Local web viewer only

## 2. Process boundaries

### Control plane
Owns authentication, protocol negotiation, schema discovery, request validation, idempotency, and error normalization. It must not contain geometry-kernel logic.

### Application core
Owns scene identity, operations, branch/version semantics, job lifecycle, multi-agent locks, provenance, and event publication. A tool call is translated into a validated application command before it reaches a geometry backend.

### Geometry layer
Provides adapters for distinct representations:

- **B-Rep:** analytic surfaces, curves, topology, exact solids, and CAD operations.
- **Mesh:** vertices, faces, attributes, subdivision, remeshing, retopology, and mesh repair.
- **SDF / implicit:** sampled or analytic signed-distance fields, blending, offsets, and volumetric booleans.
- **Procedural graph:** declarative, typed nodes compiled into one or more geometry backends.

Do not force every operation through a single triangle mesh. Preserve the source representation and conversion provenance. A conversion can be lossy and must be reported as such.

### Spatial layer
Provides coordinate transforms, bounding volumes, semantic selectors, named connectors, placement verbs, contact tests, clearance measurements, and spatial relationships. It operates on stable entity IDs and uses kernel-specific acceleration where available.

### QA and render layer
Runs geometry linting, diagnostic render passes, visual evaluation, physics/manufacturing checks, and report generation. Each check declares its prerequisites, method, tolerance, status, and limitations.

### Artifact and review layer
Stores immutable scene snapshots, generated assets, logs, reports, and review bundles. The local viewer reads published review artifacts rather than directly manipulating kernel memory.

## 3. Canonical data flow

1. An agent discovers a tool and its JSON schema.
2. The agent sends a request with a request ID, branch ID, expected scene version, and typed parameters.
3. The control plane validates schema, authorization, units, and resource policy.
4. The application core creates an operation record and checks locks/version preconditions.
5. A backend performs the mutation, or a job is queued for expensive work.
6. The core commits a new immutable scene version or returns a structured failure.
7. Events publish the operation result and compact state delta.
8. QA policies run synchronously for cheap checks or asynchronously for expensive checks.
9. The agent queries results, requests diagnostic renders, or starts a repair.
10. On completion, the exporter creates artifacts and the local viewer bundle.

## 4. Scene versions and DAG

A scene version is immutable. A branch is a named mutable reference to a version, not a mutable copy of the geometry itself.

Required primitives:

- snapshot: create a named immutable checkpoint.
- branch.create: create a branch from a version.
- branch.compare: compare two versions by semantic entity, topology, transforms, materials, and metadata.
- branch.merge: merge compatible operations using explicit conflict policies.
- operation.cherry_pick: reapply one operation to another branch after precondition checks.
- branch.rollback: move a branch head to a prior version with an audit record.

Use content-addressed geometry blobs and copy-on-write metadata where practical. Avoid promising sub-millisecond copies for arbitrarily large scenes; snapshot latency depends on metadata size, storage, and whether geometry blobs are already materialized. Benchmark and publish measured limits.

A merge conflict must identify the conflicting entity, fields/geometry domains, source versions, and suggested resolution. Never silently choose one agent's edit.

## 5. Operation and replay model

Each mutation is an atomic operation with:

- globally unique operation_id;
- caller-supplied request_id for idempotency;
- branch_id and expected_scene_version;
- tool name and schema version;
- canonicalized parameters and explicit units;
- deterministic seed and backend version where relevant;
- target entity IDs and lock scope;
- start/end timestamps and resource usage;
- result status, output entity IDs, and resulting scene version;
- provenance links to the requirement or task that motivated it.

Replay must validate the backend and operation schema compatibility. Exact byte identity is not guaranteed across different kernel versions or hardware. Define operation-specific equivalence: exact topology identity, geometric tolerance, or semantic equivalence. Mark any replay as non-deterministic when the backend cannot guarantee identical output.

## 6. Multi-agent concurrency

Use scoped locks on semantic entities and subassemblies. Locks should be lease-based with owner, expiry, scope, and renewal. For disjoint edits, allow concurrent work. For overlapping edits, use optimistic concurrency (expected_scene_version) plus explicit lock acquisition.

Agents must not write directly to shared geometry buffers. The operation engine serializes commits per branch and publishes deltas only after commit. A failed operation must not leave partially mutated scene state.

## 7. Jobs and events

Heavy work—large booleans, simulation, baking, high-resolution rendering, remeshing, and export—runs as jobs.

Job states: queued, running, succeeded, failed, cancel_requested, cancelled, timed_out.

Every job has a stable ID, inputs, branch/version, progress stage, resource accounting, output references, and structured error. Polling is mandatory; webhook callbacks are optional and must be authenticated. The system must not require a webhook for local use.

Events should be compact deltas with monotonically increasing branch sequence numbers. Include an optional full-state resynchronization endpoint when the client misses a delta.

## 8. Storage boundaries

Separate:
- scene metadata and semantic graph;
- immutable geometry blobs;
- source references and imported assets;
- operation/event log;
- temporary job workspace;
- render cache;
- review bundles and exports.

All artifacts carry hashes, sizes, format, source scene version, generator/kernel versions, units, axis convention, and creation operation/job IDs. Temporary data must have retention and cleanup policies.

## 9. Failure model

Failures are classified as validation, conflict, unsupported operation, kernel failure, resource limit, timeout, cancellation, I/O, and internal error. A failure returns a stable code, human-readable message, structured details, retryability, and affected entity/operation references.

A backend crash must not corrupt the last committed scene version. Recovery resumes from the latest durable committed state and operation log. Uncommitted work is discarded or retained only as an explicitly marked diagnostic artifact.
