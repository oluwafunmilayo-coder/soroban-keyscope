mod extract;
mod source;
mod workspace;

use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub struct Location {
    pub file: String,
    pub line: usize,
    pub column: usize,
}

#[derive(Clone, Serialize)]
pub struct Diagnostic {
    pub location: Location,
    pub code: String,
    pub message: String,
    pub operation: Option<String>,
    pub blocks_export: bool,
}

impl Diagnostic {
    fn new(location: Location, code: &str, message: &str) -> Self {
        Self {
            location,
            code: code.into(),
            message: message.into(),
            operation: None,
            blocks_export: true,
        }
    }
}

#[derive(Serialize)]
pub struct Contract {
    pub id: String,
    pub declaration: Location,
    pub accesses: Vec<Access>,
    pub diagnostics: Vec<Diagnostic>,
    pub partial: bool,
}

#[derive(Clone, Serialize)]
pub struct Access {
    pub location: Location,
    pub operation: String,
    pub domain: &'static str,
    pub key: Option<Key>,
    pub value_type: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct Key {
    pub name: String,
    pub pattern: Value,
    pub xdr_hex: Option<String>,
    pub confidence: &'static str,
}

#[derive(Serialize)]
pub struct Report {
    pub report_version: u32,
    pub workspace: String,
    pub files_analyzed: Vec<String>,
    pub contracts: Vec<Contract>,
    pub diagnostics: Vec<Diagnostic>,
    pub partial: bool,
}

impl Report {
    pub fn is_partial(&self) -> bool {
        self.partial
    }

