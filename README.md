# Soroban Keyscope

Keyscope reads an existing Soroban Rust workspace and reports the storage keys it can trace from contract methods. It shows which contract uses each key, the Instance, Persistent or Temporary domain, the value type when available, and the source location. For supported contracts it generates a [Sorobase storage-schema v0 sidecar](https://github.com/sorobase/storage-schema) for use with Sorobase's schema tooling.

Use it when you inherit a contract or need to document its storage before a migration. Keyscope derives a draft from ordinary SDK calls and Rust declarations, without requiring schema annotations on the contract. Sorobase supplies the sidecar format, validation and ledger decoding.

## Try it

With Rust installed through rustup, clone this repository and run these commands at its root. The example workspace has two crates, three contract declarations and storage in all three domains.

```sh
cargo build --locked
target/debug/soroban-keyscope analyze tests/fixtures/workspace --format text
target/debug/soroban-keyscope sidecar tests/fixtures/workspace \
  --contract 'vault[vault]@vault/Cargo.toml::Vault' --out vault.storage.json
target/debug/soroban-keyscope validate vault.storage.json
```

The vault sidecar has four entries. `Config` appears in Instance and Persistent storage, `STATE` in Instance storage, and `Owner(Address, Symbol)` in Temporary storage. See the [fixture](tests/fixtures/workspace) and the [assertions](tests/behavior.rs).

To install the binary on your PATH, run `cargo install --locked --path .`. An installed binary also needs Cargo to discover workspace members and library targets.

## Commands

| Command | Purpose |
|---|---|
| `analyze <dir-or-manifest> [--format json\|text]` | Report contract IDs, source locations, access sites, patterns and diagnostics. JSON is the default. |
| `sidecar <dir-or-manifest> --contract <id> [--out <new-file>]` | Generate a sidecar for an ID from `analyze`. With no output path, write to stdout. |
| `validate <sidecar.json>` | Check the sidecar against Sorobase's parser and linter. |
| `--help` or `--version` | Show usage or version. |

Exit code 0 means the command completed within its supported scope. Code 1 means partial analysis, an unexportable contract, or invalid schema. Code 2 means an input, usage, or I/O error. An existing output file is preserved.

The analyzer handles common direct calls on a typed SDK `Env`, ordinary module trees, and statically named helper calls. Feature-dependent code, macro expansions, indirect call dispatch and dependency implementations require further inspection. A typed key pattern can represent a family of keys. See [verification evidence](docs/EVIDENCE.md), [known limitations](docs/KNOWN_LIMITATIONS.md), and the [architecture](docs/architecture.md).

Licensed under [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT).
