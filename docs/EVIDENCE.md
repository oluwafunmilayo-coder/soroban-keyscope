# Verification

## Reproduce the workflow

From the repository root, run:

```sh
bash scripts/verify-flagship.sh target/flagship-demo
```

Use a new output directory. The command runs the locked build, strict Clippy and tests, builds both SDK references, runs the pinned upstream SDK 30 host tests, compares fresh and published snapshots, and runs the published Sorobase CLI. The [Verify workflow](../.github/workflows/verify.yml) runs this command and uploads the evidence even if a check fails.

Within `target/flagship-demo/evidence`, `environment.txt` records the Keyscope HEAD, working-tree status, toolchain and upstream commits. `source.sha256` fingerprints the analyzer sources, verification scripts and SDK reference inputs. `sdk30.commands.log` records commands and exit statuses with separate stdout and stderr files. `stellar/commands.log` preserves the analyzer and validator output, including the token export refusal. `stellar/results.json` records the lockfile versions and comparison results alongside the raw snapshots and generated sidecars.

## SDK and toolchain

The pinned toolchain and the package minimum are Rust and Cargo 1.100.1. The baseline host reference locks Soroban SDK and `soroban-env-host` at 29.0.1, with `stellar-xdr` 28.0.0. Keyscope uses Stellar XDR 28.0.0 directly and validates sidecars through `sik-storage-schema-core` 0.1.0.

The [reference program](experiments/sdk-reference/src/main.rs) exercises the SDK's `ToXdr` implementation for a unit union variant, a positional union variant with an address and a symbol, and a nested concrete tuple. A locked run on 1.100.1 matched the captured bytes. The [behavior tests](../tests/behavior.rs) also compare the analyzer and downstream key construction with those bytes.

## SDK 30 host verification

The SDK 30 manifest runs the same reference program with `soroban-sdk = "=30.0.0"` and its own lockfile. The reference and each upstream example lock `soroban-env-host` 30.0.1 and `stellar-xdr` 30.0.0. The regenerated ledger snapshots record protocol 30. Keyscope and the published Sorobase consumer use XDR 28.0.0 for the checked keys and schemas. [SDK 30 manifest](experiments/sdk30-reference/Cargo.toml)

The test runner exports pinned source, manifests and lockfiles to a scratch directory. It runs `cargo test --locked --lib` for each package to generate fresh snapshots. The comparison checks both fresh and published snapshots against the exported sidecars for the positive cases.

