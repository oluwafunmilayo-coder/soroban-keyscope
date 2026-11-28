# Soroban Storage Isolation & Collision Model

## Per-Contract Isolation
Soroban isolates persistent, temporary, and instance storage strictly by contract ID. Identical serialized keys in **two different contracts** never collide and are explicitly ignored by `soroban-keyscope`.

## Intra-Contract XDR `ScVal` Collisions
Within a **single contract and storage domain**, two distinct `#[contracttype]` enums that share an identical unit variant name (e.g. `VaultKey::Admin` and `ModuleKey::Admin`) serialize to the exact same Soroban XDR `ScVec([ScSymbol("Admin")])` byte sequence—causing silent state overwrites.

`soroban-keyscope` parses Rust contract sources via `syn` (`src/ast_extractor.rs`), encodes canonical XDR bytes via `stellar-xdr 28` (`src/xdr_key.rs`), and inspects compiled `.wasm` custom sections via `wasmparser` (`src/wasm_inspector.rs`).
