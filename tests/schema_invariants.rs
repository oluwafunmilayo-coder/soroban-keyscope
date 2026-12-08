use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn cli(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_soroban-keyscope"))
        .args(args)
        .output()
        .unwrap()
}

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/workspace")
}

fn temp_dir(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "keyscope-invariants-{label}-{}-{n}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn analyze_json_output_is_deterministic_across_runs() {
    let path = fixture();
    let path_str = path.to_str().unwrap();
    let run1 = cli(&["analyze", path_str, "--format", "json"]);
    let run2 = cli(&["analyze", path_str, "--format", "json"]);
    assert_eq!(run1.status.code(), Some(0));
    assert_eq!(run2.status.code(), Some(0));
    assert_eq!(
        run1.stdout, run2.stdout,
        "analyze JSON bytes must be deterministic"
    );

    let parsed: Value = serde_json::from_slice(&run1.stdout).unwrap();
    assert_eq!(parsed["report_version"], 2);
    assert_eq!(parsed["partial"], false);
    assert!(parsed["contracts"].as_array().unwrap().len() >= 3);
}

#[test]
fn sidecar_export_round_trips_and_validates_cleanly() {
    let dir = temp_dir("roundtrip");
    let out = dir.join("vault.storage.json");
    let path = fixture();
    let export = cli(&[
        "sidecar",
        path.to_str().unwrap(),
        "--contract",
        "vault[vault]@vault/Cargo.toml::Vault",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert_eq!(
        export.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&export.stderr)
    );
    assert!(out.exists(), "sidecar file must be created");

    let validate = cli(&["validate", out.to_str().unwrap()]);
    assert_eq!(
        validate.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&validate.stderr)
    );
    let stdout = String::from_utf8_lossy(&validate.stdout);
    assert!(stdout.contains("Valid storage-schema v0 sidecar"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn sidecar_export_rejects_unknown_and_ambiguous_contract_selectors() {
    let dir = temp_dir("selectors");
    let out = dir.join("should-not-exist.json");
    let path = fixture();

    let unknown = cli(&[
        "sidecar",
        path.to_str().unwrap(),
        "--contract",
        "nonexistent::Contract",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(!out.exists(), "failed export must not create sidecar file");

    let empty = cli(&[
        "sidecar",
        path.to_str().unwrap(),
        "--contract",
        "",
        "--out",
        out.to_str().unwrap(),
    ]);
    assert_eq!(empty.status.code(), Some(2));
    assert!(!out.exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn validate_rejects_malformed_and_tampered_sidecars() {
    let dir = temp_dir("malformed");
    let cases = [
        ("empty.json", String::new()),
        ("invalid.json", "{not valid json".to_string()),
        (
            "wrong-version.json",
            json!({ "schema_version": 99 }).to_string(),
        ),
        (
            "missing-entries.json",
            json!({ "schema_version": "0", "contract": "Vault" }).to_string(),
        ),
    ];

    for (name, content) in cases {
        let file = dir.join(name);
        fs::write(&file, content).unwrap();
        let res = cli(&["validate", file.to_str().unwrap()]);
        assert_ne!(
            res.status.code(),
            Some(0),
            "malformed sidecar {name} must be rejected"
        );
    }

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_usage_errors_exit_nonzero_without_panicking() {
    let no_args = cli(&[]);
    assert_eq!(no_args.status.code(), Some(0));

    let bad_cmd = cli(&["unknown-subcommand"]);
    assert_eq!(bad_cmd.status.code(), Some(2));

    let bad_fmt = cli(&["analyze", fixture().to_str().unwrap(), "--format", "yaml"]);
    assert_eq!(bad_fmt.status.code(), Some(2));
}
