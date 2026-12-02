use crate::{Diagnostic, Location};
use proc_macro2::Span;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use syn::{Attribute, Item, UseTree};

pub(crate) type Name = Vec<String>;

pub(crate) struct Module {
    pub name: Name,
    pub file: PathBuf,
    pub items: Vec<Item>,
    imports: BTreeMap<String, Name>,
    sdk_glob: bool,
}

fn import(
    tree: &UseTree,
    mut prefix: Name,
    into: &mut BTreeMap<String, Name>,
    sdk_glob: &mut bool,
) {
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            import(&path.tree, prefix, into, sdk_glob);
        }
        UseTree::Name(name) => {
            let name = name.ident.to_string();
            let alias = if name == "self" {
                prefix.last().cloned().unwrap_or(name)
            } else {
                prefix.push(name.clone());
                name
            };
            into.insert(alias, prefix);
        }
        UseTree::Rename(rename) => {
            if rename.ident != "self" {
                prefix.push(rename.ident.to_string());
            }
            into.insert(rename.rename.to_string(), prefix);
        }
        UseTree::Group(group) => {
            for item in &group.items {
                import(item, prefix.clone(), into, sdk_glob);
            }
        }
        UseTree::Glob(_) => *sdk_glob |= prefix == ["soroban_sdk"],
    }
}

pub(crate) fn segments(path: &syn::Path) -> Name {
    path.segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect()
}

pub(crate) fn qualify(module: &[String], mut path: Name) -> Name {
    let mut base = module.to_vec();
    match path.first().map(String::as_str) {
        Some("crate") => {
            base.clear();
            path.remove(0);
        }
        Some("self") => {
            path.remove(0);
        }
        Some("super") => {
            while path.first().is_some_and(|part| part == "super") {
                if base.pop().is_none() {
                    return vec!["<invalid super>".into()];
                }
                path.remove(0);
            }
        }
        _ => {}
    }
    base.extend(path);
    base
}

impl Module {
    pub fn resolve(&self, path: &syn::Path) -> Name {
        let mut parts = segments(path);
        if path.leading_colon.is_some() {
            return parts;
        }
        if let Some(import) = parts.first().and_then(|name| self.imports.get(name)) {
            let suffix = parts.split_off(1);
            if import.first().is_some_and(|name| name == "soroban_sdk") {
                parts = import.clone();
            } else {
                parts = qualify(&self.name, import.clone());
            }
            parts.extend(suffix);
            return parts;
        }
        if parts.first().is_some_and(|name| name == "soroban_sdk") {
            return parts;
        }
        qualify(&self.name, parts)
    }

    pub fn sdk(&self, path: &syn::Path, name: &str) -> bool {
        self.resolve(path) == ["soroban_sdk", name]
            || (self.sdk_glob && path.is_ident(name) && !self.imports.contains_key(name))
    }

    pub fn has_sdk_attr(&self, attrs: &[Attribute], name: &str) -> bool {
        attrs
            .iter()
            .any(|attribute| self.sdk(attribute.path(), name))
    }
}

pub(crate) fn condition(attrs: &[Attribute]) -> Option<bool> {
    if attrs.iter().any(|attr| {
        attr.path().is_ident("cfg")
            && attr
                .parse_args::<syn::Ident>()
                .is_ok_and(|ident| ident == "test")
    }) {
        Some(false)
    } else if attrs
        .iter()
        .any(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"))
    {
        Some(true)
    } else {
        None
    }
}

pub(crate) fn location(root: &Path, file: &Path, span: Span) -> Location {
    let start = span.start();
    Location {
        file: file
            .strip_prefix(root)
            .unwrap_or(file)
            .to_string_lossy()
            .into(),
        line: start.line,
        column: start.column + 1,
    }
}

pub(crate) struct Sources<'a> {
    pub root: &'a Path,
    pub modules: BTreeMap<Name, Module>,
    pub diagnostics: Vec<Diagnostic>,
    stack: Vec<PathBuf>,
}

