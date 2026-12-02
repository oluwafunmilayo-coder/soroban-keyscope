use soroban_keyscope::{analyze, validate_sidecar, Report};
use std::{
    env,
    ffi::OsString,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
};

const USAGE: &str = "Usage:
  soroban-keyscope analyze <workspace-dir|Cargo.toml> [--format json|text]
  soroban-keyscope sidecar <workspace-dir|Cargo.toml> --contract <id> [--out <new-file>]
  soroban-keyscope validate <sidecar.json>

Exit codes: 0 completed, 1 incomplete analysis or invalid sidecar, 2 input or usage error";

fn write_report(report: &Report, format: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    if format == "json" {
        serde_json::to_writer_pretty(&mut out, report)?;
        return writeln!(out);
    }
    writeln!(out, "Workspace {}", report.workspace)?;
    writeln!(
        out,
        "Analyzed {} source files across {} contracts",
        report.files_analyzed.len(),
        report.contracts.len()
    )?;
    for contract in &report.contracts {
        let status = if contract.partial {
            "partial"
        } else {
            "complete"
        };
        writeln!(out, "{} ({status})", contract.id)?;
        for access in &contract.accesses {
            let key = access.key.as_ref().map_or("unresolved", |key| &key.name);
            let value = access.value_type.as_deref().unwrap_or("unknown");
            writeln!(
                out,
                "  {}:{}:{} {} {} {} ({value})",
                access.location.file,
                access.location.line,
                access.location.column,
                access.domain,
                access.operation,
                key
            )?;
        }
        for diagnostic in &contract.diagnostics {
            write_diagnostic(&mut out, "  ", diagnostic)?;
        }
    }
    for diagnostic in &report.diagnostics {
        write_diagnostic(&mut out, "Workspace ", diagnostic)?;
    }
    Ok(())
}

fn write_diagnostic(
    out: &mut impl Write,
    prefix: &str,
    diagnostic: &soroban_keyscope::Diagnostic,
) -> io::Result<()> {
    let location = &diagnostic.location;
    let export = if diagnostic.blocks_export {
        "blocks export"
    } else {
        "workspace finding"
    };
    let operation = diagnostic.operation.as_deref().unwrap_or(&diagnostic.code);
    writeln!(
        out,
        "{prefix}{}:{}:{} [{}; {export}] {}",
        location.file, location.line, location.column, operation, diagnostic.message
    )
}

fn run(mut args: impl Iterator<Item = OsString>) -> Result<u8, String> {
    let command = args.next().unwrap_or_else(|| "--help".into());
    if command == "--help" || command == "-h" {
        println!("{USAGE}");
        return Ok(0);
    }
    if command == "--version" {
        println!("soroban-keyscope {}", env!("CARGO_PKG_VERSION"));
        return Ok(0);
    }

    let path = PathBuf::from(args.next().ok_or("expected a path")?);
    if command == "validate" {
        if args.next().is_some() {
            return Err("validate takes exactly one sidecar path".into());
        }
        let data =
            fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        return match validate_sidecar(&data) {
            Ok(()) => {
                println!("Valid storage-schema v0 sidecar");
                Ok(0)
            }
            Err(error) => {
                eprintln!("{error}");
                Ok(1)
            }
        };
    }

    let mut format = None;
    let mut id = None;
    let mut output = None;
    while let Some(option) = args.next() {
        let value = args
            .next()
            .ok_or_else(|| format!("{} requires a value", option.to_string_lossy()))?;
        match option.to_str() {
            Some("--format") if command == "analyze" && format.is_none() => {
                format = Some(value.into_string().map_err(|_| "--format expects UTF-8")?)
            }
            Some("--contract") if command == "sidecar" && id.is_none() => {
                id = Some(
                    value
                        .into_string()
                        .map_err(|_| "--contract expects UTF-8")?,
                )
            }
            Some("--out") if command == "sidecar" && output.is_none() => {
                output = Some(PathBuf::from(value))
            }
            _ => {
                return Err(format!(
                    "unexpected or repeated option {}",
                    option.to_string_lossy()
                ))
            }
        }
    }

    if command == "analyze" {
        let format = format.as_deref().unwrap_or("json");
        if !matches!(format, "json" | "text") {
            return Err("expected --format json or text".into());
        }
        let report = analyze(&path)?;
        write_report(&report, format).map_err(|error| error.to_string())?;
        return Ok(u8::from(report.is_partial()));
    }
    if command == "sidecar" {
        let id = id
            .filter(|id| !id.is_empty())
            .ok_or("sidecar requires --contract <id> from analyze")?;
        let report = analyze(&path)?;
        match report.sidecar(&id) {
            Ok(schema) => {
                let mut data =
                    serde_json::to_vec_pretty(&schema).map_err(|error| error.to_string())?;
                data.push(b'\n');
                if let Some(output) = output {
                    write_new_file(&output, &data)?;
                } else {
                    io::stdout()
                        .lock()
                        .write_all(&data)
                        .map_err(|error| error.to_string())?;
                }
                eprintln!("Exported {id}");
                return Ok(0);
            }
            Err(error) => {
                eprintln!("{error}");
                return Ok(1);
            }
        }
    }
    Err(format!("unknown command {}", command.to_string_lossy()))
}

fn write_new_file(path: &Path, data: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .filter(|directory| !directory.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    temporary
        .write_all(data)
        .map_err(|error| error.to_string())?;
    temporary
        .persist_noclobber(path)
        .map_err(|error| format!("{}: {}", path.display(), error.error))?;
    Ok(())
}

fn main() -> ExitCode {
    match run(env::args_os().skip(1)) {
        Ok(code) => ExitCode::from(code),
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::from(2)
        }
    }
}
