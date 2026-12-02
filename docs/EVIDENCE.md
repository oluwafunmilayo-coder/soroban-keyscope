# Verification

## Reproduce the workflow

From the repository root, run:

```sh
bash scripts/verify-flagship.sh target/flagship-demo
```

Use a new output directory. The command runs the locked build, strict Clippy and tests, rebuilds the independent SDK reference, fetches pinned upstream sources, compares their snapshots and runs the published Sorobase CLI. It saves the environment, analysis, sidecars, raw input data, consumer results and export refusals in `target/flagship-demo/evidence`. The [Verify workflow](../.github/workflows/verify.yml) runs the same command.

## SDK and toolchain

The pinned toolchain and the package minimum are Rust and Cargo 1.100.1. The locked SDK reference uses 29.0.1 and runs on the host. Keyscope itself has no Soroban SDK dependency. Its sidecar validation uses `sik-storage-schema-core` 0.1.0 and Stellar XDR 28.0.0.

The [reference program](experiments/sdk-reference/src/main.rs) exercises the SDK's `ToXdr` implementation for a unit union variant, a positional union variant with an address and a symbol, and a nested concrete tuple. A locked run on 1.100.1 matched the captured bytes. The [behavior tests](../tests/behavior.rs) also compare the analyzer and downstream key construction with those bytes.

A temporary host probe changed only the reference program's SDK requirement to `=30.0.0` and reproduced all three encodings. This is evidence for those key encodings on SDK 30. The reference stays on SDK 29.0.1 because that is the locked path checked in the full workflow with the published consumer. SDK 30 changes the protocol XDR dependency and requires [Stellar CLI 30 or newer to build contracts](https://github.com/stellar/rs-soroban-sdk/releases/tag/v30.0.0). Separately, `stellar contract build --locked` from Stellar CLI 30.0.1 built the unmodified, pinned `increment` package with SDK 30.0.0, Rust 1.100.1 and the `wasm32v1-none` target. The optimized Wasm was 570 bytes with SHA-256 `4612d5cbaa351e391f8a7a0ceb192e2c82fb0da3173e552a38ebd98530fa5047`. Sorobase linted the Wasm with the generated sidecar and reported no findings. It noted that the Wasm has no embedded storage schema. Protocol 30-specific value encodings remain untested.

## External projects

The Stellar examples lock Soroban SDK 30.0.0. The scan uses their source and Cargo metadata. The examples are pinned at [`a9a06d13ae5f3c479b045f64f909e54cb01aaa27`](https://github.com/stellar/soroban-examples/tree/a9a06d13ae5f3c479b045f64f909e54cb01aaa27).

| Package | Independent evidence | Result |
|---|---|---|
| `increment` | [Upstream ledger snapshot](experiments/stellar-examples/increment.snapshot.json) | One Instance `COUNTER` symbol with a `u32` value. Zero missing or unexpected rows. |
| `ttl` | [Upstream ledger snapshot](experiments/stellar-examples/ttl.snapshot.json) | Three `MyKey` keys with `i32` values, one per durability domain. Zero missing or unexpected rows. |
| `token` | Source analysis | Nine storage accesses and three unresolved allowance keys. Both analyze and sidecar return exit 1. |

The comparison reads snapshots published by upstream SDK tests. It compares concrete key shapes, domains and value tags. The script does not execute those upstream tests. In `token`, `DataKey::Allowance` carries an `AllowanceDataKey` struct, and the stored `AllowanceValue` is also a struct. The analyzer currently resolves neither user-defined type for this schema.

The Sorobase source and reference captures are pinned at [`4d553efb8b17e9acf418165cccc7aa944ec997b3`](https://github.com/sorobase/storage-schema/tree/4d553efb8b17e9acf418165cccc7aa944ec997b3). The separate published `storage-schema` CLI 0.1.0 lints the generated `increment` and `ttl` sidecars with warnings denied. It decodes the counter from Sorobase's own SDK capture as Instance `COUNTER` of type `u32`, value `3`. The consumer returns the original ScVal key and value XDR in its decode report. This checks how the generated sidecar works in the Sorobase workflow.

The unannotated OpenZeppelin contract in Sorobase's demos is a separate negative case. Keyscope resolves its direct Instance `OWNER` write to `Address`. Dependency-owned storage and macro-generated behavior remain unresolved and prevent exporting the contract. Both upstream repositories are used as read-only inputs.

Keyscope derives sidecars from Rust source. Sorobase defines the schema and handles the downstream ledger workflow. [SorArk](https://docs.rs/sorark-ast/0.4.0/sorark_ast/parser/) also analyzes Soroban storage operations and uses that analysis for linting and upgrade diffs.

## Historical evidence

The [verification log](experiments/verification.log) and captured analyses record the earlier report format at `8a130b9b76d6197e9185d730f17aedcbe0803baf` with Rust and Cargo 1.98.1. The [baseline hosted job](https://github.com/oluwafunmilayo-coder/soroban-keyscope/actions/runs/46692123142/job/142802068198) checked `73fe57df57016fd6c774be43157d6262bb5cc932` with Rust and Cargo 1.100.1 and ran eight tests. Its workflow covered the local suite. The flagship artifacts carry the execution SHA of the workflow that generated them.

Verify the retained experiment files with `(cd docs/experiments && sha256sum -c SHA256SUMS)`.