impl<'a> Sources<'a> {
    pub fn load(root: &'a Path, entry: &Path) -> Result<Self, String> {
        let mut source = Self {
            root,
            modules: BTreeMap::new(),
            diagnostics: Vec::new(),
            stack: Vec::new(),
        };
        let dir = entry.parent().ok_or("library source path has no parent")?;
        source.read(entry, dir, Vec::new())?;
        Ok(source)
    }

    fn read(&mut self, file: &Path, children: &Path, name: Name) -> Result<(), String> {
        let label = file.strip_prefix(self.root).unwrap_or(file).display();
        let canonical = file
            .canonicalize()
            .map_err(|error| format!("{label}: {error}"))?;
        if !canonical.starts_with(self.root) {
            return Err(format!("{label}: source resolves outside the workspace"));
        }
        if self.stack.contains(&canonical) {
            return Err(format!("{label}: recursive module declaration"));
        }
        let text = fs::read_to_string(&canonical).map_err(|error| format!("{label}: {error}"))?;
        let ast = syn::parse_file(&text).map_err(|error| {
            format!(
                "{label}:{}:{}: {error}",
                error.span().start().line,
                error.span().start().column + 1
            )
        })?;
        self.stack.push(canonical);
        let result = if let Some(conditional) = condition(&ast.attrs) {
            if conditional {
                self.note(
                    file,
                    Span::call_site(),
                    "conditional_source",
                    "file-level conditional compilation was not evaluated",
                );
            }
            Ok(())
        } else {
            self.index(file, children, name, ast.items)
        };
        self.stack.pop();
        result
    }

    fn index(
        &mut self,
        file: &Path,
        children: &Path,
        name: Name,
        items: Vec<Item>,
    ) -> Result<(), String> {
        let mut imports = BTreeMap::new();
        let mut sdk_glob = false;
        for item in &items {
            if let Item::Use(item) = item {
                if condition(&item.attrs).is_none() {
                    import(&item.tree, Vec::new(), &mut imports, &mut sdk_glob);
                }
            }
            if let Item::Mod(module) = item {
                if let Some(conditional) = condition(&module.attrs) {
                    if conditional {
                        self.note(
                            file,
                            module.ident.span(),
                            "conditional_module",
                            "module skipped because cfg was not evaluated",
                        );
                    }
                    continue;
                }
                let ident = module.ident.to_string();
                let mut child = name.clone();
                child.push(ident.clone());
                let directory = children.join(&ident);
                let explicit = module
                    .attrs
                    .iter()
                    .find(|attr| attr.path().is_ident("path"));
                if explicit.is_some() {
                    self.note(
                        file,
                        module.ident.span(),
                        "module_path",
                        "#[path] module needs manual inspection",
                    );
                    continue;
                }
                if let Some((_, items)) = &module.content {
                    self.index(file, &directory, child, items.clone())?;
                } else {
                    let flat = directory.with_extension("rs");
                    let nested = directory.join("mod.rs");
                    match (flat.is_file(), nested.is_file()) {
                        (true, false) => self.read(&flat, &directory, child)?,
                        (false, true) => self.read(&nested, &directory, child)?,
                        _ => {
                            return Err(format!(
                                "{}: missing or ambiguous module {ident}",
                                file.display()
                            ))
                        }
                    }
                }
            }
        }
        let module = Module {
            name: name.clone(),
            file: file.into(),
            items,
            imports,
            sdk_glob,
        };
        if self.modules.insert(name.clone(), module).is_some() {
            return Err(format!("duplicate module {}", name.join("::")));
        }
        Ok(())
    }

    fn note(&mut self, file: &Path, span: Span, code: &str, message: &str) {
        self.diagnostics.push(Diagnostic::new(
            location(self.root, file, span),
            code,
            message,
        ));
    }

    pub fn dereference(&self, mut name: Name) -> Name {
        let mut visited = std::collections::BTreeSet::new();
        while visited.insert(name.clone()) {
            let replacement = (0..name.len()).rev().find_map(|index| {
                let module = self.modules.get(&name[..index])?;
                let import = module.imports.get(&name[index])?;
                let mut full = qualify(&module.name, import.clone());
                full.extend_from_slice(&name[index + 1..]);
                Some(full)
            });
            match replacement {
                Some(next) => name = next,
                None => break,
            }
        }
        name
    }
}
