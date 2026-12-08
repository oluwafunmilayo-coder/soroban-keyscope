# Soroban Keyscope

Keyscope is a Rust CLI that analyzes Soroban Rust workspaces. It traces supported storage calls from contract methods and reports typed key patterns, the Instance, Persistent or Temporary domain, known value types, and source locations. It generates and validates a Sorobase-compatible storage-schema v0 sidecar for a selected contract when the analysis can resolve its schema.

Use it when you inherit a Soroban contract or need to document its storage before a migration. Keyscope derives a draft from ordinary SDK calls and Rust declarations without requiring schema annotations. The draft records Soroban's storage durability domains and Stellar XDR key shapes.

Keyscope connects source-derived drafts to the Sorobase schema ecosystem. SorArk covers storage and upgrade checks. Sorobase defines and consumes the schema format. [Tool comparison and sources](docs/COMPARISON.md)

## Try it

With Rust installed through rustup, clone this repository and run these commands at its root. The example workspace has two crates, three contract declarations and storage in all three domains.

```sh
cargo build --locked
target/debug/soroban-keyscope analyze tests/fixtures/workspace --format text
target/debug/soroban-keyscope sidecar tests/fixtures/workspace \
  --contract 'vault[vault]@vault/Cargo.toml::Vault' --out vault.storage.json
target/debug/soroban-keyscope validate vault.storage.json
```

The analysis prints `Analyzed 5 source files across 3 contracts`. The validator prints `Valid storage-schema v0 sidecar`. The vault sidecar has four entries. `Config` appears in Instance and Persistent storage, `STATE` in Instance storage, and `Owner(Address, Symbol)` in Temporary storage. [Fixture and assertions](tests/behavior.rs)

The pinned and tested toolchain is Rust and Cargo 1.100.1 on Linux. The fixture and baseline SDK reference use Soroban SDK 29.0.1. Source analysis requires Cargo. The external verification workflow also uses Git, Python 3.11 or newer and jq.

To install the binary on your PATH, run `cargo install --locked --path .`. An installed binary also needs Cargo to discover workspace members and library targets.

To run the external demonstration, including the locked SDK 29 reference, SDK 30 host tests and a partial contract that must refuse export, use a new destination:

```sh
bash scripts/verify-flagship.sh target/flagship-demo
```

The workflow saves raw snapshots, generated sidecars, Sorobase lint and decode results, and export refusals under `target/flagship-demo/evidence`. To check your own sidecar independently, run the published Sorobase consumer installed by the workflow:

```sh
target/sorobase-consumer/bin/storage-schema lint --deny-warnings --schema vault.storage.json
```

Run `bash scripts/verify-keeper.sh target/keeper-demo` after the flagship to reproduce the separate Keeper Network comparison. [Evidence and checked outcomes](docs/EVIDENCE.md)

## Commands

| Command | Purpose |
|---|---|
| `analyze <dir-or-manifest> [--format json\|text]` | Report contract IDs, source locations, access sites, patterns and diagnostics. JSON is the default. |
| `sidecar <dir-or-manifest> --contract <id> [--out <new-file>]` | Generate a sidecar for an ID from `analyze`. With no output path, write to stdout. |
| `validate <sidecar.json>` | Check the sidecar against Sorobase's parser and linter. |
| `--help` or `--version` | Show usage or version. |

Exit code 0 means the command completed within its supported scope. An analysis can report a partial workspace and still export a complete contract by its full ID. Code 1 means partial analysis, an unexportable contract, or invalid schema. Code 2 means an input, usage, or I/O error. An existing output file is preserved.

The analyzer handles common direct calls on a typed SDK `Env`, ordinary module trees, and statically named helper calls. When Keyscope detects an unresolved storage pattern, it reports a source diagnostic and blocks export for the affected contract. It deliberately does not expand macros, check cross-contract collisions, inspect Wasm, or read live ledgers. Review features, macros, indirect dispatch and dependency storage separately because some accesses can be hidden from source analysis. [Analysis limits](docs/KNOWN_LIMITATIONS.md) · [Contributor tasks](CONTRIBUTING.md)

Licensed under [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT).
