use crate::{
    source::{condition, location, Module, Name, Sources},
    Access, Contract, Diagnostic, Key, Location, Report,
};
use proc_macro2::Span;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use stellar_xdr::{Limits, ScAddress, ScString, ScSymbol, ScVal, ScVec, WriteXdr};
use syn::{
    spanned::Spanned,
    visit::{self, Visit},
    *,
};

struct Function<'a> {
    module: &'a Module,
    signature: &'a Signature,
    body: &'a Block,
    owner: Option<Name>,
    entry: bool,
}

struct Index<'a> {
    sources: &'a Sources<'a>,
    contracts: BTreeMap<Name, Location>,
    functions: BTreeMap<Name, Function<'a>>,
    enums: BTreeMap<Name, (&'a Module, &'a ItemEnum)>,
    constants: BTreeMap<Name, (&'a Module, &'a ItemConst)>,
}

fn named(module: &Module, ident: &Ident) -> Name {
    let mut name = module.name.clone();
    name.push(ident.to_string());
    name
}

fn has_unknown_attribute(module: &Module, attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        ![
            "contract",
            "contractimpl",
            "contracttype",
            "contracterror",
            "contractevent",
        ]
        .iter()
        .any(|name| module.sdk(attr.path(), name))
            && ![
                "doc",
                "derive",
                "repr",
                "allow",
                "deny",
                "warn",
                "forbid",
                "inline",
                "must_use",
                "deprecated",
                "non_exhaustive",
                "cold",
                "test",
                "should_panic",
            ]
            .iter()
            .any(|name| attr.path().is_ident(name))
    })
}

