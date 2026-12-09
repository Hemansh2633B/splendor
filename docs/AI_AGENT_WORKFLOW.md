# AI agent implementation workflow

This document defines how an autonomous coding agent should work on Splendor. It is an execution protocol, not a user tutorial.

## 1. Task input contract

A task should identify:
- goal and expected outcome;
- requirement IDs or feature-catalog numbers;
- repository branch and permitted scope;
- constraints such as language, runtime, hardware, or dependencies;
- acceptance tests and required artifacts;
- whether the task is documentation-only, implementation, or refactoring.

When the task is underspecified, inspect the repository and choose a minimal safe interpretation. Ask only when a missing decision blocks a materially different implementation. Never infer that a feature is already present.

## 2. Repository reconnaissance

Before editing:
1. inspect the directory tree and current branch;
2. inspect project manifests, lockfiles, CI workflows, and existing tests;
3. search for the closest existing abstraction before adding another;
4. identify the current implementation status of the requirement;
5. inspect callers and compatibility boundaries;
6. record relevant constraints and likely regressions.

Do not replace an existing architecture based only on a design preference. Prove the migration need and define compatibility behavior first.

## 3. Plan format

For non-trivial work, create a concise machine-readable task plan with:
- task ID;
- targeted requirement IDs;
- files/modules expected to change;
- dependencies;
- ordered implementation steps;
- tests and measurable acceptance criteria;
- rollback strategy;
- unresolved assumptions.

A plan is not evidence of implementation. Mark each step pending, in progress, blocked, or verified.

## 4. Implementation loop

For every increment:

1. define typed inputs and outputs;
2. validate units, references, preconditions, and resource limits;
3. execute the operation without partially mutating committed scene state;
4. capture diagnostics and provenance;
5. commit an immutable scene version or return a stable error;
6. add tests for positive, negative, boundary, and failure cases;
7. update the relevant protocol/schema documentation;
8. run the targeted tests and inspect the resulting artifacts.

Prefer a small end-to-end capability over many disconnected placeholders.

## 5. Autonomous geometry loop

A modeling agent should follow this control loop:

1. Parse requirements into explicit features, dimensions, relationships, and priorities.
2. Create a scene branch and record the source requirement set.
3. Build a semantic part hierarchy before high-detail geometry.
4. Use named frames, connectors, constraints, and relative placement where possible.
5. Query bounds, dimensions, and clearances after major operations.
6. Run topology and geometric lint checks at checkpoints.
7. Request diagnostic renders when visual inspection adds evidence.
8. Use repair operations on candidate branches, not on the only accepted version.
9. Compare candidates against hard constraints and weighted objectives.
10. Export only from a version whose validation state is explicit.
11. Create a review bundle and return its local URL plus artifact/version identifiers.

## 6. Multi-agent delegation

Sub-agents must receive bounded scopes, explicit entity IDs, branch/version IDs, expected outputs, resource limits, and lock requirements. They must not mutate shared scene buffers directly.

The orchestrator should:
- allocate separate branches for speculative work;
- acquire locks for shared semantic entities;
- reject stale scene versions;
- compare semantic diffs before merging;
- require explicit resolution for conflicting edits;
- record who/what generated each operation.

## 7. VLM critique loop

A vision critic receives labeled diagnostic images plus the source scene version and camera metadata. It returns a structured finding, not a free-form command to mutate the scene.

The builder agent must:
- resolve the finding to a current entity/version;
- verify that the suggested repair addresses the stated issue;
- estimate side effects;
- apply it on a candidate branch;
- run regression checks;
- retain the original branch when the result is worse or inconclusive.

Visual confidence alone cannot establish dimensional, topological, or engineering correctness.

## 8. Completion report

Every completed coding task should report:
- implemented requirement IDs and feature numbers;
- changed files and public API changes;
- tests run with exact outcomes;
- generated artifacts and hashes where applicable;
- known limitations and unsupported cases;
- migration/compatibility notes;
- remaining tasks.

Use only evidence from commands actually executed. If tests were not run, say so. If implementation is partial, label it partial and list the missing acceptance criteria.
