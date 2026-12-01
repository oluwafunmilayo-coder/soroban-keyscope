# Source-to-sidecar extraction

A maintainer of an existing Soroban Rust contract has to follow storage calls, key constructors and value types across modules before writing a storage-schema sidecar. Keyscope should produce a traceable inventory and export representable entries for one contract. Unknowns must stay visible.

Input is a Cargo workspace or package. The intended output identifies contract declarations and storage call sites, reports unresolved constructs, and generates sidecar v0 for supported patterns. Source analysis has to distinguish used keys from unused declarations. A key parameter such as Address describes a family of values and has no single serialized value.

Sorobase's CLI reads supplied schemas, lints them, injects Wasm sections and decodes ledger entries. Its procedural macros consume explicit schema declarations. Its OpenZeppelin sidecar documents manual authorship. Reuse that format and its consumer. SorArk already parses storage operations and compares layouts for upgrade hazards. Parsing Rust and identifying storage tiers alone provide little differentiation. Keyscope's testable contribution is generation of consumable schema data from unmodified source, with locations and explicit uncertainty. Market demand and adoption remain unverified.

[Schema CLI and macro source](https://github.com/sorobase/storage-schema/tree/4d553efb8b17e9acf418165cccc7aa944ec997b3/crates) · [Hand-written sidecars](https://github.com/sorobase/storage-schema/tree/4d553efb8b17e9acf418165cccc7aa944ec997b3/sidecars) · [SorArk parser](https://docs.rs/sorark-ast/0.4.0/sorark_ast/parser/) · [SDK storage operations](https://docs.rs/soroban-sdk/latest/soroban_sdk/storage/struct.Storage.html)
