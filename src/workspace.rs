use serde::Deserialize;
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Deserialize)]
pub(crate) struct Workspace {
    #[serde(rename = "workspace_root")]
    pub root: PathBuf,
    workspace_members: BTreeSet<String>,
    packages: Vec<Package>,
}

#[derive(Deserialize)]
pub(crate) struct Package {
    id: String,
    pub name: String,
    pub manifest_path: PathBuf,
    pub targets: Vec<Target>,
    dependencies: Vec<Dependency>,
}

#[derive(Deserialize)]
struct Dependency {
    name: String,
    rename: Option<String>,
    kind: Option<String>,
    target: Option<String>,
}

impl Package {
    pub fn has_sdk_dependency(&self) -> bool {
        self.dependencies
            .iter()
            .any(|dep| dep.name == "soroban-sdk" && dep.kind.is_none())
    }

    pub fn has_supported_sdk_binding(&self) -> bool {
        self.dependencies.iter().any(|dep| {
            dep.name == "soroban-sdk"
                && dep.kind.is_none()
                && dep.target.is_none()
                && dep
                    .rename
                    .as_deref()
                    .is_none_or(|name| matches!(name, "soroban_sdk" | "soroban-sdk"))
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct Target {
    pub name: String,
    pub src_path: PathBuf,
    kind: Vec<String>,
}

impl Workspace {
    pub fn load(path: &Path) -> Result<Self, String> {
        let manifest = if path.is_dir() {
            path.join("Cargo.toml")
        } else {
            path.to_owned()
        };
        let manifest = manifest
            .canonicalize()
            .map_err(|error| format!("{}: {error}", manifest.display()))?;
        let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
        let output = Command::new(cargo)
            .args([
                "metadata",
                "--offline",
                "--no-deps",
                "--format-version",
                "1",
                "--manifest-path",
            ])
            .arg(&manifest)
            .current_dir(
                manifest
                    .parent()
                    .ok_or("manifest has no parent directory")?,
            )
            .output()
            .map_err(|error| format!("could not run Cargo metadata: {error}"))?;
        if !output.status.success() {
            return Err(format!(
                "Cargo metadata failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let mut workspace: Self = serde_json::from_slice(&output.stdout)
            .map_err(|error| format!("invalid Cargo metadata: {error}"))?;
        workspace.root = workspace
            .root
            .canonicalize()
            .map_err(|error| format!("cannot resolve workspace root: {error}"))?;
        Ok(workspace)
    }

    pub fn libraries(&self) -> impl Iterator<Item = (&Package, &Target)> {
        self.packages
            .iter()
            .filter(|package| self.workspace_members.contains(&package.id))
            .flat_map(|package| {
                package.targets.iter().filter_map(move |target| {
                    target
                        .kind
                        .iter()
                        .any(|kind| {
                            matches!(
                                kind.as_str(),
                                "lib" | "rlib" | "cdylib" | "staticlib" | "dylib"
                            )
                        })
                        .then_some((package, target))
                })
            })
    }
}