    pub fn sidecar(&self, id: &str) -> Result<Value, String> {
        if id.is_empty() {
            return Err("select a full contract ID from analyze".into());
        }
        let mut matches = self.contracts.iter().filter(|contract| contract.id == id);
        let Some(contract) = matches.next() else {
            let candidates: Vec<_> = self
                .contracts
                .iter()
                .filter(|contract| contract.id.rsplit("::").next() == Some(id))
                .map(|contract| contract.id.as_str())
                .collect();
            return Err(if candidates.len() > 1 {
                format!(
                    "ambiguous contract name {id}; use a full ID: {}",
                    candidates.join(", ")
                )
            } else {
                format!("unknown contract {id}; use a full contract ID from analyze")
            });
        };
        if matches.next().is_some() {
            return Err(format!("ambiguous contract ID {id}"));
        }
        if let Some(diagnostic) = contract.diagnostics.iter().find(|d| d.blocks_export) {
            let Location { file, line, column } = &diagnostic.location;
            return Err(format!(
                "{id}: export blocked at {file}:{line}:{column} [{}]: {}",
                diagnostic.code, diagnostic.message
            ));
        }
        contract
            .build_sidecar()
            .map_err(|error| format!("{id}: {error}"))
    }
}

impl Contract {
    fn build_sidecar(&self) -> Result<Value, String> {
        let mut entries: BTreeMap<(&str, String), (&Key, BTreeSet<&str>)> = BTreeMap::new();
        for access in &self.accesses {
            let key = access.key.as_ref().ok_or("unresolved storage key")?;
            let (_, types) = entries
                .entry((access.domain, key.pattern.to_string()))
                .or_insert_with(|| (key, BTreeSet::new()));
            if let Some(value) = &access.value_type {
                types.insert(value);
            }
        }

        let mut name_counts = BTreeMap::new();
        for (key, _) in entries.values() {
            *name_counts.entry(key.name.as_str()).or_insert(0usize) += 1;
        }
        let mut names = BTreeSet::new();
        let keys = entries.into_iter().map(|((domain, _), (key, types))| {
            if types.len() != 1 {
                return Err(format!("{domain} key {} needs one consistent stored value type", key.name));
            }
            let base = if name_counts[key.name.as_str()] == 1 {
                key.name.clone()
            } else {
                format!("{domain}:{}", key.name)
            };
            let mut name = base.clone();
            let mut suffix = 2;
            while !names.insert(name.clone()) {
                name = format!("{base}:{suffix}");
                suffix += 1;
            }
            Ok(json!({"name": name, "durability": domain, "key": key.pattern, "value": types.first()}))
        }).collect::<Result<Vec<_>, String>>()?;
        let result = json!({"storage_schema": 0, "keys": keys});
        validate_sidecar(&result.to_string())?;
        Ok(result)
    }
}

pub fn validate_sidecar(text: &str) -> Result<(), String> {
    use sik_storage_schema_core::{
        api,
        lint::{self, Severity},
    };
    let mut notes = Vec::new();
    let decoder = api::build_decoder(
        None,
        &[api::Named {
            label: "sidecar",
            text,
        }],
        &mut notes,
    )
    .map_err(|error| error.to_string())?;
    let findings = lint::lint(&decoder);
    let errors: Vec<_> = findings
        .iter()
        .filter(|finding| finding.severity != Severity::Info)
        .map(|finding| format!("{}: {}", finding.code, finding.message))
        .chain(notes)
        .collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

pub fn analyze(path: &Path) -> Result<Report, String> {
    let workspace = workspace::Workspace::load(path)?;
    let mut files = BTreeSet::new();
    let mut report = Report {
        report_version: 2,
        workspace: workspace.root.display().to_string(),
        files_analyzed: Vec::new(),
        contracts: Vec::new(),
        diagnostics: Vec::new(),
        partial: false,
    };
    for (package, target) in workspace.libraries() {
        if !package.has_sdk_dependency() {
            continue;
        }
        let sources = source::Sources::load(&workspace.root, &target.src_path)?;
        let manifest = package
            .manifest_path
            .strip_prefix(&workspace.root)
            .unwrap_or(&package.manifest_path);
        if !package.has_supported_sdk_binding()
            || sources
                .modules
                .keys()
                .any(|name| name.last().is_some_and(|part| part == "soroban_sdk"))
        {
            let mut diagnostic = Diagnostic::new(
                Location {
                    file: manifest.display().to_string(),
                    line: 1,
                    column: 1,
                },
                "ambiguous_sdk_binding",
                "renamed, target-specific or shadowed Soroban SDK dependency cannot be resolved",
            );
            diagnostic.blocks_export = false;
            report.diagnostics.push(diagnostic);
            continue;
        }
        let prefix = format!("{}[{}]@{}", package.name, target.name, manifest.display());
        for module in sources.modules.values() {
            files.insert(
                module
                    .file
                    .strip_prefix(&workspace.root)
                    .unwrap_or(&module.file)
                    .display()
                    .to_string(),
            );
        }
        extract::analyze_target(&sources, &prefix, &mut report);
    }
    report.files_analyzed = files.into_iter().collect();
    report.contracts.sort_by(|a, b| a.id.cmp(&b.id));
    report.diagnostics.sort_by(|a, b| {
        (&a.location, &a.code, &a.message).cmp(&(&b.location, &b.code, &b.message))
    });
    if report.contracts.is_empty() {
        let mut diagnostic = Diagnostic::new(
            Location {
                file: "Cargo.toml".into(),
                line: 1,
                column: 1,
            },
            "no_contracts",
            "no supported Soroban contract declarations were found",
        );
        diagnostic.blocks_export = false;
        report.diagnostics.push(diagnostic);
    }
    for contract in &mut report.contracts {
        if contract.diagnostics.iter().all(|d| !d.blocks_export) {
            if let Err(message) = contract.build_sidecar() {
                contract.diagnostics.push(Diagnostic::new(
                    contract.declaration.clone(),
                    "invalid_sidecar",
                    &message,
                ));
            }
        }
        contract.partial = contract.diagnostics.iter().any(|d| d.blocks_export);
    }
    report.partial = !report.diagnostics.is_empty() || report.contracts.iter().any(|c| c.partial);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::validate_sidecar;

    #[test]
    fn sidecar_validation_rejects_undefined_value_types() {
        let input = r#"{"storage_schema":0,"keys":[
            {"name":"CONFIG","durability":"instance","key":{"symbol":"CONFIG"},"value":"MissingType"}
        ]}"#;
        assert!(validate_sidecar(input).unwrap_err().contains("MissingType"));
    }
}
