use std::fs;
use std::process::Command;

#[test]
fn cli_scan_detects_intra_contract_collision_and_ignores_cross_contract_isolation() {
    let bin = env!("CARGO_BIN_EXE_soroban-keyscope");
    let dir = std::env::temp_dir().join("soroban_keyscope_cli_e2e_scan");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    // Two separate contracts with identical Config key -> ZERO collisions (Soroban isolates per contract)
    fs::write(
        dir.join("vault_a.rs"),
        "#[contracttype]\npub enum VaultKey { Config, Admin }\n",
    )
    .unwrap();
    fs::write(
        dir.join("vault_b.rs"),
        "#[contracttype]\npub enum OtherKey { Config, Owner }\n",
    )
    .unwrap();

    let clean_out = Command::new(bin)
        .args(["scan", dir.to_str().unwrap(), "--domain", "persistent", "--format", "json"])
        .output()
        .unwrap();
    assert!(
        clean_out.status.success(),
        "expected clean exit 0 for cross-contract keys, stderr={}",
        String::from_utf8_lossy(&clean_out.stderr)
    );
    let clean_json: serde_json::Value = serde_json::from_slice(&clean_out.stdout).unwrap();
    assert_eq!(clean_json["files_scanned"], 2);
    assert_eq!(clean_json["collisions"].as_array().unwrap().len(), 0);

    // Add a contract with two distinct #[contracttype] enums both defining unit variant `Config` -> MUST collide!
    fs::write(
        dir.join("colliding.rs"),
        "#[contracttype]\npub enum AdminKey { Config }\n#[contracttype]\npub enum PoolKey { Config }\n",
    )
    .unwrap();

    let col_out = Command::new(bin)
        .args(["scan", dir.to_str().unwrap(), "--format", "json"])
        .output()
        .unwrap();
    assert_eq!(col_out.status.code(), Some(1));
    let col_json: serde_json::Value = serde_json::from_slice(&col_out.stdout).unwrap();
    assert_eq!(col_json["collisions"].as_array().unwrap().len(), 1);

    let md_out = Command::new(bin)
        .args(["scan", dir.to_str().unwrap(), "--format", "markdown"])
        .output()
        .unwrap();
    assert_eq!(md_out.status.code(), Some(1));
    assert!(String::from_utf8(md_out.stdout).unwrap().contains("Config"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cli_wasm_inspects_custom_sections() {
    let bin = env!("CARGO_BIN_EXE_soroban-keyscope");
    let wasm_path = std::env::temp_dir().join("soroban_keyscope_cli_e2e.wasm");
    // Minimal valid WASM module with a custom section named "contractspecv0"
    let mut wasm = vec![0x00, 0x61, 0x73, 0x6d, 0x01, 0x00, 0x00, 0x00];
    let name = b"contractspecv0";
    let payload = b"demo";
    let section_len = 1 + name.len() + payload.len();
    wasm.push(0x00); // custom section id
    wasm.push(section_len as u8);
    wasm.push(name.len() as u8);
    wasm.extend_from_slice(name);
    wasm.extend_from_slice(payload);
    fs::write(&wasm_path, &wasm).unwrap();

    let out = Command::new(bin)
        .args(["wasm", wasm_path.to_str().unwrap(), "--format", "json"])
        .output()
        .unwrap();
    let _ = fs::remove_file(&wasm_path);

    assert!(out.status.success(), "stderr={}", String::from_utf8_lossy(&out.stderr));
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["has_contract_spec"], true);
    assert_eq!(json["spec_section_bytes"], 4);
}

#[test]
fn cli_footprint_reports_rent_and_flags_temporary_storage_hazards() {
    let bin = env!("CARGO_BIN_EXE_soroban-keyscope");
    let file = std::env::temp_dir().join("soroban_keyscope_footprint_hazard.rs");
    fs::write(
        &file,
        "#[contracttype]\npub enum VaultKey { Admin, Config, Counter }\n",
    )
    .unwrap();

    // Persistent domain -> clean (exit 0)
    let ok_out = Command::new(bin)
        .args([
            "footprint",
            file.to_str().unwrap(),
            "--domain",
            "persistent",
            "--rent-ledgers",
            "50000",
        ])
        .output()
        .unwrap();
    assert!(
        ok_out.status.success(),
        "stderr={}",
        String::from_utf8_lossy(&ok_out.stderr)
    );
    let ok_json: serde_json::Value = serde_json::from_slice(&ok_out.stdout).unwrap();
    assert_eq!(ok_json["summary"]["total_keys"], 3);
    assert!(ok_json["estimated_rent_stroops"].as_u64().unwrap() > 0);

    // Temporary domain with Admin/Config -> hazard warning (exit 1)
    let warn_out = Command::new(bin)
        .args([
            "footprint",
            file.to_str().unwrap(),
            "--domain",
            "temporary",
            "--format",
            "json",
        ])
        .output()
        .unwrap();
    let _ = fs::remove_file(&file);

    assert_eq!(warn_out.status.code(), Some(1));
    let warn_json: serde_json::Value = serde_json::from_slice(&warn_out.stdout).unwrap();
    assert_eq!(warn_json["lint_warnings"].as_array().unwrap().len(), 2);
}

#[test]
fn cli_scan_sarif_and_out_file_export() {
    let bin = env!("CARGO_BIN_EXE_soroban-keyscope");
    let src_file = std::env::temp_dir().join("soroban_keyscope_sarif_src.rs");
    let sarif_file = std::env::temp_dir().join("soroban_keyscope_scan.sarif.json");
    let _ = fs::remove_file(&sarif_file);

    fs::write(
        &src_file,
        "#[contracttype]\npub enum A { State }\n#[contracttype]\npub enum B { State }\n",
    )
    .unwrap();

    let out = Command::new(bin)
        .args([
            "scan",
            src_file.to_str().unwrap(),
            "--format",
            "sarif",
            "--out",
            sarif_file.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    let _ = fs::remove_file(&src_file);

    assert_eq!(out.status.code(), Some(1));
    let sarif: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&sarif_file).unwrap()).unwrap();
    let _ = fs::remove_file(&sarif_file);
    assert_eq!(sarif["version"], "2.1.0");
    assert_eq!(sarif["runs"][0]["results"].as_array().unwrap().len(), 1);
}
