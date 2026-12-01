use serde::Serialize;
use soroban_keyscope::{
    ExtractedContractSchema, FootprintSummary, KeyRulesEngine, RustAstExtractor, StorageAnalyzer,
    StorageDomain, WasmInspector, XdrCollisionFinding, XdrKeyEncoder,
};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Debug, Serialize)]
struct ScanOutput {
    target_path: String,
    domain: StorageDomain,
    files_scanned: usize,
    schemas: Vec<ExtractedContractSchema>,
    collisions: Vec<XdrCollisionFinding>,
}

#[derive(Debug, Serialize)]
struct FootprintCliReport {
    target_path: String,
    domain: StorageDomain,
    files_scanned: usize,
    summary: FootprintSummary,
    estimated_rent_stroops: u64,
    rent_ledgers: u32,
    lint_warnings: Vec<String>,
}

fn print_usage() {
    eprintln!(
        "Usage: soroban-keyscope <command> [options]

Commands:
  scan <path.rs|dir> [--domain persistent|temporary|instance] [--format json|markdown]
      Scan Soroban Rust contract source(s) via syn AST and stellar-xdr ScVal encoding for intra-contract key collisions.
  footprint <path.rs|dir> [--domain persistent|temporary|instance] [--max-instance-bytes N] [--rent-ledgers N] [--format json|markdown]
      Estimate Soroban storage footprint, rent stroops, and lint for instance-size and temporary-storage hazards.
  wasm <file.wasm> [--format json|markdown]
      Inspect a compiled Soroban .wasm binary for contractspecv0 and contractmetav0 custom sections.
"
    );
}

fn collect_rs_files(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.is_file() {
        if path.extension().and_then(|s| s.to_str()) == Some("rs") {
            out.push(path.to_path_buf());
        }
        return Ok(());
    }
    if path.is_dir() {
        let entries = fs::read_dir(path)
            .map_err(|e| format!("failed to read directory {}: {e}", path.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("dir entry error: {e}"))?;
            let p = entry.path();
            if p.is_dir() {
                let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
                if name == "target" || name == ".git" || name == "node_modules" {
                    continue;
                }
                collect_rs_files(&p, out)?;
            } else if p.extension().and_then(|s| s.to_str()) == Some("rs") {
                out.push(p);
            }
        }
        return Ok(());
    }
    Err(format!("path does not exist: {}", path.display()))
}