pub(crate) fn analyze_target(sources: &Sources<'_>, prefix: &str, report: &mut Report) {
    let mut index = Index {
        sources,
        contracts: BTreeMap::new(),
        functions: BTreeMap::new(),
        constants: BTreeMap::new(),
        enums: BTreeMap::new(),
    };
    let mut target_diagnostics = sources.diagnostics.clone();
    let mut method_diagnostics: BTreeMap<Name, Vec<Diagnostic>> = BTreeMap::new();
    let mut receiver_methods = BTreeSet::new();
    for module in sources.modules.values() {
        for item in &module.items {
            if let Item::Trait(item) = item {
                receiver_methods.extend(item.items.iter().filter_map(|member| match member {
                    TraitItem::Fn(method) if method.sig.receiver().is_some() => {
                        Some(method.sig.ident.to_string())
                    }
                    _ => None,
                }));
            }
            let attrs = match item {
                Item::Struct(item) => &item.attrs,
                Item::Enum(item) => &item.attrs,
                Item::Const(item) => &item.attrs,
                Item::Fn(item) => &item.attrs,
                Item::Use(item) => &item.attrs,
                Item::Impl(item) => &item.attrs,
                Item::Macro(item) => &item.attrs,
                _ => continue,
            };
            if let Some(conditional) = condition(attrs) {
                if conditional {
                    target_diagnostics.push(index.note(
                        module,
                        item.span(),
                        "conditional_item",
                        "item skipped because cfg was not evaluated",
                    ));
                }
                continue;
            }
            if has_unknown_attribute(module, attrs) {
                target_diagnostics.push(index.note(
                    module,
                    item.span(),
                    "item_attribute",
                    "unknown attribute could change the analyzed source",
                ));
                continue;
            }
            match item {
                Item::Struct(item) if module.has_sdk_attr(&item.attrs, "contract") => {
                    index.contracts.insert(
                        named(module, &item.ident),
                        index.loc(module, item.ident.span()),
                    );
                }
                Item::Enum(item) if module.has_sdk_attr(&item.attrs, "contracttype") => {
                    index
                        .enums
                        .insert(named(module, &item.ident), (module, item));
                }
                Item::Const(item) => {
                    index
                        .constants
                        .insert(named(module, &item.ident), (module, item));
                }
                Item::Fn(item) => {
                    index.functions.insert(
                        named(module, &item.sig.ident),
                        Function {
                            module,
                            signature: &item.sig,
                            body: &item.block,
                            owner: None,
                            entry: false,
                        },
                    );
                }
                Item::Impl(item) => {
                    let Type::Path(owner) = item.self_ty.as_ref() else {
                        continue;
                    };
                    let owner = sources.dereference(module.resolve(&owner.path));
                    let sdk_impl = module.has_sdk_attr(&item.attrs, "contractimpl");
                    if item.attrs.iter().any(|attr| {
                        module.sdk(attr.path(), "contractimpl")
                            && !matches!(attr.meta, Meta::Path(_))
                    }) {
                        let mut name = owner.clone();
                        name.push("<generated methods>".into());
                        method_diagnostics.entry(name).or_default().push(index.note(
                            module,
                            item.span(),
                            "contractimpl_arguments",
                            "contractimpl arguments may generate methods that were not analyzed",
                        ));
                    }
                    for method in &item.items {
                        let ImplItem::Fn(method) = method else {
                            continue;
                        };
                        let mut name = owner.clone();
                        if item.trait_.is_some() && !sdk_impl {
                            name.push("<trait impl>".into());
                        }
                        name.push(method.sig.ident.to_string());
                        if let Some(conditional) = condition(&method.attrs) {
                            if conditional {
                                method_diagnostics.entry(name).or_default().push(index.note(
                                    module,
                                    method.span(),
                                    "conditional_method",
                                    "method skipped because cfg was not evaluated",
                                ));
                            }
                            continue;
                        }
                        if has_unknown_attribute(module, &method.attrs) {
                            method_diagnostics.entry(name).or_default().push(index.note(
                                module,
                                method.span(),
                                "method_attribute",
                                "method attribute expansion was not analyzed",
                            ));
                            continue;
                        }
                        // Plain trait impls can contain storage, but dispatch is outside this pass.
                        let entry = sdk_impl
                            && (item.trait_.is_some()
                                || matches!(method.vis, Visibility::Public(_)));
                        if index.functions.contains_key(&name) {
                            method_diagnostics
                                .entry(name.clone())
                                .or_default()
                                .push(index.note(
                                    module,
                                    method.span(),
                                    "ambiguous_method",
                                    "multiple methods share this source identity",
                                ));
                        }
                        index.functions.insert(
                            name,
                            Function {
                                module,
                                signature: &method.sig,
                                body: &method.block,
                                owner: Some(owner.clone()),
                                entry,
                            },
                        );
                    }
                }
                Item::Macro(item) if item.ident.is_none() => {
                    target_diagnostics.push(index.note(
                        module,
                        item.span(),
                        "item_macro",
                        "item macro expansion was not analyzed",
                    ));
                }
                _ => {}
            }
        }
    }

    for function in index.functions.values().filter(|function| function.entry) {
        if function
            .owner
            .as_ref()
            .is_none_or(|name| !index.contracts.contains_key(name))
        {
            target_diagnostics.push(index.note(
                function.module,
                function.signature.ident.span(),
                "unresolved_contract",
                "contractimpl target could not be matched to a contract declaration",
            ));
        }
    }

    receiver_methods.extend(
        index
            .functions
            .values()
            .filter(|function| function.signature.receiver().is_some())
            .map(|function| function.signature.ident.to_string()),
    );
    let bodies: BTreeMap<_, _> = index
        .functions
        .iter()
        .map(|(name, function)| {
            let mut scanner =
                Scanner::new(&index, function, &method_diagnostics, &receiver_methods);
            scanner.visit_block(function.body);
            (name.clone(), scanner)
        })
        .collect();
    let mut reached = BTreeSet::new();
    for (contract, declaration) in &index.contracts {
        let mut accesses = Vec::new();
        let mut diagnostics = target_diagnostics.clone();
        let mut visited = BTreeSet::new();
        let mut pending: Vec<_> = index
            .functions
            .iter()
            .filter(|(_, function)| function.entry && function.owner.as_ref() == Some(contract))
            .map(|(name, _)| name.clone())
            .collect();
        pending.extend(
            method_diagnostics
                .keys()
                .filter(|name| name.len() == contract.len() + 1 && name.starts_with(contract))
                .cloned(),
        );
        while let Some(name) = pending.pop() {
            if !visited.insert(name.clone()) {
                continue;
            }
            if let Some(findings) = method_diagnostics.get(&name) {
                diagnostics.extend(findings.iter().cloned());
            }
            if let Some(body) = bodies.get(&name) {
                accesses.extend(body.accesses.iter().cloned());
                diagnostics.extend(body.diagnostics.iter().cloned());
                pending.extend(body.calls.iter().cloned());
            }
            reached.insert(name);
        }
        accesses.sort_by(|a, b| a.location.cmp(&b.location));
        diagnostics.sort_by(|a, b| a.location.cmp(&b.location));
        report.contracts.push(Contract {
            id: format!("{prefix}::{}", contract.join("::")),
            declaration: declaration.clone(),
            accesses,
            diagnostics,
            partial: false,
        });
    }

    if index.contracts.is_empty() {
        for mut diagnostic in target_diagnostics {
            diagnostic.blocks_export = false;
            report.diagnostics.push(diagnostic);
        }
    }
    for (name, body) in &bodies {
        if reached.contains(name) {
            continue;
        }
        for access in &body.accesses {
            let mut diagnostic = Diagnostic::new(
                access.location.clone(),
                "unattributed_storage",
                "storage access has no statically resolved contract entry point",
            );
            diagnostic.operation = Some(access.operation.clone());
            diagnostic.blocks_export = false;
            report.diagnostics.push(diagnostic);
        }
        for finding in body
            .diagnostics
            .iter()
            .filter(|d| d.code == "unresolved_storage")
        {
            let mut diagnostic = finding.clone();
            diagnostic.code = "unattributed_storage".into();
            diagnostic.blocks_export = false;
            report.diagnostics.push(diagnostic);
        }
    }
}