The SDK 30 reference also serializes the regenerated `increment` and `ttl` contract data as `LedgerKey` and `LedgerEntryData` XDR in the RPC response shape. The published Sorobase CLI 0.1.0 reads those bytes with its XDR 28 dependency and the generated sidecars. Strict decode matches Instance `COUNTER` as `u32(3)` and all three TTL entries as `i32` values `1`, `0` and `2` in Instance, Persistent and Temporary storage respectively. The raw inputs and decoded outputs are `*.sdk30.entries.json` and `*.sdk30.decode.json` in the evidence directory. [Stellar SDK RPC response fields](https://stellar.github.io/js-stellar-sdk/reference/network-rpc/)

The local flagship run passed at base commit `b2a8874944678d949e54981858b79f4684cfc94a` with the verification patch in the working tree. The upstream suites passed 1 test for `increment`, 3 for `ttl` and 6 for `token`. Keyscope passed its 14 tests. [Captured results and input hashes](experiments/sdk30-verification.log)

| Behavior | SDK 30 result |
|---|---|
| Instance storage and scalar values | Verified. `increment` exports Instance `COUNTER` with type `u32`. The schema matches the regenerated and published snapshot. |
| All three durability domains and a structured key | Verified. `ttl` exports the unit `#[contracttype]` key `MyKey` with an `i32` value in Instance, Persistent and Temporary storage. Both snapshots match. |
| Selected key encodings | Verified. SDK 30 `ToXdr` reproduced the bytes for the `Config` unit variant, `Owner(Address, Symbol)`, and a concrete nested tuple. The unchanged Keyscope behavior tests compare analyzer and Sorobase-built keys against the same bytes. |
| Sidecar generation and validation | Verified for `increment` and `ttl`. Keyscope's analyze, sidecar and validate commands returned 0. The published Sorobase CLI linted both sidecars with warnings denied. |
| Offline decoding across XDR versions | Verified for the selected protocol 30 host captures. The XDR 28 Sorobase CLI matched four entries from XDR 30, including all three durability domains. |
| Nested user-defined storage types | Unsupported for the token allowance schema. The host snapshot contains a Temporary key with two address fields and a value struct with `i128` and `u32` fields. Keyscope reports three unresolved allowance keys and refuses export with exit 1. No sidecar is written. |
| Protocol 30-specific values and network coverage | Untested. The verification uses the SDK host and selected existing XDR encodings. Live ledger decoding with a sidecar extracted from an SDK 30 contract remains unverified. |

Separately, the earlier `stellar contract build --locked` run with Stellar CLI 30.0.1 built the unmodified, pinned `increment` package with SDK 30.0.0, Rust 1.100.1 and the `wasm32v1-none` target. The optimized Wasm was 570 bytes with SHA-256 `4612d5cbaa351e391f8a7a0ceb192e2c82fb0da3173e552a38ebd98530fa5047`. Sorobase linted it with the generated sidecar and reported no findings. It also reported that the Wasm lacks an embedded storage schema. Further SDK 30 Wasm builds are untested. [SDK 30 build requirements](https://github.com/stellar/rs-soroban-sdk/releases/tag/v30.0.0)

## External projects

The Stellar examples lock Soroban SDK 30.0.0. The scan uses their source and Cargo metadata. The examples are pinned at [`a9a06d13ae5f3c479b045f64f909e54cb01aaa27`](https://github.com/stellar/soroban-examples/tree/a9a06d13ae5f3c479b045f64f909e54cb01aaa27).

| Package | Independent evidence | Result |
|---|---|---|
| `increment` | [Upstream ledger snapshot](experiments/stellar-examples/increment.snapshot.json) | One Instance `COUNTER` symbol with a `u32` value. Zero missing or unexpected rows. |
| `ttl` | [Upstream ledger snapshot](experiments/stellar-examples/ttl.snapshot.json) | Three `MyKey` keys with `i32` values, one per durability domain. Zero missing or unexpected rows. |
| `token` | Source analysis | Nine storage accesses and three unresolved allowance keys. Both analyze and sidecar return exit 1. |

The snapshot comparison uses concrete key shapes, durability domains and value tags. In `token`, `DataKey::Allowance` carries an `AllowanceDataKey` struct, and the stored `AllowanceValue` is also a struct. Both types are outside Keyscope's current schema support.

The Sorobase source and reference captures are pinned at [`4d553efb8b17e9acf418165cccc7aa944ec997b3`](https://github.com/sorobase/storage-schema/tree/4d553efb8b17e9acf418165cccc7aa944ec997b3). The separate published `storage-schema` CLI 0.1.0 lints the generated `increment` and `ttl` sidecars with warnings denied. It decodes the counter from Sorobase's own SDK capture as Instance `COUNTER` of type `u32`, value `3`. The consumer returns the original ScVal key and value XDR in its decode report. This checks how the generated sidecar works in the Sorobase workflow.

The unannotated OpenZeppelin contract in Sorobase's demos is a separate negative case. Keyscope resolves its direct Instance `OWNER` write to `Address`. Dependency-owned storage and macro-generated behavior remain unresolved and prevent exporting the contract. Both upstream repositories are used as read-only inputs.

### Soroban Keeper Network

Run the flagship first to install the pinned Sorobase CLI, then run `bash scripts/verify-keeper.sh target/keeper-demo`. The script checks out the pinned upstream revision and records raw output, exit statuses, a sidecar, the consumer lint result, and the export refusal. It leaves the upstream files intact. [Keeper Network source at `06d5749bee192bea4258a53abaf7e192d245a466`](https://github.com/soroban-tooling/soroban-keeper-network/tree/06d5749bee192bea4258a53abaf7e192d245a466)

- `TimeWindowCondition` exports three Persistent keys from seven accesses. `Start` and `End` store `u64`, and `Initialized` stores `bool`. The source uses an inherent initializer and a trait-implemented contract entry point. Two reads contribute no type, so the schema takes their types from the writes. Keyscope and Sorobase validate the sidecar.
- The workspace reports six partial contracts. The registry exposes storage locations across helper modules but reports unresolved calls, value types, macros and closure bodies. The registry export returns 1 and creates no sidecar. The Time Window export returns 0 from the same workspace report.
- This test checks source analysis and interchange with the consumer. It does not run Keeper contracts, execute migrations or establish adoption. The component declares SDK 22.0.1.

An exploratory scan of Blend Receiver resolved three Instance address writes (`Emitter`, `LPToken` and `BLNDTkn`). Analysis and export returned 1. Contract import, method attributes and dependency calls prevent a complete sidecar. This is a second partial-source observation. [Blend Receiver source at `f3407b6`](https://github.com/zenith-protocols/blend-receiver/tree/f3407b641969638906cc51725a8a586e11125b78)

### Conservative analysis checks

Run `cargo test --locked --test behavior` to check direct shared helpers, opaque calls with an environment or its direct clone, struct and tuple wrappers, receiver dispatch through local traits, aliased handles, branch-assigned keys and opaque macros. The regressions assert contract-scoped, export-blocking diagnostics with source locations and refusal to emit a sidecar. The SDK `log!` expression test checks that a supported storage write inside a macro argument is reported.

At published commit `249ac2192536bde657af82f2cb3cee55f3d255a9`, the cloned argument, struct wrapper, tuple wrapper and trait-default probes returned 0 from export. The current checks return 1 for each. A write inside expression-position `log!` was previously absent from the report. The fixture now asserts the operation, durability and type of that write. The fixtures exercise syntax and export policy rather than dependency execution or compiler resolution. [Behavior regressions](../tests/behavior.rs) · [Analysis limits](KNOWN_LIMITATIONS.md) · [Captured readiness results](experiments/readiness-verification.log)

## Historical evidence

The [verification log](experiments/verification.log) and captured analyses record the earlier report format at `8a130b9b76d6197e9185d730f17aedcbe0803baf` with Rust and Cargo 1.98.1. The [baseline hosted job](https://github.com/oluwafunmilayo-coder/soroban-keyscope/actions/runs/46692123142/job/142802068198) checked `73fe57df57016fd6c774be43157d6262bb5cc932` with Rust and Cargo 1.100.1 and ran eight tests. Its workflow covered the local suite. The flagship artifacts carry the execution SHA of the workflow that generated them.

Verify the retained experiment files with `(cd docs/experiments && sha256sum -c SHA256SUMS)`.
