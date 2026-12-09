# Vendored dependency snapshot

This experimental snapshot targets Linux only. Registry/toolchain distribution
hosts were inaccessible in the development sandbox. Dependency source trees were
bootstrapped from upstream GitHub tags (or branch snapshots when no matching tag
was found); standalone manifests were generated to remove upstream workspace
inheritance. Declared versions therefore do not establish registry-release identity.
Cargo.lock resolves these local source snapshots, not authenticated registry tarballs.

The vendor directory contains actual source used in the Linux build, licenses and
notices where available. Test/example/docs subtrees and duplicate nested workspaces
were pruned to keep this repository below the platform snapshot size limit. Unused
non-Linux placeholder packages from environment bootstrap were removed, together
with their dependency/feature references. They are not shipped as substitute
implementations. Restore audited upstream target dependencies before porting to
Windows/macOS/WASM. The main core crate explicitly rejects non-Linux builds.

`cc/src/target` is renamed `cc/src/target_data` with module path attributes because
the hosting platform excludes directories named `target` from persisted snapshots.
This is a source-directory relocation, not a change to compiler behavior.

Each `.cargo-checksum.json` records local SHA-256 file checksums for reproducibility.
They are NOT evidence of upstream authenticity. Source archive commit provenance
was not retained by the initial environment bootstrap. Before production use:
replace these snapshots with audited, revision-pinned/registry-published versions,
record origins and licenses, run dependency/security review, and retest on each
supported target. Do not publish this as a release-grade supply-chain setup.

The `rustversion/build` and `thiserror/build` source directories are likewise
relocated to `build_support` (with manifest/include paths and local checksums
updated). Directories named `build` are omitted by the hosting snapshot system;
previous incremental caches concealed these missing build scripts. Clean-target
Rust 1.99.0 builds now exercise these sources.