impl Index<'_> {
    fn loc(&self, module: &Module, span: Span) -> Location {
        location(self.sources.root, &module.file, span)
    }

    fn note(&self, module: &Module, span: Span, code: &str, message: &str) -> Diagnostic {
        Diagnostic::new(self.loc(module, span), code, message)
    }
}

fn peel(mut expression: &Expr) -> &Expr {
    loop {
        expression = match expression {
            Expr::Reference(value) => &value.expr,
            Expr::Paren(value) => &value.expr,
            Expr::Group(value) => &value.expr,
            _ => return expression,
        };
    }
}

fn type_name(module: &Module, ty: &Type) -> Option<String> {
    if let Type::Reference(reference) = ty {
        return type_name(module, &reference.elem);
    }
    if let Type::Tuple(tuple) = ty {
        let elements = tuple
            .elems
            .iter()
            .map(|ty| type_name(module, ty))
            .collect::<Option<Vec<_>>>()?;
        return match elements.len() {
            0 => None,
            1 => Some(format!("({},)", elements[0])),
            _ => Some(format!("({})", elements.join(", "))),
        };
    }
    let Type::Path(ty) = ty else { return None };
    for scalar in ["bool", "u32", "i32", "u64", "i64", "u128", "i128"] {
        if ty.path.is_ident(scalar) {
            return Some(scalar.into());
        }
    }
    for sdk in ["Env", "Address", "Symbol", "String", "Bytes"] {
        if module.sdk(&ty.path, sdk) {
            return Some(sdk.into());
        }
    }
    None
}

struct Scanner<'a> {
    index: &'a Index<'a>,
    function: &'a Function<'a>,
    method_diagnostics: &'a BTreeMap<Name, Vec<Diagnostic>>,
    receiver_methods: &'a BTreeSet<String>,
    locals: BTreeMap<String, Option<String>>,
    exact_locals: BTreeMap<String, ScVal>,
    key_locals: BTreeMap<String, Key>,
    accesses: Vec<Access>,
    diagnostics: Vec<Diagnostic>,
    calls: BTreeSet<Name>,
    consumed_storage: BTreeSet<(usize, usize)>,
}

