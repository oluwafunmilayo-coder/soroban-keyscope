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
    let diagnostics: Vec<_> = report["diagnostics"]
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
            (13, "unattributed_storage"),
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
    let codes: Vec<_> = report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d["code"].as_str().unwrap())
        .collect();
    assert_eq!(codes, ["unresolved_value", "closure_body"]);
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
    assert_eq!(report["diagnostics"][0]["code"], "method_attribute");
    assert_eq!(report["contracts"][0]["accesses"], json!([]));
}
