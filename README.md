# Soroban Keyscope

Keyscope reads an existing Soroban Rust workspace and reports the storage keys it can trace from contract methods. It shows which contract uses each key, the Instance, Persistent or Temporary domain, the value type when available, and the source location. For supported contracts it generates a [Sorobase storage-schema v0 sidecar](https://github.com/sorobase/storage-schema) for use with Sorobase's schema tooling.

Use it as a Soroban contract maintainer when you inherit a contract or need to document its storage before a migration. Keyscope derives a draft from ordinary SDK calls and Rust declarations, without requiring schema annotations on the contract. Sorobase supplies the sidecar format, validation and ledger decoding.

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

The pinned and tested toolchain is Rust and Cargo 1.100.1 on Linux. The fixture and independent SDK reference use Soroban SDK 29.0.1. Source analysis requires Cargo. The external verification workflow also uses Git, Python 3 and jq.

To install the binary on your PATH, run `cargo install --locked --path .`. An installed binary also needs Cargo to discover workspace members and library targets.

To run the external demonstration, including a partial contract that must refuse export, use a new destination:

```sh
bash scripts/verify-flagship.sh target/flagship-demo
```

The comparison reports, raw SDK snapshots and Sorobase results are saved under `target/flagship-demo/evidence`. See [verification](docs/EVIDENCE.md) for what each comparison covers.

## Commands

| Command | Purpose |
|---|---|
| `analyze <dir-or-manifest> [--format json\|text]` | Report contract IDs, source locations, access sites, patterns and diagnostics. JSON is the default. |
| `sidecar <dir-or-manifest> --contract <id> [--out <new-file>]` | Generate a sidecar for an ID from `analyze`. With no output path, write to stdout. |
| `validate <sidecar.json>` | Check the sidecar against Sorobase's parser and linter. |
| `--help` or `--version` | Show usage or version. |

Exit code 0 means the command completed within its supported scope. An analysis can report a partial workspace and still export a complete contract by its full ID. Code 1 means partial analysis, an unexportable contract, or invalid schema. Code 2 means an input, usage, or I/O error. An existing output file is preserved.

The analyzer handles common direct calls on a typed SDK `Env`, ordinary module trees, and statically named helper calls. Feature-dependent code, macro expansions, indirect call dispatch and dependency implementations require further inspection. A typed key pattern can represent a family of keys. See [verification evidence](docs/EVIDENCE.md), [known limitations](docs/KNOWN_LIMITATIONS.md), and the [architecture](docs/architecture.md).

Licensed under [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT).