impl<'a> Scanner<'a> {
    fn new(
        index: &'a Index<'a>,
        function: &'a Function<'a>,
        method_diagnostics: &'a BTreeMap<Name, Vec<Diagnostic>>,
        receiver_methods: &'a BTreeSet<String>,
    ) -> Self {
        let mut scanner = Self {
            index,
            function,
            method_diagnostics,
            receiver_methods,
            locals: BTreeMap::new(),
            exact_locals: BTreeMap::new(),
            key_locals: BTreeMap::new(),
            accesses: Vec::new(),
            diagnostics: Vec::new(),
            calls: BTreeSet::new(),
            consumed_storage: BTreeSet::new(),
        };
        for parameter in &function.signature.inputs {
            if let FnArg::Typed(parameter) = parameter {
                if let Pat::Ident(ident) = parameter.pat.as_ref() {
                    scanner.locals.insert(
                        ident.ident.to_string(),
                        type_name(function.module, &parameter.ty),
                    );
                }
            }
        }
        scanner
    }

    fn note(&mut self, span: Span, code: &str, message: &str) {
        self.diagnostics
            .push(self.index.note(self.function.module, span, code, message));
    }

    fn note_operation(&mut self, call: &ExprMethodCall, code: &str, message: &str) {
        let mut diagnostic =
            self.index
                .note(self.function.module, call.method.span(), code, message);
        diagnostic.operation = Some(call.method.to_string());
        self.diagnostics.push(diagnostic);
    }

