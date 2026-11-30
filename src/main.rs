use serde::Serialize;
use soroban_keyscope::{
    ExtractedContractSchema, RustAstExtractor, StorageDomain, WasmInspector, XdrCollisionFinding,
    XdrKeyEncoder,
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

fn print_usage() {
    eprintln!(
        "Usage: soroban-keyscope <command> [options]

Commands:
  scan <path.rs|dir> [--domain persistent|temporary|instance] [--format json|markdown]
      Scan Soroban Rust contract source(s) via syn AST and stellar-xdr ScVal encoding for intra-contract key collisions.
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
                            eprintln!("error: --format requires a value (json or markdown)");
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
            if format != "json" && format != "markdown" {
                eprintln!("error: unsupported format '{format}' (expected json or markdown)");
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

            if format == "markdown" {
                println!("{}", XdrKeyEncoder::format_collisions_markdown(&collisions));
            } else {
                let out = ScanOutput {
                    target_path: target.display().to_string(),
                    domain,
                    files_scanned: rs_files.len(),
                    schemas,
                    collisions: collisions.clone(),
                };
                println!(
                    "{}",
                    serde_json::to_string_pretty(&out).unwrap_or_default()
                );
            }

            if collisions.is_empty() {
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
