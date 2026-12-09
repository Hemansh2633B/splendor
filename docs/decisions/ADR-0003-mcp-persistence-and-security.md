# ADR-0003: Shared Rust control plane and local persistence

- Status: Accepted, implementation boundary clarified
- Date: 2026-12-09

Use official `rmcp::ServerHandler` over stdio, axum for HTTP, and one shared Rust
operation dispatcher. Dotted tool names are exposed verbatim. Stdout is exclusively
MCP JSON-RPC; domain errors are application tool errors. Tool discovery includes
JSON schemas; comprehensive runtime JSON Schema enforcement remains unfinished.

SQLite WAL stores immutable scene versions, operation logs, cached responses,
annotations and job metadata. Geometry payloads are SHA-256 addressed JSON files.
Branch mutation publication, operation logging, and response caching share a
transaction. Do not claim cross-process exactly-once behavior or universal atomic
idempotency: non-scene side effects still have a response-cache crash window.

The Rust server binds loopback by default. Explicit environment configuration may
enable a development proxy host. HTTP guards check Host, session tokens, same-origin
browser writes, body limits, and CSP. Artifacts are confined to the data root.
Three.js and GLTFLoader are bundled in tracked `viewer/bundle`, not an excluded
build output directory. No external CDN or mandatory cloud service is used.

See IMPLEMENTATION.md for known filesystem races, job/resource limitations,
currently exposed endpoints, and unverified browser behavior.