    fn local_name<'b>(&self, expression: &'b Expr) -> Option<&'b Ident> {
        let Expr::Path(path) = peel(expression) else {
            return None;
        };
        path.path.get_ident()
    }

    fn is_env(&self, expression: &Expr) -> bool {
        if let Expr::MethodCall(call) = peel(expression) {
            return call.method == "clone" && call.args.is_empty() && self.is_env(&call.receiver);
        }
        self.local_name(expression)
            .and_then(|name| self.locals.get(&name.to_string()))
            .is_some_and(|ty| ty.as_deref() == Some("Env"))
    }

    fn note_env_container<'b>(&mut self, span: Span, values: impl IntoIterator<Item = &'b Expr>) {
        if values.into_iter().any(|expr| self.is_env(expr)) {
            self.note(
                span,
                "unresolved_env_container",
                "SDK Env is stored in a container whose storage behavior cannot be tracked",
            );
        }
    }

    fn visit_log_arguments(&mut self, mac: &Macro) -> bool {
        if !self.function.module.sdk(&mac.path, "log") {
            return false;
        }
        let args =
            mac.parse_body_with(syn::punctuated::Punctuated::<Expr, Token![,]>::parse_terminated);
        let Ok(args) = args else {
            return false;
        };
        for arg in &args {
            self.visit_expr(arg);
        }
        true
    }

    fn resolve(&self, path: &syn::Path) -> Name {
        if path
            .segments
            .first()
            .is_some_and(|segment| segment.ident == "Self")
        {
            if let Some(owner) = &self.function.owner {
                let mut path = crate::source::segments(path);
                path.splice(..1, owner.clone());
                return path;
            }
        }
        self.index
            .sources
            .dereference(self.function.module.resolve(path))
    }

    fn binding_type(&self, expression: &Expr) -> Option<String> {
        match peel(expression) {
            Expr::Lit(ExprLit {
                lit: Lit::Int(value),
                ..
            }) if value.suffix().is_empty() => None,
            Expr::Unary(unary) if matches!(unary.op, UnOp::Neg(_)) => {
                self.binding_type(&unary.expr)
            }
            Expr::MethodCall(call)
                if call.method == "clone"
                    && call.args.is_empty()
                    && self.is_env(&call.receiver) =>
            {
                Some("Env".into())
            }
            _ => self.inferred_type(expression),
        }
    }

    fn inferred_type(&self, expression: &Expr) -> Option<String> {
        let module = self.function.module;
        match peel(expression) {
            Expr::Path(path) => {
                if let Some(ident) = path.path.get_ident() {
                    if let Some(ty) = self.locals.get(&ident.to_string()) {
                        return ty.clone();
                    }
                }
                let (source, constant) = self.index.constants.get(&self.resolve(&path.path))?;
                type_name(source, &constant.ty)
            }
            Expr::Lit(ExprLit {
                lit: Lit::Int(value),
                ..
            }) => {
                let suffix = value.suffix();
                if suffix.is_empty() {
                    Some("i32".into())
                } else {
                    ["u32", "i32", "u64", "i64", "u128", "i128"]
                        .contains(&suffix)
                        .then(|| suffix.into())
                }
            }
            Expr::Lit(ExprLit {
                lit: Lit::Bool(_), ..
            }) => Some("bool".into()),
            Expr::Unary(unary) if matches!(unary.op, UnOp::Neg(_)) => {
                self.inferred_type(&unary.expr)
            }
            other => self.exact(module, other, 0).and_then(|value| match value {
                ScVal::Address(_) => Some("Address".into()),
                ScVal::String(_) => Some("String".into()),
                ScVal::Symbol(_) => Some("Symbol".into()),
                _ => None,
            }),
        }
    }

    fn exact(&self, module: &Module, expression: &Expr, depth: usize) -> Option<ScVal> {
        if depth == 24 {
            return None;
        }
        match peel(expression) {
            Expr::Macro(value) if module.sdk(&value.mac.path, "symbol_short") => {
                let symbol = value.mac.parse_body::<LitStr>().ok()?.value();
                if symbol.len() > 9
                    || !symbol
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    return None;
                }
                Some(ScVal::Symbol(ScSymbol(symbol.as_str().try_into().ok()?)))
            }
            Expr::Lit(ExprLit {
                lit: Lit::Bool(value),
                ..
            }) => Some(ScVal::Bool(value.value)),
            Expr::Lit(ExprLit {
                lit: Lit::Int(value),
                ..
            }) => match value.suffix() {
                "u32" => Some(ScVal::U32(value.base10_parse().ok()?)),
                "i32" => Some(ScVal::I32(value.base10_parse().ok()?)),
                "u64" => Some(ScVal::U64(value.base10_parse().ok()?)),
                "i64" => Some(ScVal::I64(value.base10_parse().ok()?)),
                _ => None,
            },
            Expr::Path(value) => {
                if std::ptr::eq(module, self.function.module) && depth == 0 {
                    if let Some(ident) = value.path.get_ident() {
                        if self.locals.contains_key(&ident.to_string()) {
                            return self.exact_locals.get(&ident.to_string()).cloned();
                        }
                    }
                }
                let name = self.index.sources.dereference(module.resolve(&value.path));
                let (source, constant) = self.index.constants.get(&name)?;
                self.exact(source, &constant.expr, depth + 1)
            }
            Expr::Tuple(tuple) if !tuple.elems.is_empty() => {
                let values = tuple
                    .elems
                    .iter()
                    .map(|item| self.exact(module, item, depth))
                    .collect::<Option<Vec<_>>>()?;
                Some(ScVal::Vec(Some(ScVec::try_from(values).ok()?)))
            }
            Expr::Call(call) => {
                let Expr::Path(method) = peel(&call.func) else {
                    return None;
                };
                let mut ty = method.path.clone();
                let constructor = ty.segments.pop()?.into_value().ident;
                if !matches!(constructor.to_string().as_str(), "from_str" | "new")
                    || call.args.len() != 2
                {
                    return None;
                }
                let Expr::Lit(ExprLit {
                    lit: Lit::Str(text),
                    ..
                }) = peel(&call.args[1])
                else {
                    return None;
                };
                let value = text.value();
                if module.sdk(&ty, "Address") && constructor == "from_str" {
                    let address: ScAddress = value.parse().ok()?;
                    matches!(address, ScAddress::Account(_) | ScAddress::Contract(_))
                        .then_some(ScVal::Address(address))
                } else if module.sdk(&ty, "String") && constructor == "from_str" {
                    Some(ScVal::String(ScString(value.as_str().try_into().ok()?)))
                } else if module.sdk(&ty, "Symbol")
                    && constructor == "new"
                    && value
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_')
                {
                    Some(ScVal::Symbol(ScSymbol(value.as_str().try_into().ok()?)))
                } else {
                    None
                }
            }
            _ => None,
        }
    }

    fn key(&self, expression: &Expr) -> Option<Key> {
        let expression = peel(expression);
        if let Some(name) = self.local_name(expression) {
            if self.locals.contains_key(&name.to_string()) {
                return self.key_locals.get(&name.to_string()).cloned();
            }
        }
        if let Some(value) = self.exact(self.function.module, expression, 0) {
            let pattern = match &value {
                ScVal::Symbol(symbol) => json!({"symbol": symbol.0.to_utf8_string_lossy()}),
                _ => json!({"exact": value}),
            };
            let name = match &value {
                ScVal::Symbol(symbol) => symbol.0.to_utf8_string_lossy(),
                _ => {
                    let start = expression.span().start();
                    format!("literal_{}_{}", start.line, start.column + 1)
                }
            };
            return concrete_key(name, pattern, &value);
        }
        let (path, arity) = match expression {
            Expr::Path(value) => (&value.path, 0),
            Expr::Call(value) => {
                let Expr::Path(path) = peel(&value.func) else {
                    return None;
                };
                (&path.path, value.args.len())
            }
            _ => return None,
        };
        let mut name = self.resolve(path);
        let tag = name.pop()?;
        let (module, item) = self.index.enums.get(&name)?;
        // Explicit-discriminant contracttype enums encode as u32.
        if item
            .variants
            .iter()
            .any(|variant| variant.discriminant.is_some() || condition(&variant.attrs).is_some())
        {
            return None;
        }
        let variant = item.variants.iter().find(|variant| variant.ident == tag)?;
        let fields = match &variant.fields {
            Fields::Unit => Vec::new(),
            Fields::Unnamed(fields) => fields
                .unnamed
                .iter()
                .map(|field| type_name(module, &field.ty).filter(|ty| ty != "Env"))
                .collect::<Option<Vec<_>>>()?,
            Fields::Named(_) => return None,
        };
        if fields.len() != arity
            || tag.len() > 32
            || !tag
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        {
            return None;
        }
        name.push(tag.clone());
        let name = name.join("::");
        let pattern = json!({"tagged": {"tag": tag, "fields": fields}});
        if fields.is_empty() {
            let symbol = ScVal::Symbol(ScSymbol(tag.as_str().try_into().ok()?));
            concrete_key(
                name,
                pattern,
                &ScVal::Vec(Some(ScVec::try_from(vec![symbol]).ok()?)),
            )
        } else {
            Some(Key {
                name,
                pattern,
                xdr_hex: None,
                confidence: "typed_pattern",
            })
        }
    }

    fn read_type(&self, call: &ExprMethodCall) -> Option<String> {
        let arguments = &call.turbofish.as_ref()?.args;
        match arguments.iter().nth(1)? {
            GenericArgument::Type(ty) => type_name(self.function.module, ty),
            _ => None,
        }
    }

    fn storage(&mut self, call: &ExprMethodCall) -> bool {
        let operation = call.method.to_string();
        let Expr::MethodCall(tier) = peel(&call.receiver) else {
            return false;
        };
        let domain = match tier.method.to_string().as_str() {
            "persistent" => "persistent",
            "instance" => "instance",
            "temporary" => "temporary",
            _ => return false,
        };
        let Expr::MethodCall(storage) = peel(&tier.receiver) else {
            return false;
        };
        if storage.method != "storage" || !storage.args.is_empty() || !tier.args.is_empty() {
            return false;
        }
        let position = storage.method.span().start();
        self.consumed_storage
            .insert((position.line, position.column));
        if !self
            .local_name(&storage.receiver)
            .and_then(|name| self.locals.get(&name.to_string()))
            .is_some_and(|ty| ty.as_deref() == Some("Env"))
        {
            self.note_operation(
                call,
                "unresolved_storage",
                "storage receiver is not a statically resolved SDK Env binding",
            );
            return true;
        }
        if !matches!(
            operation.as_str(),
            "set" | "get" | "has" | "remove" | "update" | "try_update" | "extend_ttl"
        ) {
            self.note_operation(
                call,
                "unsupported_storage_operation",
                "SDK storage method is outside the supported operations",
            );
            return true;
        }
        if domain == "instance" && operation == "extend_ttl" {
            return true;
        }
        let key = call.args.first().and_then(|key| self.key(key));
        if key.is_none() {
            self.note_operation(
                call,
                "unresolved_key",
                "storage key expression is outside the supported static patterns",
            );
        }
        let value_type = match operation.as_str() {
            "set" => self.read_type(call).or_else(|| {
                call.args
                    .iter()
                    .nth(1)
                    .and_then(|expr| self.inferred_type(expr))
            }),
            "get" | "update" | "try_update" => self.read_type(call),
            _ => None,
        };
        if matches!(operation.as_str(), "set" | "update" | "try_update") && value_type.is_none() {
            self.note_operation(
                call,
                "unresolved_value",
                "write value type could not be resolved",
            );
        }
        self.accesses.push(Access {
            location: self.index.loc(self.function.module, call.method.span()),
            operation,
            domain,
            key,
            value_type,
        });
        true
    }
}

