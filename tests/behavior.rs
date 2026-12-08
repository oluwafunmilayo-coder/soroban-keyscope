use serde_json::{json, Value};
use sik_storage_schema_core::{ledger, sidecar};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
use stellar_xdr::{Limits, ReadXdr, ScVal, WriteXdr};

fn cli(path: &Path, command: &str, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_soroban-keyscope"))
        .arg(command)
        .arg(path)
        .args(options)
        .output()
        .unwrap()
}

fn code(result: &Output, expected: i32) {
    assert_eq!(
        result.status.code(),
        Some(expected),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
}

fn output(result: Output, expected: i32) -> Value {
    code(&result, expected);
    serde_json::from_slice(&result.stdout).unwrap()
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/workspace")
}

#[test]
fn discovers_contracts_and_module_accesses_with_exact_domains() {
    let path = fixture();
    let report = output(cli(&path, "analyze", &[]), 0);
    assert_eq!(
        report,
        output(
            cli(&path.join("Cargo.toml"), "analyze", &["--format", "json"]),
            0
        )
    );
    assert_eq!(report["diagnostics"], json!([]));
    assert_eq!(report["partial"], false);
    assert_eq!(
        report["files_analyzed"],
        json!([
            "registry/src/lib.rs",
            "vault/src/keys.rs",
            "vault/src/keys/nested.rs",
            "vault/src/lib.rs",
            "vault/src/writes.rs",
        ])
    );
    let contracts = report["contracts"].as_array().unwrap();
    assert_eq!(
        contracts
            .iter()
            .map(|contract| contract["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        [
            "registry[registry]@registry/Cargo.toml::Registry",
            "vault[vault]@vault/Cargo.toml::Vault",
            "vault[vault]@vault/Cargo.toml::other::Other",
        ]
    );
    assert_eq!(
        contracts[1]["declaration"],
        json!({"file":"vault/src/lib.rs","line":12,"column":12})
    );
    let accesses = contracts[1]["accesses"].as_array().unwrap();
    let cases: Vec<_> = accesses
        .iter()
        .map(|access| {
            (
                &access["key"]["name"],
                &access["domain"],
                &access["operation"],
                &access["value_type"],
            )
        })
        .collect();
    assert_eq!(
        json!(cases),
        json!([
            ["keys::nested::Key::Config", "instance", "set", "bool"],
            ["keys::nested::Key::Config", "persistent", "set", "bool"],
            ["STATE", "instance", "set", "u32"],
            ["STATE", "instance", "get", "u32"],
            ["keys::nested::Key::Owner", "temporary", "set", "i128"],
        ])
    );
    assert_eq!(
        accesses[4]["location"],
        json!({"file":"vault/src/writes.rs","line":6,"column":31})
    );
    assert_eq!(
        accesses[4]["key"]["pattern"],
        json!({"tagged":{"tag":"Owner","fields":["Address","Symbol"]}})
    );
    assert!(accesses[4]["key"]["xdr_hex"].is_null());
    assert_eq!(accesses[0]["key"]["xdr_hex"], accesses[1]["key"]["xdr_hex"]);
    assert_eq!(contracts[2]["accesses"].as_array().unwrap().len(), 1);
    for (index, domain, value) in [(0, "instance", "bool"), (2, "instance", "u32")] {
        let id = contracts[index]["id"].as_str().unwrap();
        assert_eq!(contracts[index]["partial"], false);
        let schema = output(cli(&path, "sidecar", &["--contract", id]), 0);
        assert_eq!(schema["keys"].as_array().unwrap().len(), 1);
        assert_eq!(schema["keys"][0]["durability"], domain);
        assert_eq!(schema["keys"][0]["value"], value);
    }
}

#[test]
fn sorobase_consumes_schema_and_builds_keys() {
    let path = fixture();
    let contract = "vault[vault]@vault/Cargo.toml::Vault";
    let result = cli(&path, "sidecar", &["--contract", contract]);
    code(&result, 0);
    let schema = sidecar::parse(std::str::from_utf8(&result.stdout).unwrap()).unwrap();
    let keys = schema.keys;
    assert_eq!(keys.len(), 4);
    assert_eq!(
        keys.iter()
            .map(|key| key.name.as_str())
            .collect::<std::collections::BTreeSet<_>>(),
        [
            "STATE",
            "instance:keys::nested::Key::Config",
            "persistent:keys::nested::Key::Config",
            "keys::nested::Key::Owner"
        ]
        .into_iter()
        .collect()
    );

    let temporary = keys.iter().find(|key| key.name.ends_with("Owner")).unwrap();
    let address = "CAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAD2KM";
    let key = ledger::build_key_val(temporary, &[address.into(), "TAG".into()]).unwrap();
    assert_eq!(
        serde_json::to_value(key).unwrap(),
        json!({"vec":[{"symbol":"Owner"},{"address":address},{"symbol":"TAG"}]})
    );

    let sdk_hex = |label: &str| {
        include_str!("../docs/experiments/sdk-reference/xdr.txt")
            .lines()
            .filter_map(|line| line.split_once(' '))
            .find_map(|(name, hex)| (name == label).then_some(hex))
            .unwrap()
    };
    let unit = keys
        .iter()
        .find(|key| key.name.ends_with("Config"))
        .unwrap();
    let unit = ledger::build_key_val(unit, &[]).unwrap();
    let encode = |value: &ScVal| {
        value
            .to_xdr(Limits::none())
            .unwrap()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    assert_eq!(encode(&unit), sdk_hex("Config"));
    let owner = ledger::build_key_val(temporary, &[address.into(), "TAG".into()]).unwrap();
    assert_eq!(encode(&owner), sdk_hex("Owner"));

    let report = output(cli(&path, "analyze", &[]), 0);
    let key = &report["contracts"][0]["accesses"][0]["key"];
    assert_eq!(key["xdr_hex"], sdk_hex("Nested"));
    assert_eq!(
        report["contracts"][1]["accesses"][0]["key"]["xdr_hex"],
        sdk_hex("Config")
    );
    let hex = key["xdr_hex"].as_str().unwrap().as_bytes();
    let bytes: Vec<_> = hex
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    let decoded = ScVal::from_xdr(bytes, Limits::none()).unwrap();
    assert_eq!(
        serde_json::to_value(decoded).unwrap(),
        json!({"vec":[{"address":address},{"vec":[{"symbol":"KEY"},{"string":"KEY"}]}]})
    );
}

fn single_package(source: &str) -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    fs::create_dir(directory.path().join("src")).unwrap();
    fs::write(
        directory.path().join("Cargo.toml"),
        "[package]\nname = \"negative\"\nversion = \"0.0.0\"\nedition = \"2021\"\n[dependencies]\nsoroban-sdk = \"=29.0.1\"\n",
    )
    .unwrap();
    fs::write(directory.path().join("src/lib.rs"), source).unwrap();
    directory
}

#[test]
fn reports_unresolved_patterns_and_refuses_partial_export() {
    let path = single_package(
        r#"
use soroban_sdk::{contract, contractimpl, contracttype, Env};

#[contracttype]
enum Key { Unsupported(Custom), Inactive }

#[contract]
struct A;
#[contract]
struct B;

fn without_caller(env: Env) {
    env.storage().instance().set(&true, &1u32);
}

#[contractimpl]
impl A {
    fn private(env: Env) {}
    pub fn inspect(env: Env) {
        env.storage().instance().set(&missing::Key::State, &true);
        env.storage().persistent().set(&Key::Unsupported(value()), &true);
        env.storage().temporary().set(&choose_key!(), &false);
        let handle = env.storage().instance();
        handle.set(&true, &false);
    }
}

#[cfg(feature = "alternative")]
mod feature_only;
"#,
    );
    let report = output(cli(path.path(), "analyze", &[]), 1);
    assert_eq!(
        report["contracts"][0]["accesses"].as_array().unwrap().len(),
        3
    );
    assert_eq!(report["contracts"][1]["accesses"], json!([]));
    assert_eq!(report["diagnostics"][0]["code"], "unattributed_storage");
    assert_eq!(report["diagnostics"][0]["blocks_export"], false);
    let diagnostics: Vec<_> = report["contracts"][0]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| {
            (
                d["location"]["line"].as_u64().unwrap(),
                d["code"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        diagnostics,
        [
            (20, "unresolved_key"),
            (21, "unresolved_key"),
            (22, "unresolved_key"),
            (22, "expression_macro"),
            (23, "unresolved_storage"),
            (29, "conditional_module"),
        ]
    );
    let output = path.path().join("sidecar.json");
    let result = cli(
        path.path(),
        "sidecar",
        &[
            "--contract",
            "negative[negative]@Cargo.toml::A",
            "--out",
            output.to_str().unwrap(),
        ],
    );
    code(&result, 1);
    assert!(!output.exists());
}

#[test]
fn invalid_input_and_existing_output_have_distinct_errors() {
    let path = single_package("pub fn broken {");
    code(&cli(path.path(), "analyze", &[]), 2);
    fs::write(path.path().join("Cargo.toml"), "bad = [").unwrap();
    code(&cli(path.path(), "analyze", &[]), 2);
    fs::write(
        path.path().join("Cargo.toml"),
        "[workspace]\nmembers = [\"absent\"]\n",
    )
    .unwrap();
    code(&cli(path.path(), "analyze", &[]), 2);

    let sidecar = path.path().join("sidecar.json");
    fs::write(&sidecar, "{\"storage_schema\":7,\"keys\":[]}").unwrap();
    code(&cli(&sidecar, "validate", &[]), 1);
    let result = cli(
        &fixture(),
        "sidecar",
        &[
            "--contract",
            "vault[vault]@vault/Cargo.toml::Vault",
            "--out",
            sidecar.to_str().unwrap(),
        ],
    );
    code(&result, 2);
    assert_eq!(
        fs::read_to_string(sidecar).unwrap(),
        "{\"storage_schema\":7,\"keys\":[]}"
    );
}

#[test]
fn ambiguous_sdk_binding_cannot_create_contract_identity() {
    let path = single_package(
        r#"
mod soroban_sdk {}
#[soroban_sdk::contract]
struct Decoy;
"#,
    );
    let report = output(cli(path.path(), "analyze", &[]), 1);
    assert_eq!(report["contracts"], json!([]));
    assert_eq!(report["diagnostics"][0]["code"], "ambiguous_sdk_binding");
    assert_eq!(report["diagnostics"][1]["code"], "no_contracts");
}

#[test]
fn does_not_infer_types_from_unrelated_getters_or_follow_uninvoked_closures() {
    let path = single_package(
        r#"
use soroban_sdk::{contract, contractimpl, Env};
#[contract]
struct A;
#[contractimpl]
impl A {
    pub fn write(env: Env) {
        let unrelated = Foo;
        let value = unrelated.get::<(), u32>().unwrap();
        env.storage().instance().set(&true, &value);
        let never_called = || env.storage().instance().set(&false, &true);
    }
}
struct Foo;
impl Foo {
    fn get<K, V>(&self) -> Option<bool> { Some(true) }
}
"#,
    );
    let report = output(cli(path.path(), "analyze", &[]), 1);
    let accesses = report["contracts"][0]["accesses"].as_array().unwrap();
    assert_eq!(accesses.len(), 1);
    assert!(accesses[0]["value_type"].is_null());
    let codes: Vec<_> = report["contracts"][0]["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect();
    assert_eq!(
        codes,
        [
            "unresolved_method_dispatch",
            "unresolved_value",
            "closure_body"
        ]
    );
}

#[test]
fn attributes_that_can_rewrite_methods_make_analysis_partial() {
    let path = single_package(
        r#"
use soroban_sdk::{contract, contractimpl, Env};
#[contract]
struct A;
#[contractimpl]
impl A {
    #[access_gate]
    pub fn gated(env: Env) { env.storage().instance().set(&true, &true); }
}
"#,
    );
    let report = output(cli(path.path(), "analyze", &[]), 1);
    assert_eq!(
        report["contracts"][0]["diagnostics"][0]["code"],
        "method_attribute"
    );
    assert_eq!(report["contracts"][0]["accesses"], json!([]));
}

#[test]
fn workspace_findings_and_other_contracts_do_not_block_selected_export() {
    let path = single_package(
        r#"
use soroban_sdk::{contract, contractimpl, Env};

#[contract]
struct Complete;
#[contractimpl]
impl Complete {
    pub fn store(env: Env) {
        env.storage().instance().set(&true, &1u32);
    }
}

#[contract]
struct Partial;
#[contractimpl]
impl Partial {
    pub fn store(env: Env, dynamic_key: u32) {
        env.storage().persistent().set(&dynamic_key, &true);
    }

    pub fn maintenance(env: Env) {
        env.storage().instance().extend_ttl_with_limits(16, 1, 16);
    }
}

fn never_called(env: Env) {
    env.storage().temporary().set(&true, &false);
}
"#,
    );
    let report = output(cli(path.path(), "analyze", &[]), 1);
    assert_eq!(report["partial"], true);
    assert_eq!(report["diagnostics"][0]["code"], "unattributed_storage");
    assert_eq!(report["diagnostics"][0]["blocks_export"], false);
    let complete = &report["contracts"][0];
    let partial = &report["contracts"][1];
    assert_eq!(complete["partial"], false);
    assert_eq!(complete["diagnostics"], json!([]));
    assert_eq!(partial["partial"], true);
    let unresolved = &partial["diagnostics"][0];
    assert_eq!(unresolved["code"], "unresolved_key");
    assert_eq!(unresolved["operation"], "set");
    assert_eq!(unresolved["blocks_export"], true);
    assert_eq!(unresolved["location"]["file"], "src/lib.rs");
    assert_eq!(unresolved["location"]["line"], 18);
    let unsupported = &partial["diagnostics"][1];
    assert_eq!(unsupported["code"], "unsupported_storage_operation");
    assert_eq!(unsupported["operation"], "extend_ttl_with_limits");
    let id = complete["id"].as_str().unwrap();
    let first = cli(path.path(), "sidecar", &["--contract", id]);
    code(&first, 0);
    assert!(String::from_utf8_lossy(&first.stderr).contains(id));
    let second = cli(path.path(), "sidecar", &["--contract", id]);
    code(&second, 0);
    assert_eq!(first.stdout, second.stdout);
    let schema: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(schema["keys"].as_array().unwrap().len(), 1);
    assert_eq!(schema["keys"][0]["durability"], "instance");
    assert_eq!(schema["keys"][0]["value"], "u32");
    let id = partial["id"].as_str().unwrap();
    let refused = cli(path.path(), "sidecar", &["--contract", id]);
    code(&refused, 1);
    assert!(refused.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&refused.stderr);
    assert!(stderr.contains(id));
    assert!(stderr.contains("unresolved_key"));
    let human = cli(path.path(), "analyze", &["--format", "text"]);
    code(&human, 1);
    let text = String::from_utf8_lossy(&human.stdout);
    assert!(text.contains(&format!("{id} (partial)")));
    assert!(text.contains("set; blocks export"));
}

#[test]
fn shared_helper_uncertainty_blocks_each_caller_and_selection_is_exact() {
    let path = single_package(
        r#"
use soroban_sdk::Env;

fn store(env: Env, dynamic_key: u32) {
    env.storage().persistent().set(&dynamic_key, &true);
}

mod one {
    use soroban_sdk::{contract, contractimpl, Env};
    #[contract]
    pub struct Same;
    #[contractimpl]
    impl Same {
        pub fn put(env: Env) { crate::store(env, 1); }
    }
}

mod two {
    use soroban_sdk::{contract, contractimpl, Env};
    #[contract]
    pub struct Same;
    #[contractimpl]
    impl Same {
        pub fn put(env: Env) { crate::store(env, 2); }
    }
}
"#,
    );
    let report = output(cli(path.path(), "analyze", &[]), 1);
    let contracts = report["contracts"].as_array().unwrap();
    assert_eq!(contracts.len(), 2);
    for contract in contracts {
        assert_eq!(contract["partial"], true);
        assert_eq!(contract["diagnostics"][0]["code"], "unresolved_key");
        let id = contract["id"].as_str().unwrap();
        code(&cli(path.path(), "sidecar", &["--contract", id]), 1);
    }
    let missing = cli(path.path(), "sidecar", &[]);
    code(&missing, 2);
    assert!(String::from_utf8_lossy(&missing.stderr).contains("requires --contract"));
    let ambiguous = cli(path.path(), "sidecar", &["--contract", "Same"]);
    code(&ambiguous, 1);
    let message = String::from_utf8_lossy(&ambiguous.stderr);
    assert!(message.contains("ambiguous contract name Same"));
    for contract in contracts {
        assert!(message.contains(contract["id"].as_str().unwrap()));
    }
    let unknown = cli(path.path(), "sidecar", &["--contract", "absent"]);
    code(&unknown, 1);
    assert!(String::from_utf8_lossy(&unknown.stderr).contains("unknown contract absent"));
}

#[test]
fn rejects_conflicting_value_types_for_an_exported_key() {
    let path = single_package(
        r#"
use soroban_sdk::{contract, contractimpl, Env};
#[contract]
struct Conflicting;
#[contractimpl]
impl Conflicting {
    pub fn store(env: Env) {
        env.storage().instance().set(&true, &1u32);
        env.storage().instance().set(&true, &false);
    }
}
"#,
    );
    let report = output(cli(path.path(), "analyze", &[]), 1);
    let contract = &report["contracts"][0];
    assert_eq!(contract["partial"], true);
    assert_eq!(contract["diagnostics"][0]["code"], "invalid_sidecar");
    assert!(contract["diagnostics"][0]["message"]
        .as_str()
        .unwrap()
        .contains("one consistent stored value type"));
    let id = contract["id"].as_str().unwrap();
    let result = cli(path.path(), "sidecar", &["--contract", id]);
    code(&result, 1);
    assert!(result.stdout.is_empty());
}

#[test]
fn sdk_aliases_resolve_without_guessing_contextual_integers() {
    let path = single_package(
        r#"
use soroban_sdk::{contract, contractimpl, Env};

#[contract]
struct Complete;
#[contractimpl]
impl Complete {
    pub fn store(env: Env) {
        let alias = env.clone();
        let key = true;
        alias.storage().instance().set(&key, &1u32);
    }
}

#[contract]
struct Contextual;
#[contractimpl]
impl Contextual {
    pub fn store(env: Env) {
        let value = -1;
        let _: i64 = value;
        env.storage().instance().set(&true, &value);
    }
}
"#,
    );
    let report = output(cli(path.path(), "analyze", &[]), 1);
    let complete = &report["contracts"][0];
    assert_eq!(complete["partial"], false);
    assert_eq!(complete["accesses"][0]["value_type"], "u32");
    let contextual = &report["contracts"][1];
    assert_eq!(contextual["partial"], true);
    assert!(contextual["accesses"][0]["value_type"].is_null());
    assert_eq!(contextual["diagnostics"][0]["code"], "unresolved_value");
}

#[cfg(unix)]
#[test]
fn refuses_source_symlinks_that_leave_the_workspace() {
    let source = single_package("pub fn go() {}");
    let path = single_package("mod external;");
    std::os::unix::fs::symlink(
        source.path().join("src/lib.rs"),
        path.path().join("src/external.rs"),
    )
    .unwrap();
    let result = cli(path.path(), "analyze", &[]);
    code(&result, 2);
    assert!(String::from_utf8_lossy(&result.stderr)
        .contains("src/external.rs: source resolves outside the workspace"));
}

#[test]
fn local_receiver_dispatch_cannot_hide_storage_from_an_export() {
    let path = single_package(
        r#"
use soroban_sdk::{contract, contractimpl, Env};

struct Holder { env: Env }
impl Holder {
    fn store(&self) {
        self.env.storage().persistent().set(&5u32, &true);
    }
}


#[contract]
struct Contract;
#[contractimpl]
impl Contract {
    pub fn store(env: Env) {
        env.storage().instance().set(&true, &1u32);
        Holder { env }.store();
    }
}
"#,
    );
    let report = output(cli(path.path(), "analyze", &[]), 1);
    let contract = &report["contracts"][0];
    let diagnostic = contract["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["code"] == "unresolved_method_dispatch")
        .unwrap();
    assert_eq!(contract["partial"], true);
    assert_eq!(contract["accesses"][0]["domain"], "instance");
    assert_eq!(diagnostic["code"], "unresolved_method_dispatch");
    assert_eq!(diagnostic["operation"], "store");
    assert_eq!(diagnostic["blocks_export"], true);
    let id = contract["id"].as_str().unwrap();
    let refused = cli(path.path(), "sidecar", &["--contract", id]);
    code(&refused, 1);
    assert!(refused.stdout.is_empty());
}

#[test]
fn opaque_calls_and_macros_cannot_hide_visible_storage() {
    for (body, code_name, operation) in [
        ("dependency::write(env.clone());", "unresolved_env_call", None),
        ("let context = Context { env }; dependency::write(context);", "unresolved_env_container", None),
        ("let context = (env, true); dependency::write(context);", "unresolved_env_container", None),
        ("let context = dependency::get_context(); context.flush();", "unresolved_method_dispatch", Some("flush")),
        ("let callback: fn(Env) = store; callback(env);", "unresolved_env_call", None),
        ("dependency::write(env);", "unresolved_env_call", None),
        ("let storage = env.storage().persistent(); storage.set(&5u32, &true);", "unresolved_storage", Some("storage")),
        ("let storage = env.clone().storage().persistent(); storage.set(&5u32, &true);", "unresolved_storage", Some("storage")),
        ("let mut key = 5u32; if flag { key = 6u32; } env.storage().temporary().set(&key, &true);", "unresolved_key", Some("set")),
        ("hidden_storage!(env);", "statement_macro", None),
    ] {
        let source = format!(
            r#"
use soroban_sdk::{{contract, contractimpl, Env}};
struct Context {{ env: Env }}
trait Flush {{
    fn flush(&self) {{ store(Env::default()); }}
}}
impl Flush for Context {{}}
fn store(env: Env) {{ env.storage().persistent().set(&5u32, &true); }}
macro_rules! hidden_storage {{ ($env:ident) => {{ store($env) }}; }}
#[contract]
struct Contract;
#[contractimpl]
impl Contract {{
    pub fn put(env: Env, flag: bool) {{
        env.storage().instance().set(&true, &1u32);
        {body}
    }}
}}
"#
        );
        let path = single_package(&source);
        let analyzed = cli(path.path(), "analyze", &[]);
        assert_eq!(analyzed.status.code(), Some(1), "source: {body}");
        let report = output(analyzed, 1);
        let contract = &report["contracts"][0];
        assert!(contract["diagnostics"].as_array().unwrap().iter().any(|item| {
            item["code"] == code_name
                && item["operation"].as_str() == operation
                && item["location"]["file"] == "src/lib.rs"
                && item["blocks_export"] == true
        }), "source: {body}\n{report}");
        let id = contract["id"].as_str().unwrap();
        let refused = cli(path.path(), "sidecar", &["--contract", id]);
        code(&refused, 1);
        assert!(refused.stdout.is_empty());
    }
}

#[test]
fn sdk_log_arguments_are_analyzed_in_expression_position() {
    let path = single_package(
        r#"
use soroban_sdk::{contract, contractimpl, log, Env};
#[contract]
struct Contract;
#[contractimpl]
impl Contract {
    pub fn put(env: Env) {
        let () = log!(&env, "value: {}", {
            env.storage().instance().set(&5u32, &true);
            1u32
        });
    }
}
"#,
    );
    let result = output(cli(path.path(), "analyze", &[]), 0);
    let accesses = result["contracts"][0]["accesses"].as_array().unwrap();
    assert_eq!(accesses.len(), 1);
    assert_eq!(accesses[0]["operation"], "set");
    assert_eq!(accesses[0]["domain"], "instance");
    assert_eq!(accesses[0]["value_type"], "bool");
}
