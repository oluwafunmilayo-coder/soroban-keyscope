# soroban-keyscope

Intra-Contract Soroban Storage Key Collision Verifier (`syn` AST + `stellar-xdr` `ScVal` + `wasmparser`).

## Overview

Soroban isolates contract storage per contract address and per storage domain (`Persistent`, `Temporary`, `Instance`). Identical keys in **different** contracts never collide; however, two `#[contracttype]` enums inside the **same** contract that share a unit variant name (e.g., `AdminKey::Config` and `PoolKey::Config`) serialize to the **exact same** Soroban XDR `ScVec([ScSymbol("Config")])` bytes and silently overwrite each other at runtime.

`soroban-keyscope` provides a runnable CLI to detect intra-contract XDR key collisions directly from Rust contract source files and inspect compiled `.wasm` custom sections:

- **Rust AST + XDR Collision Scanner (`scan`)**: Walks `.rs` files using `syn`, extracts `#[contracttype]` enums, encodes keys into real `stellar-xdr` `ScVal` bytes, and flags exact intra-contract same-domain byte collisions (with zero cross-contract false positives).
- **WASM Custom Section Inspector (`wasm`)**: Parses compiled `.wasm` binaries via `wasmparser` to verify `contractspecv0` and `contractmetav0` custom sections.

See [docs/STORAGE_ISOLATION_MODEL.md](docs/STORAGE_ISOLATION_MODEL.md) for the exact Soroban storage isolation model.

## Build & Run

Requires Rust 1.85+.

```bash
# Scan a Soroban contract file or workspace directory for intra-contract XDR key collisions
cargo run -- scan path/to/contracts --domain persistent --format markdown

# Inspect a compiled Soroban .wasm binary for contractspecv0 / contractmetav0 sections
cargo run -- wasm path/to/contract.wasm --format json
```

## Verification

Run the full unit, AST, XDR, WASM, and E2E CLI test suite:

```bash
cargo test
```

## License

Apache-2.0 OR MIT
