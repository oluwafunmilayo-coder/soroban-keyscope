# Contributing

From the repository root, `bash scripts/verify-all.sh` runs Rust formatting, strict Clippy, the locked build and all tests. Rustup selects the toolchain in `rust-toolchain.toml`. The locked dependencies support reproducible resolution.

Run `cargo test --locked --test behavior` for the fixture suite. The fixture is a source-analysis input. Its Soroban SDK dependency does not enter Keyscope's runtime dependency graph. Run `cargo test --locked --lib` for library tests.

To add a supported pattern, add a fixture storage call with a real SDK receiver. Assert the contract ID, domain, source position, key interpretation and value type. Pair it with a nearby unsupported pattern and verify its diagnostic and exit code. For a sidecar change, parse the exported output with Sorobase and verify the decoded key or exact XDR where applicable. The [README](README.md) shows how to run and validate the flagship output.

Run `bash scripts/verify-flagship.sh target/flagship-demo` with a new destination to check the locked SDK references, rerun the pinned upstream contract tests, and validate sidecars with the published Sorobase CLI. It needs Git, Python 3.11 or newer, jq, and network access for pinned sources and locked packages.

Use this description in the GitHub repository's About field.

> Extract typed storage schemas from Soroban Rust contracts, with source-level diagnostics and Sorobase-compatible sidecar generation.

## Areas for contributions

| Problem | Expected behavior and source area | Acceptance test |
|---|---|---|
| Storage keys forwarded into a shared helper lose their origin. | Resolve direct argument bindings at call sites in `src/extract.rs`, keeping different callers' keys and contract identities separate. | Two contracts call the same helper with different keys. A dynamic caller still gets an unresolved finding. |
| The token example's allowance key contains a contracttype struct. | Resolve nested UDT fields in `src/extract.rs` and include the referenced definitions in the sidecar from `src/lib.rs`. | An allowance key with two addresses and a struct value passes Sorobase validation and matches SDK XDR. Unsupported or competing type definitions block export. |
| Feature-dependent definitions are skipped. | Add a documented Cargo target and feature selection to `src/workspace.rs` and use it for supported `cfg` predicates in `src/source.rs`. | Two builds enable different definitions with the same name. Each configuration reports its own source locations and domain. Unknown predicates stay partial. |
| Stored handles lose the domain at later method calls. | Track local alias provenance in `src/extract.rs` and invalidate it on reassignment or ambiguous control flow. | An immutable alias resolves to Temporary storage. Reassignment across branches produces a diagnostic instead of a guessed domain. |
| A read can have a value type supplied by its Rust context. | Resolve supported explicit binding or return annotations in `src/extract.rs` and retain unknowns when context is insufficient. | A read-only key with a typed read exports. A fully unconstrained read stays unknown and cannot become a sidecar entry. |
| Some proc macros generate storage calls or declarations. | Add an opt-in input mode for expanded Rust in `src/source.rs` with source provenance. | A macro-generated access resolves in expanded input. Raw mode keeps an uncertainty diagnostic and expanded findings retain usable locations. |
