# Starting state • 2026-12-01

main, 9b9c98a671c89c53ce97db295f0b8545bb2dad34, tracking the local origin/main reference for oluwafunmilayo-coder/soroban-keyscope. No tracked changes. Ignored Cargo.lock, target, DAY notes and planning files existed. No tracked workflow or license texts. Ignore rules cover build and local planning files.

Rust and Cargo 1.95.0, Linux x86_64. No Soroban SDK dependency. The manifest uses stellar-xdr 28, wasmparser 0.116.1, syn 2, serde, serde_json and thiserror. The baseline used the checkout's ignored lockfile in an isolated git archive. See baseline-checks.log. Build 0, verification script 0 (29 tests), fmt 1, strict clippy 101 (initializer and division lints).

|Severity|State|Finding|
|---|---|---|
|BLOCKER|Incorrect|main.rs recursively labels each Rust file as a contract. Separate modules split one contract. Multiple contracts in one file merge. The AST pass only examines top-level enum declarations.|
|BLOCKER|Incorrect|The scanner reports unused declarations as keys and can report a collision with no storage operations. Domain detection is a substring search. Grouping uses the CLI domain regardless of source.|
|BLOCKER|Absent|No Cargo member discovery, storage call tracing, stored value types, source locations, uncertainty model, or sidecar generator.|
|HIGH|Partial|Tuple arity appears in scan JSON but conversion discards every non-unit variant. Tests do not exercise an actual compiled storage contract.|
|HIGH|Incorrect|xdr_key maps an address to ScString. types.rs defines unrelated private bytes including enum names. The two collision APIs disagree. Footprints use private byte lengths and unsourced 10/3 rent rates.|
|HIGH|Verified within fixture scope|CLI scan emits JSON, Markdown and SARIF and distinguishes exit 0/1 on synthetic files. XDR helper groups ordinary unit unions by supplied contract/domain. These tests supply identity and durability.|
|HIGH|Incorrect|scan --out overwrites files. CLI guide advertises nonexistent RPC, HTML and lint commands. A test requires that obsolete guide.|
|MEDIUM|Insufficiently tested|wasmparser finds named sections. The successful fixture payload is four arbitrary bytes. Schema payload validity and SDK parity unverified.|
|MEDIUM|Partial|ASCII/CSV/HTML reporters, TTL thresholds and mock dump tests exercise presentation and synthetic inputs. No ledger experiment.|
|HIGH|Absent|No tracked lockfile, CI or clean-install proof. Verification defaults to a user-specific target and removes test_snapshots. Tests use shared fixed temp paths.|
|LOW|Absent|Cargo declares Apache-2.0 OR MIT without license texts.|
|HIGH|Impossible to verify from baseline|No independent source-to-schema output, hosted verification of flagship, or network economics provenance.|

The legacy implementation is reproducible as a declaration scanner. Its tests cannot establish a workspace storage schema.
