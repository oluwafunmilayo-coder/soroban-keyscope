# Verification

## Reproduce the workspace fixture

Run `bash scripts/verify-all.sh` from the repository root. The script checks formatting and lints, builds from the lockfile and runs the behavior tests. The tests exercise the CLI and use Sorobase's published `sik-storage-schema-core` to parse a generated sidecar and construct keys. `stellar-xdr` decodes the resulting concrete keys.

The [checksums](experiments/SHA256SUMS) can be checked with `(cd docs/experiments && sha256sum -c SHA256SUMS)`. The [verification log](experiments/verification.log) records the tested revision, compiler, commands and exit codes. The [vault sidecar](experiments/vault.sidecar.json) is the output from the README example.

## Check the SDK encodings

Run the reference program and compare its output with the captured bytes.

```sh
cargo run --locked --manifest-path docs/experiments/sdk-reference/Cargo.toml \
  | diff -u docs/experiments/sdk-reference/xdr.txt -
cargo test --locked --test behavior sorobase_consumes_schema_and_builds_keys
```

The [reference program](experiments/sdk-reference/src/main.rs) uses Soroban SDK 29.0.1 and its `ToXdr` implementation. It encodes the same `Config` and `Owner(Address, Symbol)` variants used by the fixture, plus a nested tuple with an address, a symbol and a string. The captured reference ran with Rust and Cargo 1.95.0 on x86_64 Linux. The behavior test compares its exact bytes against the analyzer and against keys built by Sorobase from the sidecar.

## Check an independent project

The Stellar examples are pinned at [`a9a06d13ae5f3c479b045f64f909e54cb01aaa27`](https://github.com/stellar/soroban-examples/tree/a9a06d13ae5f3c479b045f64f909e54cb01aaa27). With a clean checkout of that revision and a built Keyscope binary, run the following command. The final argument must name a new directory.

```sh
python3 scripts/verify-stellar-examples.py target/debug/soroban-keyscope \
  /path/to/soroban-examples ./example-results
```

| Package | Compared with | Result |
|---|---|---|
| `increment` | Upstream SDK ledger snapshot | One Instance `COUNTER` symbol with a `u32` value. Zero missing or unexpected rows. |
| `ttl` | Upstream SDK ledger snapshot | Three `MyKey` union keys with `i32` values. Instance, Persistent and Temporary remain distinct. Zero missing or unexpected rows. |
| `token` | Source inspection | Nine storage access sites. Six resolve to the Instance admin or Persistent balance patterns. Three allowance accesses have unresolved keys. Dependency storage is outside this scan. Exit 1. |

The upstream snapshot comparison checks concrete sidecar key shapes, domains and value tags. The snapshots come from upstream's SDK tests. The experiment reads the published snapshots and does not rerun those tests. The [captured reports and sidecars](experiments/stellar-examples) normalize the absolute workspace root to the package name. All source locations are relative to that package.

OpenZeppelin's [ownable example](https://github.com/OpenZeppelin/stellar-contracts/tree/122209bad50fef4da5fef87187ad01b24509eb82/examples/ownable) was inspected as a candidate. It mixes a directly stored counter with ownership state provided by a dependency and includes a procedural method attribute. The SDK snapshots above provide a narrower comparison with independent expected rows.

The [pinned Sorobase implementation](https://github.com/sorobase/storage-schema/tree/4d553efb8b17e9acf418165cccc7aa944ec997b3) includes explicit annotations, hand-written sidecars and a consumer CLI. Keyscope supplies sidecars from source access patterns, using that consumer's format. [SorArk](https://docs.rs/sorark-ast/0.4.0/sorark_ast/parser/) overlaps in source analysis and storage-operation detection. Its published workflow uses that analysis for linting and upgrade diffs.
