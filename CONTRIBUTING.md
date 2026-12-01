# Contributing

From the repository root, `bash scripts/verify-all.sh` runs Rust formatting, strict Clippy, the locked build and all tests. Rustup selects the toolchain in `rust-toolchain.toml`. The locked dependencies support reproducible resolution.

Run `cargo test --locked --test behavior` for the fixture suite. The fixture is a source-analysis input. Its Soroban SDK dependency does not enter Keyscope's runtime dependency graph. Run `cargo test --locked --lib` for library tests.

To add a supported pattern, add a fixture storage call with a real SDK receiver. Assert the contract ID, domain, source position, key interpretation and value type. Pair it with a nearby unsupported pattern and verify its diagnostic and exit code. For a sidecar change, parse the exported output with Sorobase and verify the decoded key or exact XDR where applicable. The [README](README.md) shows how to run and validate the flagship output.