fn concrete_key(name: String, pattern: serde_json::Value, value: &ScVal) -> Option<Key> {
    let bytes = value
        .to_xdr(Limits {
            depth: 32,
            len: 1024 * 1024,
        })
        .ok()?;
    let xdr_hex = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Some(Key {
        name,
        pattern,
        xdr_hex: Some(xdr_hex),
        confidence: "exact",
    })
}

impl<'ast> Visit<'ast> for Scanner<'_> {
    fn visit_expr_struct(&mut self, expression: &'ast ExprStruct) {
        self.note_env_container(expression.span(), expression.fields.iter().map(|f| &f.expr));
        visit::visit_expr_struct(self, expression);
    }

    fn visit_expr_tuple(&mut self, expression: &'ast ExprTuple) {
        self.note_env_container(expression.span(), &expression.elems);
        visit::visit_expr_tuple(self, expression);
    }

    fn visit_expr_array(&mut self, expression: &'ast ExprArray) {
        self.note_env_container(expression.span(), &expression.elems);
        visit::visit_expr_array(self, expression);
    }

    fn visit_block(&mut self, block: &'ast Block) {
        let locals = self.locals.clone();
        let exact_locals = self.exact_locals.clone();
        let key_locals = self.key_locals.clone();
        // A nested item can shadow a module-level binding throughout this block.
        if block
            .stmts
            .iter()
            .any(|statement| matches!(statement, Stmt::Item(_)))
        {
            self.note(
                block.span(),
                "block_item",
                "block-scoped items prevent reliable name resolution",
            );
        } else {
            visit::visit_block(self, block);
        }
        self.locals = locals;
        self.exact_locals = exact_locals;
        self.key_locals = key_locals;
    }

    fn visit_local(&mut self, local: &'ast Local) {
        let (pattern, explicit) = match &local.pat {
            Pat::Type(pattern) => (
                pattern.pat.as_ref(),
                type_name(self.function.module, &pattern.ty),
            ),
            other => (other, None),
        };
        let init = local.init.as_ref().map(|init| init.expr.as_ref());
        if let Some(conditional) = condition(&local.attrs) {
            if conditional {
                self.note(
                    local.span(),
                    "conditional_binding",
                    "binding has an unevaluated cfg",
                );
            }
            self.visit_pat(pattern);
            return;
        }
        let exact = init.and_then(|expr| self.exact(self.function.module, expr, 0));
        let key = init.and_then(|expr| self.key(expr));
        let inferred = if matches!(local.pat, Pat::Type(_)) {
            explicit
        } else {
            init.and_then(|expr| self.binding_type(expr))
        };
        visit::visit_local(self, local);
        if let Pat::Ident(pattern) = pattern {
            let name = pattern.ident.to_string();
            if pattern.mutability.is_none() {
                if let Some(value) = exact {
                    self.exact_locals.insert(name.clone(), value);
                }
                if let Some(key) = key {
                    self.key_locals.insert(name.clone(), key);
                }
            }
            self.locals.insert(name, inferred);
        }
    }

    fn visit_pat_ident(&mut self, pattern: &'ast PatIdent) {
        let name = pattern.ident.to_string();
        self.exact_locals.remove(&name);
        self.key_locals.remove(&name);
        self.locals.insert(name, None);
        visit::visit_pat_ident(self, pattern);
    }

    fn visit_item(&mut self, item: &'ast Item) {
        self.note(
            item.span(),
            "block_item",
            "nested item is outside the module resolver",
        );
    }

    fn visit_expr_closure(&mut self, closure: &'ast ExprClosure) {
        self.note(
            closure.span(),
            "closure_body",
            "closure execution is outside the static call graph",
        );
    }

    fn visit_expr_call(&mut self, call: &'ast ExprCall) {
        if let Some(conditional) = condition(&call.attrs) {
            if conditional {
                self.note(
                    call.span(),
                    "conditional_expression",
                    "call skipped because cfg was not evaluated",
                );
            }
            return;
        }
        if let Expr::Path(path) = peel(&call.func) {
            let shadowed = path
                .path
                .get_ident()
                .is_some_and(|name| self.locals.contains_key(&name.to_string()));
            let target = self.resolve(&path.path);
            if !shadowed
                && path.qself.is_none()
                && (self.index.functions.contains_key(&target)
                    || self.method_diagnostics.contains_key(&target))
            {
                self.calls.insert(target);
            } else if call.args.iter().any(|arg| self.is_env(arg))
                && !["Address", "String", "Symbol"].iter().any(|ty| {
                    let module = self.function.module;
                    let mut constructor = path.path.clone();
                    constructor.segments.pop();
                    module.sdk(&constructor, ty)
                })
            {
                self.note(
                    call.span(),
                    "unresolved_env_call",
                    "call receiving SDK Env is outside the analyzed source call graph",
                );
            }
        } else if call.args.iter().any(|arg| self.is_env(arg)) {
            self.note(
                call.span(),
                "unresolved_env_call",
                "indirect call receiving SDK Env could not be resolved",
            );
        }
        visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        if let Some(conditional) = condition(&call.attrs) {
            if conditional {
                self.note(
                    call.span(),
                    "conditional_expression",
                    "method call skipped because cfg was not evaluated",
                );
            }
            return;
        }
        let storage = self.storage(call);
        if !storage && self.receiver_methods.contains(&call.method.to_string()) {
            self.note_operation(
                call,
                "unresolved_method_dispatch",
                "call may dispatch to a local receiver method whose body could not be attributed",
            );
        }
        if call.args.iter().any(|arg| self.is_env(arg)) {
            self.note_operation(
                call,
                "unresolved_env_call",
                "method receiving SDK Env is outside the analyzed source call graph",
            );
        }
        let position = call.method.span().start();
        if call.method == "storage"
            && self.is_env(&call.receiver)
            && !self
                .consumed_storage
                .contains(&(position.line, position.column))
        {
            self.note_operation(
                call,
                "unresolved_storage",
                "SDK Env storage handle does not feed a supported direct access",
            );
        }
        visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_macro(&mut self, expression: &'ast ExprMacro) {
        if !self
            .function
            .module
            .sdk(&expression.mac.path, "symbol_short")
            && !self.visit_log_arguments(&expression.mac)
        {
            self.note(
                expression.span(),
                "expression_macro",
                "macro expansion was not analyzed",
            );
        }
    }

    fn visit_stmt_macro(&mut self, statement: &'ast StmtMacro) {
        if !self.visit_log_arguments(&statement.mac) {
            self.note(
                statement.span(),
                "statement_macro",
                "macro expansion was not analyzed",
            );
        }
    }
}
