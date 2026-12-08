# Soroban storage tools

Last verified December 8, 2026. The comparison covers the pinned public source and documented commands below.

| Tool | Input and analysis | Output and use |
|---|---|---|
| Keyscope | Existing Soroban Rust workspaces. Traces supported SDK storage calls and statically named helpers. Reports storage domain, typed key pattern, known value type and source location. | Generates a Sorobase v0 sidecar for a selected contract without adding annotations to its source. Detected export-blocking uncertainty produces a source diagnostic and prevents export. Coverage depends on supported syntax. |
| SorArk | Rust source or compiled Wasm. Its documented lint checks include storage tier, time to live, resource limits, token conformance and upgrade authorization. | Reports findings and compares old and new versions for storage layout, ABI and event compatibility. Its Wasm inspector reads SEP-0048 metadata. The reviewed commands document no Sorobase sidecar export from ordinary Rust storage calls. |
| Sorobase Storage Schema | Sidecar JSON, Wasm custom sections and annotation-driven schema declarations, including declarations for dependency keys. Reads ledger entry captures and supports read-only RPC decoding. | Defines and encodes `contractstoragev0`, validates sidecars, injects and extracts Wasm sections, and decodes entries. Its linter checks declared schema patterns for overlapping keys, including the documented token and OpenZeppelin balance overlap. |

Keyscope's workflow begins with unannotated Soroban Rust and ends with a reviewable storage schema that Sorobase can validate and consume. The checked versions of SorArk and Sorobase do not document that same workflow. [Keyscope evidence](EVIDENCE.md) · [SorArk CLI at 07cfffc](https://github.com/sorark-labs/sorark/blob/07cfffc99a39e5a8e03e1867ddb6cba528feb590/README.md) · [Sorobase CLI at 4d553ef](https://github.com/sorobase/storage-schema/blob/4d553efb8b17e9acf418165cccc7aa944ec997b3/README.md)
