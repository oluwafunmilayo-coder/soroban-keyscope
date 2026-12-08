# Analysis limits

Keyscope analyzes Rust source with Cargo metadata and a syntax tree. It assumes valid source. A complete report means the analyzer found enough information to export a validated sidecar within its supported rules. Compiler name resolution and runtime execution are outside that guarantee.

## Supported

- Cargo workspace-member library targets with a conventional direct Soroban SDK binding. The scan follows ordinary file and inline modules and handles explicit imports and re-exports on supported paths. Test-only `cfg(test)` items are excluded.
- Direct Instance, Persistent and Temporary storage chains on typed SDK `Env` bindings, including simple local environment aliases. The scan follows statically named helpers. Shared helper diagnostics apply to every contract that reaches the helper.
- Concrete symbol constants, selected scalar literals, SDK symbol, string and address constructors, recursively concrete tuple keys, and SDK union enum variants with known fields. A positional variant can produce a typed pattern that describes a family of keys.
- Supported value types from explicit bindings, suffixed literals, common SDK constructors and storage method type arguments. Export requires a consistent type for each key and durability domain.

## Partially supported

- Unevaluated feature and target conditions, skipped macro attributes, and source-layout findings can affect several contracts. When an omitted item cannot be attributed safely, all identifiable contracts in its Cargo target are treated as partial. Separate targets can still export.
- Immutable local key aliases retain known values. Mutable aliases and values determined by reassignment or branch execution can be unresolved. Read value types can remain unknown at an access site even when another access establishes the schema's value type.
- Key constructors and statically named helpers are resolved within the input workspace. Opaque calls visibly receiving a typed environment or its direct clone block the caller's export. Directly nesting a tracked environment in a struct, tuple or array also blocks export. Receiver calls matching local implementations or trait declarations can block export by method name when dispatch cannot be attributed. That guard can flag unrelated receivers with the same method name.
- Storage handles saved in local bindings are reported as unresolved. Key aliases are tracked for supported immutable bindings. The analyzer does not follow reassignment or choose between runtime branches.
- SDK `log!` argument expressions are visited in both statement and expression positions. Other observed opaque macros emit diagnostics. Storage hidden inside dependency bodies, opaque wrappers, unrecognized macro expansions or dispatch without a visible environment can still escape detection.
- User-defined nested fields, generic containers, numeric enums, computed expressions and helper arguments without statically known origin may be unresolved. The Stellar token's allowance key includes a user-defined struct and its stored value is also a user-defined struct. That contract cannot be exported.

## Unsupported

- Macro expansion, custom module paths, external globs, feature and target selection, arbitrary dependency bodies, trait default-method dispatch, and compiler type and borrow checking.
- Cross-contract collision detection and namespace verification.
- Deployed contract addresses, ledger reads, Wasm metadata and runtime storage introspection. Keyscope hands sidecars to Sorobase for downstream validation and decoding.

## Untested

- SDK 30 Wasm builds beyond the pinned `increment` example. The SDK 30 checks for `increment`, `ttl` and `token` run on the SDK host. Protocol 30-specific storage types and live ledger decoding with generated sidecars remain untested. See [verification](EVIDENCE.md) for the versions and checked patterns.
- Full Rust language coverage, platform coverage beyond the tested Linux host, and completeness for contracts using dependency-owned storage.

## Filesystem and Cargo boundary

Use source and Cargo configuration you trust. Analysis invokes your Cargo executable with offline metadata and no dependency resolution. The source reader refuses files whose canonical path leaves the workspace. Output is written to a temporary file in the requested destination directory and persisted only if the destination is new. Output directories follow ordinary filesystem path and symlink semantics.
