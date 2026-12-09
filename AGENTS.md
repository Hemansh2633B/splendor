# Instructions for coding agents

You are contributing to Splendor, an AI-native, headless 3D modeling runtime with a local browser review viewer.

## Required reading

Before changing code or documentation, read:

1. README.md
2. docs/PRODUCT_REQUIREMENTS.md
3. docs/ARCHITECTURE.md
4. docs/AI_PROTOCOL.md
5. docs/SCENE_FORMAT.md
6. docs/LOCAL_VIEWER.md
7. docs/SECURITY.md
8. docs/ROADMAP.md
9. docs/FEATURE_CATALOG.md

For a focused task, read the relevant documents fully rather than relying on filenames or summaries.

## Project invariants

- The geometry runtime is headless. Do not introduce a mandatory interactive modeling viewport.
- AI agents are the primary authoring clients. Provide typed, discoverable tool APIs; do not make essential functionality available only through mouse/keyboard UI controls.
- The local webpage is a review surface for completed models, not the primary modeling engine.
- The viewer must work locally and must not require a cloud upload, analytics service, or third-party CDN.
- Preserve semantic scene data: stable entity IDs, hierarchy, units, coordinate frames, feature history, constraints, materials, and provenance.
- Keep B-Rep, mesh, and SDF representations distinct. State explicitly when conversion is lossy.
- Mutations must be atomic, version-aware, auditable, and idempotent where appropriate.
- Expensive operations must run as observable jobs with cancellation and resource limits.
- Untrusted procedural code and imported assets must be treated as hostile input.
- Validation output must distinguish PASS, WARN, FAIL, NOT_RUN, NOT_APPLICABLE, and INCONCLUSIVE.
- Never claim a feature is implemented because it appears in a specification or tool schema.

## Required workflow for every implementation task

1. Inspect the current repository and relevant code before proposing file changes.
2. Identify the requirement IDs and feature-catalog entries addressed by the task.
3. State the implementation boundary, dependencies, and known limitations.
4. Implement the smallest vertical slice that preserves the architecture.
5. Add tests for normal operation, invalid inputs, failure recovery, and resource limits where relevant.
6. Update schemas and documentation in the same change as API behavior.
7. Run the relevant tests and report exact commands/results. Do not invent successful test output.
8. Update the roadmap/feature status only when the implementation and acceptance tests are actually complete.

## API and data rules

- Use stable IDs; do not use array indices as persistent references.
- Declare units and coordinate frames on all dimensional data.
- Validate tool inputs and outputs against versioned schemas.
- Use request IDs for idempotency and expected scene versions for optimistic concurrency.
- Return structured errors with stable codes and retryability.
- Report backend name/version and conversion loss for geometry operations.
- Preserve unknown namespaced metadata during safe schema migrations.
- Never silently reinterpret an unsupported operation as success.

## Viewer rules

- Serve only on loopback by default.
- Restrict file access to the configured artifact root.
- Keep annotation writes separate from scene mutations.
- Pin annotations to the exact scene version and stable entity reference.
- Display the validation state and source version; successful rendering is not proof of validity.
- Do not add a full human-first authoring interface unless the product requirements are deliberately revised.

## Documentation and reporting

Use normative MUST/SHOULD language for contracts. Label examples as illustrative when not implemented. Separate shipped, experimental, deferred, and unsupported behavior. Do not include hidden chain-of-thought; record concise, auditable decisions, assumptions, inputs, and measurements.

For the step-by-step agent task process, see docs/AI_AGENT_WORKFLOW.md.