fn parse_domain(s: &str) -> Result<StorageDomain, String> {
    match s.to_ascii_lowercase().as_str() {
        "persistent" => Ok(StorageDomain::Persistent),
        "temporary" => Ok(StorageDomain::Temporary),
        "instance" => Ok(StorageDomain::Instance),
        other => Err(format!(
            "unsupported domain '{other}' (expected persistent, temporary, or instance)"
        )),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.is_empty() || args[0] == "--help" || args[0] == "-h" {
        print_usage();
        return ExitCode::SUCCESS;
    }

    match args[0].as_str() {
        "scan" => {
            if args.len() < 2 {
                eprintln!("error: scan requires <path.rs|dir>");
                return ExitCode::from(2);
            }
            let target = Path::new(&args[1]);
            let mut domain = StorageDomain::Persistent;
            let mut format = "json";
            let mut out_path: Option<&str> = None;
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--domain" => {
                        if i + 1 >= args.len() {
                            eprintln!("error: --domain requires a value");
                            return ExitCode::from(2);
                        }
                        match parse_domain(&args[i + 1]) {
                            Ok(d) => domain = d,
                            Err(e) => {
                                eprintln!("error: {e}");
                                return ExitCode::from(2);
                            }
                        }
                        i += 2;
                    }
                    "--format" => {
                        if i + 1 >= args.len() {
                            eprintln!("error: --format requires a value (json, markdown, or sarif)");
                            return ExitCode::from(2);
                        }
                        format = args[i + 1].as_str();
                        i += 2;
                    }
                    "--out" => {
                        if i + 1 >= args.len() {
                            eprintln!("error: --out requires a file path");
                            return ExitCode::from(2);
                        }
                        out_path = Some(args[i + 1].as_str());
                        i += 2;
                    }
                    other => {
                        eprintln!("error: unexpected option '{other}'");
                        return ExitCode::from(2);
                    }
                }
            }
            if format != "json" && format != "markdown" && format != "sarif" {
                eprintln!("error: unsupported format '{format}' (expected json, markdown, or sarif)");
                return ExitCode::from(2);
            }

            let mut rs_files = Vec::new();
            if let Err(e) = collect_rs_files(target, &mut rs_files) {
                eprintln!("error: {e}");
                return ExitCode::from(2);
            }
            rs_files.sort();

            let mut schemas = Vec::new();
            let mut all_defs = Vec::new();
            for file in &rs_files {
                let src = match fs::read_to_string(file) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("error: failed to read {}: {e}", file.display());
                        return ExitCode::from(2);
                    }
                };
                let contract_label = file
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("contract")
                    .to_string();
                let contract_id = format!("{} ({})", contract_label, file.display());
                match RustAstExtractor::extract_from_source(&contract_id, &src) {
                    Ok(schema) => {
                        all_defs.extend(RustAstExtractor::to_key_definitions(&schema, domain));
                        schemas.push(schema);
                    }
                    Err(e) => {
                        eprintln!("error: failed to parse {}: {e}", file.display());
                        return ExitCode::from(2);
                    }
                }
            }

            let collisions = match XdrKeyEncoder::detect_intra_contract_xdr_collisions(&all_defs) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("error: XDR collision analysis failed: {e}");
                    return ExitCode::from(2);
                }
            };

            let rendered = if format == "markdown" {
                XdrKeyEncoder::format_collisions_markdown(&collisions)
            } else if format == "sarif" {
                let results: Vec<serde_json::Value> = collisions
                    .iter()
                    .map(|c| {
                        serde_json::json!({
                            "ruleId": "KEYSCOPE-XDR-COLLISION",
                            "level": "error",
                            "message": {
                                "text": format!(
                                    "Intra-contract XDR ScVal collision in {} ({:?}): {} share XDR {}",
                                    c.contract,
                                    c.domain,
                                    c.colliding_descriptions.join(", "),
                                    c.xdr_hex
                                )
                            }
                        })
                    })
                    .collect();
                let sarif = serde_json::json!({
                    "$schema": "https://raw.githubusercontent.com/oasis-tcs/sarif-spec/master/Schemata/sarif-schema-2.1.0.json",
                    "version": "2.1.0",
                    "runs": [{
                        "tool": { "driver": { "name": "soroban-keyscope", "version": env!("CARGO_PKG_VERSION") } },
                        "results": results
                    }]
                });
                serde_json::to_string_pretty(&sarif).unwrap_or_default()
            } else {
                let out = ScanOutput {
                    target_path: target.display().to_string(),
                    domain,
                    files_scanned: rs_files.len(),
                    schemas,
                    collisions: collisions.clone(),
                };
                serde_json::to_string_pretty(&out).unwrap_or_default()
            };
            if let Some(p) = out_path {
                if let Err(e) = fs::write(p, format!("{rendered}\n")) {
                    eprintln!("error: failed to write report to {p}: {e}");
                    return ExitCode::from(2);
                }
            }
            println!("{rendered}");

            if collisions.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        "footprint" => {
            if args.len() < 2 {
                eprintln!("error: footprint requires <path.rs|dir>");
                return ExitCode::from(2);
            }
            let target = Path::new(&args[1]);
            let mut domain = StorageDomain::Persistent;
            let mut max_instance_bytes: usize = 64;
            let mut rent_ledgers: u32 = 100_000;
            let mut format = "json";
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--domain" => {
                        if i + 1 >= args.len() {
                            eprintln!("error: --domain requires a value");
                            return ExitCode::from(2);
                        }
                        match parse_domain(&args[i + 1]) {
                            Ok(d) => domain = d,
                            Err(e) => {
                                eprintln!("error: {e}");
                                return ExitCode::from(2);
                            }
                        }
                        i += 2;
                    }
                    "--max-instance-bytes" => {
                        if i + 1 >= args.len() {
                            eprintln!("error: --max-instance-bytes requires an integer");
                            return ExitCode::from(2);
                        }
                        match args[i + 1].parse::<usize>() {
                            Ok(n) => max_instance_bytes = n,
                            Err(_) => {
                                eprintln!("error: invalid --max-instance-bytes");
                                return ExitCode::from(2);
                            }
                        }
                        i += 2;
                    }
                    "--rent-ledgers" => {
                        if i + 1 >= args.len() {
                            eprintln!("error: --rent-ledgers requires an integer");
                            return ExitCode::from(2);
                        }
                        match args[i + 1].parse::<u32>() {
                            Ok(n) => rent_ledgers = n,
                            Err(_) => {
                                eprintln!("error: invalid --rent-ledgers");
                                return ExitCode::from(2);
                            }
                        }
                        i += 2;
                    }
                    "--format" => {
                        if i + 1 >= args.len() {
                            eprintln!("error: --format requires a value");
                            return ExitCode::from(2);
                        }
                        format = args[i + 1].as_str();
                        i += 2;
                    }
                    other => {
                        eprintln!("error: unexpected option '{other}'");
                        return ExitCode::from(2);
                    }
                }
            }

            let mut rs_files = Vec::new();
            if let Err(e) = collect_rs_files(target, &mut rs_files) {
                eprintln!("error: {e}");
                return ExitCode::from(2);
            }
            rs_files.sort();

            let mut all_defs = Vec::new();
            for file in &rs_files {
                let src = match fs::read_to_string(file) {
                    Ok(s) => s,
                    Err(e) => {
                        eprintln!("error: failed to read {}: {e}", file.display());
                        return ExitCode::from(2);
                    }
                };
                let label = file
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("contract");
                match RustAstExtractor::extract_from_source(label, &src) {
                    Ok(schema) => {
                        all_defs.extend(RustAstExtractor::to_key_definitions(&schema, domain));
                    }
                    Err(e) => {
                        eprintln!("error: failed to parse {}: {e}", file.display());
                        return ExitCode::from(2);
                    }
                }
            }

            let summary = StorageAnalyzer::summarize(&all_defs);
            let is_persistent = domain != StorageDomain::Temporary;
            let estimated_rent_stroops =
                StorageAnalyzer::estimate_rent_stroops(summary.total_bytes, rent_ledgers, is_persistent);
            let mut lint_warnings =
                KeyRulesEngine::lint_instance_storage_keys(&all_defs, max_instance_bytes);
            lint_warnings.extend(KeyRulesEngine::lint_temporary_storage_hazards(&all_defs));

            let report = FootprintCliReport {
                target_path: target.display().to_string(),
                domain,
                files_scanned: rs_files.len(),
                summary,
                estimated_rent_stroops,
                rent_ledgers,
                lint_warnings,
            };

            if format == "markdown" {
                println!(
                    "# Soroban Storage Footprint Report\n\n- **Files Scanned:** {}\n- **Total Keys:** {}\n- **Total Bytes:** {}\n- **Estimated Rent ({} ledgers):** {} stroops\n- **Lint Warnings:** {}\n",
                    report.files_scanned,
                    report.summary.total_keys,
                    report.summary.total_bytes,
                    report.rent_ledgers,
                    report.estimated_rent_stroops,
                    if report.lint_warnings.is_empty() {
                        "none".to_string()
                    } else {
                        report.lint_warnings.join("; ")
                    }
                );
            } else {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&report).unwrap_or_default()
                );
            }

            if report.lint_warnings.is_empty() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
        "wasm" => {
            if args.len() < 2 {
                eprintln!("error: wasm requires <file.wasm>");
                return ExitCode::from(2);
            }
            let wasm_path = Path::new(&args[1]);
            let mut format = "json";
            let mut i = 2;
            while i < args.len() {
                match args[i].as_str() {
                    "--format" => {
                        if i + 1 >= args.len() {
                            eprintln!("error: --format requires a value");
                            return ExitCode::from(2);
                        }
                        format = args[i + 1].as_str();
                        i += 2;
                    }
                    other => {
                        eprintln!("error: unexpected option '{other}'");
                        return ExitCode::from(2);
                    }
                }
            }
            let bytes = match fs::read(wasm_path) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("error: failed to read {}: {e}", wasm_path.display());
                    return ExitCode::from(2);
                }
            };
            match WasmInspector::inspect_wasm_bytes(&bytes) {
                Ok(summary) => {
                    if format == "markdown" {
                        println!("{}", WasmInspector::format_summary_markdown(&summary));
                    } else {
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&summary).unwrap_or_default()
                        );
                    }
                    ExitCode::SUCCESS
                }
                Err(e) => {
                    eprintln!("error: {e}");
                    ExitCode::from(2)
                }
            }
        }
        other => {
            eprintln!("error: unknown command '{other}'");
            print_usage();
            ExitCode::from(2)
        }
    }
}
