# Contributing

From the repository root, `bash scripts/verify-all.sh` runs Rust formatting, strict Clippy, the locked build and all tests. Rustup selects the toolchain in `rust-toolchain.toml`. The locked dependencies support reproducible resolution.

Run `cargo test --locked --test behavior` for the fixture suite. The fixture is a source-analysis input. Its Soroban SDK dependency does not enter Keyscope's runtime dependency graph. Run `cargo test --locked --lib` for library tests.

To add a supported pattern, add a fixture storage call with a real SDK receiver. Assert the contract ID, domain, source position, key interpretation and value type. Pair it with a nearby unsupported pattern and verify its diagnostic and exit code. For a sidecar change, parse the exported output with Sorobase and verify the decoded key or exact XDR where applicable. The [README](README.md) shows how to run and validate the flagship output.

Run `bash scripts/verify-flagship.sh target/flagship-demo` with a new destination to check the locked SDK references, rerun the pinned upstream contract tests, and validate sidecars with the published Sorobase CLI. It needs Git, Python 3.11 or newer, jq, and network access for pinned sources and locked packages.

Use this description in the GitHub repository's About field.

> Extract typed storage schemas from Soroban Rust contracts, with source-level diagnostics and Sorobase-compatible sidecar generation.

## Areas for contributions

| Task and why it matters | Expected behavior and acceptance tests | Files and difficulty |
|---|---|---|
| Resolve keys passed through shared helpers. Common storage helpers lose the origin of their arguments. | Keep supported arguments and key patterns separate per caller. Test two contracts passing different keys and a dynamic caller that still receives a blocking diagnostic. | `src/extract.rs`, `tests/behavior.rs`. High. |
| Support nested contract types in storage keys and values. The token allowance schema is blocked today. | Export the upstream allowance key and value with referenced type definitions. Validate with Sorobase and compare key and value XDR against the locked SDK. Refuse missing or ambiguous definitions. | `src/extract.rs`, `src/lib.rs`, `scripts/verify-stellar-examples.py`. High. |
| Evaluate selected Cargo features and targets. Source can describe different layouts in different builds. | Let callers select a configuration. Test two configurations that choose different durability domains and verify source locations. Unsupported predicates continue to block relevant exports. | `src/workspace.rs`, `src/source.rs`, `tests/behavior.rs`. High. |
| Trace immutable storage handles. Saving a handle in a local variable currently prevents export. | Keep the domain of an immutable alias. Add a positive Temporary example and negative examples for reassignment and incompatible branches. Preserve a source diagnostic for unknown handles. | `src/extract.rs`, `tests/behavior.rs`. Medium. |
| Infer selected typed reads. A read-only key may be known to Rust but currently lack a schema value type. | Use supported explicit binding and return annotations. Test read-only export when the type is written in source and refusal for a fully unconstrained read. | `src/extract.rs`, `tests/behavior.rs`. Medium. |
| Analyze opt-in expanded source with provenance. Macro-generated storage is often outside the raw source walk. | Demonstrate a macro-generated key with a traceable source location. Preserve existing macro diagnostics in raw mode and show an explicit error for expansion without a usable source mapping. | `src/source.rs`, `src/workspace.rs`, `tests/behavior.rs`. High. |
