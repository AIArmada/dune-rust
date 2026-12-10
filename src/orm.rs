use std::collections::{BTreeMap, BTreeSet};
use syn::{Expr, Item, Lit, Meta, Pat, Token, Type, punctuated::Punctuated, visit::Visit};

#[derive(Clone, Default)]
pub struct Scope {
    module: Vec<String>,
    imports: BTreeMap<String, Option<Vec<String>>>,
    opaque: bool,
}

fn module_path(relative: &str) -> Option<Vec<String>> {
    let mut parts: Vec<_> = relative.strip_prefix("src/")?.split('/').collect();
    let file = parts.pop()?;
    let stem = file.strip_suffix(".rs")?;
    if !matches!(stem, "lib" | "main" | "mod") {
        parts.push(stem);
    }
    Some(parts.into_iter().map(str::to_owned).collect())
}

impl Scope {
    pub fn build(file: &syn::File, relative: &str) -> Self {
        let Some(module) = module_path(relative) else {
            return Self {
                opaque: true,
                ..Self::default()
            };
        };
        let mut scope = Self {
            module,
            ..Self::default()
        };
        for item in &file.items {
            if let Item::Use(item) = item {
                scope.import(&item.tree, &mut Vec::new());
            }
        }
        scope
    }

    fn record(&mut self, name: String, path: Vec<String>) {
        if self.imports.contains_key(&name) {
            self.imports.insert(name, None);
        } else {
            self.imports.insert(name, Some(path));
        }
    }

    fn import(&mut self, tree: &syn::UseTree, prefix: &mut Vec<String>) {
        match tree {
            syn::UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.import(&path.tree, prefix);
                prefix.pop();
            }
            syn::UseTree::Group(group) => {
                for item in &group.items {
                    self.import(item, prefix);
                }
            }
            syn::UseTree::Name(name) => {
                let mut path = prefix.clone();
                let name = name.ident.to_string();
                if name == "self" {
                    if let Some(alias) = path.last().cloned() {
                        self.record(alias, path);
                    }
                } else {
                    path.push(name.clone());
                    self.record(name, path);
                }
            }
            syn::UseTree::Rename(rename) => {
                let mut path = prefix.clone();
                if rename.ident != "self" {
                    path.push(rename.ident.to_string());
                }
                self.record(rename.rename.to_string(), path);
            }
            syn::UseTree::Glob(_) => self.opaque = true,
        }
    }

    fn qualified(&self, parts: &[String]) -> Option<Vec<String>> {
        let (first, rest) = parts.split_first()?;
        match first.as_str() {
            "crate" => Some(rest.to_vec()),
            "self" => Some(
                self.module
                    .iter()
                    .cloned()
                    .chain(rest.iter().cloned())
                    .collect(),
            ),
            "super" => {
                let up = parts
                    .iter()
                    .take_while(|part| part.as_str() == "super")
                    .count();
                let parent = self.module.len().checked_sub(up)?;
                Some(
                    self.module[..parent]
                        .iter()
                        .cloned()
                        .chain(parts[up..].iter().cloned())
                        .collect(),
                )
            }
            _ => None,
        }
    }

    fn resolve(&self, path: &syn::Path) -> Option<Vec<String>> {
        if self.opaque || path.leading_colon.is_some() {
            return None;
        }
        let parts: Vec<_> = path
            .segments
            .iter()
            .map(|part| part.ident.to_string())
            .collect();
        if let Some(qualified) = self.qualified(&parts) {
            return Some(qualified);
        }
        let (first, rest) = parts.split_first()?;
        if let Some(import) = self.imports.get(first) {
            let mut resolved = self.qualified(import.as_ref()?)?;
            resolved.extend(rest.iter().cloned());
            return Some(resolved);
        }
        Some(self.module.iter().cloned().chain(parts).collect())
    }

    pub fn for_function(&self, function: &syn::ItemFn) -> Self {
        #[derive(Default)]
        struct LocalTypes(bool);
        impl<'ast> Visit<'ast> for LocalTypes {
            fn visit_item(&mut self, _: &'ast Item) {
                self.0 = true;
            }

            fn visit_generic_param(&mut self, parameter: &'ast syn::GenericParam) {
                if matches!(parameter, syn::GenericParam::Type(_)) {
                    self.0 = true;
                }
            }
        }
        let mut local = LocalTypes::default();
        local.visit_item_fn(function);
        let mut scope = self.clone();
        scope.opaque |= local.0;
        scope
    }
}

#[derive(Clone)]
pub struct Relationship {
    pub resource: String,
    pub pivot: bool,
}

#[derive(Default)]
pub struct Models {
    tables: BTreeMap<String, Option<String>>,
    paths: BTreeMap<Vec<String>, String>,
    relationships: BTreeMap<(String, String), Option<Relationship>>,
}

impl Models {
    pub fn build(
        files: &[(String, syn::File)],
        owns: impl Fn(&str) -> bool,
    ) -> (Self, Vec<String>) {
        let mut models = Self::default();
        let mut findings = Vec::new();
        for (relative, file) in files {
            for item in &file.items {
                let Item::Struct(item) = item else { continue };
                for attr in &item.attrs {
                    if !attr
                        .path()
                        .segments
                        .last()
                        .is_some_and(|segment| segment.ident == "model")
                    {
                        continue;
                    }
                    let name = item.ident.to_string();
                    let mut table = None;
                    let mut valid = true;
                    let parsed =
                        attr.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated);
                    match parsed {
                        Ok(args) => {
                            for arg in args {
                                if arg.path().is_ident("connection") {
                                    findings.push(format!("{relative}::{name}: non-default model connections require physical identity proof"));
                                    valid = false;
                                }
                                if arg.path().is_ident("table") {
                                    if let Meta::NameValue(value) = arg
                                        && let Expr::Lit(value) = value.value
                                        && let Lit::Str(value) = value.lit
                                        && table.is_none()
                                    {
                                        table = Some(format!("table:{}", value.value()));
                                    } else {
                                        valid = false;
                                    }
                                }
                            }
                        }
                        Err(_) => valid = false,
                    }
                    if table.as_ref().is_none_or(|resource| !owns(resource)) {
                        findings.push(format!("{relative}::{name}: declare an explicit literal table owned by this package"));
                        valid = false;
                    }
                    if models.tables.contains_key(&name) {
                        findings.push(format!(
                            "{relative}::{name}: ambiguous model identifier in package"
                        ));
                        valid = false;
                    }
                    if let Some(mut path) = module_path(relative) {
                        path.push(name.clone());
                        models.paths.insert(path, name.clone());
                    }
                    models.tables.insert(name, if valid { table } else { None });
                }
            }
        }
        for (relative, file) in files {
            let scope = Scope::build(file, relative);
            for item in &file.items {
                let Item::Struct(item) = item else { continue };
                let Some(Some(parent)) = models.table(&item.ident.to_string()) else {
                    continue;
                };
                let parent = parent.to_owned();
                if !item.attrs.iter().any(|attr| {
                    attr.path()
                        .segments
                        .last()
                        .is_some_and(|part| part.ident == "model")
                }) {
                    continue;
                }
                for field in &item.fields {
                    let Some(name) = &field.ident else { continue };
                    for attr in &field.attrs {
                        let Some(kind) = attr.path().get_ident().map(ToString::to_string) else {
                            continue;
                        };
                        if !matches!(kind.as_str(), "has_many" | "has_one" | "belongs_to_many") {
                            continue;
                        }
                        let relation = models.relationship(&scope, &kind, &field.ty, attr);
                        let key = (parent.clone(), name.to_string());
                        if models.relationships.insert(key.clone(), relation).is_some() {
                            models.relationships.insert(key, None);
                        }
                    }
                }
            }
        }
        (models, findings)
    }

    fn relationship(
        &self,
        scope: &Scope,
        kind: &str,
        ty: &Type,
        attr: &syn::Attribute,
    ) -> Option<Relationship> {
        let Type::Path(ty) = ty else { return None };
        let wrapper = ty.path.segments.last()?;
        let expected = match kind {
            "has_many" => "HasMany",
            "has_one" => "HasOne",
            "belongs_to_many" => "BelongsToMany",
            _ => return None,
        };
        if wrapper.ident != expected {
            return None;
        }
        let syn::PathArguments::AngleBracketed(arguments) = &wrapper.arguments else {
            return None;
        };
        let syn::GenericArgument::Type(target) = arguments.args.first()? else {
            return None;
        };
        let target = if kind == "has_one" {
            if let Type::Path(path) = target
                && let Some(segment) = path.path.segments.last()
                && segment.ident == "Option"
                && let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments
                && let Some(syn::GenericArgument::Type(inner)) = arguments.args.first()
            {
                inner
            } else {
                target
            }
        } else {
            target
        };
        let target = self.type_table(target, scope)??;
        if kind != "belongs_to_many" {
            return Some(Relationship {
                resource: target.to_owned(),
                pivot: false,
            });
        }
        let arguments = attr
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .ok()?;
        let mut table = None;
        for argument in arguments {
            if argument.path().is_ident("table") {
                let Meta::NameValue(value) = argument else {
                    return None;
                };
                let Expr::Lit(value) = value.value else {
                    return None;
                };
                let Lit::Str(value) = value.lit else {
                    return None;
                };
                if table.replace(value.value()).is_some() {
                    return None;
                }
            }
        }
        let table = table?;
        Some(Relationship {
            resource: format!("table:{table}"),
            pivot: true,
        })
    }

    pub fn relation(&self, table: &str, name: &str) -> Option<&Relationship> {
        if self
            .tables
            .values()
            .filter(|value| value.as_deref() == Some(table))
            .count()
            != 1
        {
            return None;
        }
        self.relationships
            .get(&(table.to_owned(), name.to_owned()))?
            .as_ref()
    }

    pub fn path_table(&self, path: &syn::Path, scope: &Scope) -> Option<Option<&str>> {
        let name = path.segments.last()?.ident.to_string();
        if let Some(resolved) = scope.resolve(path)
            && let Some(model) = self.paths.get(&resolved)
        {
            return self.table(model);
        }
        self.table(&name).map(|_| None)
    }

    pub fn table(&self, name: &str) -> Option<Option<&str>> {
        self.tables.get(name).map(|value| value.as_deref())
    }

    pub fn type_table(&self, ty: &Type, scope: &Scope) -> Option<Option<&str>> {
        match ty {
            Type::Path(ty) if ty.qself.is_none() => self.path_table(&ty.path, scope),
            Type::Reference(ty) => self.type_table(&ty.elem, scope),
            Type::Paren(ty) => self.type_table(&ty.elem),
            _ => None,
        }
    }

    fn local_origin(&self, expression: &Expr, scope: &Scope) -> Option<Option<String>> {
        let expression = match expression {
            Expr::Try(value) => return self.local_origin(&value.expr, scope),
            Expr::Await(value) => return self.local_origin(&value.base, scope),
            Expr::Paren(value) => return self.local_origin(&value.expr, scope),
            _ => expression,
        };
        match expression {
            Expr::Macro(value) if value.mac.path.segments.last()?.ident == "create" => {
                let expression = value.mac.parse_body::<Expr>().ok()?;
                let Expr::Struct(model) = expression else {
                    return None;
                };
                self.path_table(&model.path, scope)
                    .map(|table| table.map(str::to_owned))
            }
            Expr::Call(value) => {
                let Expr::Path(path) = value.func.as_ref() else {
                    return None;
                };
                let mut segments = path.path.segments.iter().rev();
                if segments.next()?.ident != "find_or_fail" {
                    return None;
                }
                let mut model = path.path.clone();
                model.segments.pop();
                self.path_table(&model, scope)
                    .map(|table| table.map(str::to_owned))
            }
            _ => None,
        }
    }

    pub fn create_targets(
        &self,
        mac: &syn::Macro,
        scope: &Scope,
    ) -> Result<BTreeSet<String>, String> {
        struct Targets<'a> {
            models: &'a Models,
            scope: &'a Scope,
            resources: BTreeSet<String>,
            unresolved: bool,
        }
        impl<'ast> syn::visit::Visit<'ast> for Targets<'_> {
            fn visit_expr_struct(&mut self, expression: &'ast syn::ExprStruct) {
                match self.models.path_table(&expression.path, self.scope) {
                    Some(Some(table)) => {
                        self.resources.insert(table.to_owned());
                    }
                    _ => self.unresolved = true,
                }
                if expression.rest.is_some() {
                    self.unresolved = true;
                }
                syn::visit::visit_expr_struct(self, expression);
            }

            fn visit_macro(&mut self, _: &'ast syn::Macro) {
                self.unresolved = true;
            }
        }
        let expression = mac
            .parse_body::<Expr>()
            .map_err(|_| "unsupported model creation syntax")?;
        if !matches!(expression, Expr::Struct(_) | Expr::Array(_)) {
            return Err("expected explicit native model struct creation".into());
        }
        let mut targets = Targets {
            models: self,
            scope,
            resources: BTreeSet::new(),
            unresolved: false,
        };
        syn::visit::Visit::visit_expr(&mut targets, &expression);
        if targets.unresolved || targets.resources.is_empty() {
            return Err("unresolved model creation target or opaque nested expression".into());
        }
        Ok(targets.resources)
    }
}

#[derive(Default)]
pub struct InstanceBindings {
    tables: BTreeMap<String, Option<String>>,
}

impl InstanceBindings {
    pub fn build(function: &syn::ItemFn, models: &Models, scope: &Scope) -> Self {
        #[derive(Default)]
        struct Ambiguity {
            names: BTreeMap<String, usize>,
            invalidated: BTreeSet<String>,
        }

        impl<'ast> Visit<'ast> for Ambiguity {
            fn visit_pat_ident(&mut self, binding: &'ast syn::PatIdent) {
                *self.names.entry(binding.ident.to_string()).or_default() += 1;
                syn::visit::visit_pat_ident(self, binding);
            }

            fn visit_expr_assign(&mut self, assignment: &'ast syn::ExprAssign) {
                if let Expr::Path(path) = assignment.left.as_ref()
                    && let Some(name) = path.path.get_ident()
                {
                    self.invalidated.insert(name.to_string());
                }
                syn::visit::visit_expr_assign(self, assignment);
            }

            fn visit_expr_reference(&mut self, reference: &'ast syn::ExprReference) {
                if reference.mutability.is_some()
                    && let Expr::Path(path) = reference.expr.as_ref()
                    && let Some(name) = path.path.get_ident()
                {
                    self.invalidated.insert(name.to_string());
                }
                syn::visit::visit_expr_reference(self, reference);
            }
        }

        let mut ambiguity = Ambiguity::default();
        ambiguity.visit_item_fn(function);
        let mut tables = BTreeMap::new();
        for argument in &function.sig.inputs {
            if let syn::FnArg::Typed(argument) = argument
                && let Pat::Ident(binding) = argument.pat.as_ref()
                && let Some(table) = models.type_table(&argument.ty, scope)
            {
                tables.insert(binding.ident.to_string(), table.map(str::to_owned));
            }
        }
        struct Locals<'a> {
            models: &'a Models,
            scope: &'a Scope,
            tables: &'a mut BTreeMap<String, Option<String>>,
        }
        impl<'ast> Visit<'ast> for Locals<'_> {
            fn visit_local(&mut self, local: &'ast syn::Local) {
                let (binding, declared) = match &local.pat {
                    Pat::Ident(binding) => (Some(binding), None),
                    Pat::Type(typed) => (
                        match typed.pat.as_ref() {
                            Pat::Ident(binding) => Some(binding),
                            _ => None,
                        },
                        self.models.type_table(&typed.ty, self.scope),
                    ),
                    _ => (None, None),
                };
                if let Some(binding) = binding {
                    let name = binding.ident.to_string();
                    let origin = local.init.as_ref().and_then(|init| {
                        self.models
                            .local_origin(&init.expr, self.scope)
                            .or_else(|| {
                                let expression = match &*init.expr {
                                    Expr::Reference(reference) => &*reference.expr,
                                    other => other,
                                };
                                let Expr::Path(path) = expression else {
                                    return None;
                                };
                                self.tables
                                    .contains_key(&path.path.get_ident()?.to_string())
                                    .then_some(None)
                            })
                    });
                    if declared.is_some() || origin.is_some() {
                        let table = match (declared, origin) {
                            (Some(Some(expected)), None) => Some(expected.to_owned()),
                            (Some(Some(expected)), Some(Some(actual))) if expected == actual => {
                                Some(actual)
                            }
                            (None, Some(Some(actual))) => Some(actual),
                            _ => None,
                        };
                        self.tables.insert(name, table);
                    }
                }
                syn::visit::visit_local(self, local);
            }

            fn visit_item_fn(&mut self, _: &'ast syn::ItemFn) {}
        }
        Locals {
            models,
            scope,
            tables: &mut tables,
        }
        .visit_block(&function.block);
        for (name, table) in &mut tables {
            if ambiguity.names.get(name) != Some(&1) || ambiguity.invalidated.contains(name) {
                *table = None;
            }
        }
        Self { tables }
    }

    pub fn table(&self, name: &str) -> Option<Option<&str>> {
        self.tables.get(name).map(|value| value.as_deref())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn models(source: &str) -> (Models, Vec<String>) {
        Models::build(
            &[("src/models.rs".into(), syn::parse_file(source).unwrap())],
            |resource| resource == "table:invoices",
        )
    }

    #[test]
    fn native_models_require_owned_explicit_table_and_default_connection() {
        let (models, findings) =
            models(r#"#[model(table = "invoices")] struct Invoice { id: i64 }"#);
        assert!(findings.is_empty());
        assert_eq!(models.table("Invoice"), Some(Some("table:invoices")));
        for source in [
            "#[model] struct Invoice { id: i64 }",
            r#"#[model(table = "foreign")] struct Invoice { id: i64 }"#,
            r#"#[model(table = "invoices", connection = "other")] struct Invoice { id: i64 }"#,
            r#"#[model(table = "invoices")] struct Invoice { id: i64 } #[model(table = "invoices")] struct Invoice { id: i64 }"#,
        ] {
            assert!(
                !Models::build(
                    &[("src/models.rs".into(), syn::parse_file(source).unwrap())],
                    |resource| resource == "table:invoices"
                )
                .1
                .is_empty()
            );
        }
    }

    #[test]
    fn instance_origins_require_unique_unretargeted_native_local_bindings() {
        let (models, _) = models(r#"#[model(table = "invoices")] struct Invoice { id: i64 }"#);
        let scope = Scope::build(&syn::parse_file("").unwrap(), "src/models.rs");
        for source in [
            "async fn issue(invoice: Invoice) {}",
            "async fn issue() { let invoice: Invoice = helper(); }",
            "async fn issue() { let mut invoice = create!(Invoice { id: 1 }).await?; }",
            "async fn issue() { let invoice: Invoice = Invoice::find_or_fail(1).await?; }",
        ] {
            let function = syn::parse_str(source).unwrap();
            assert_eq!(
                InstanceBindings::build(&function, &models, &scope).table("invoice"),
                Some(Some("table:invoices"))
            );
        }
        for source in [
            "async fn issue(invoice: other::Invoice) {}",
            "async fn issue() { let mut invoice = create!(Invoice { id: 1 }).await?; invoice = helper(); }",
            "async fn issue() { let mut invoice = create!(Invoice { id: 1 }).await?; helper(&mut invoice); }",
            "async fn issue() { let invoice = create!(Invoice { id: 1 }).await?; let invoice = helper(); }",
        ] {
            let function = syn::parse_str(source).unwrap();
            assert_eq!(
                InstanceBindings::build(&function, &models, &scope).table("invoice"),
                Some(None),
                "{source}"
            );
        }
    }

    #[test]
    fn creation_rejects_unresolved_related_models_and_opaque_spreads() {
        let (models, _) = models(r#"#[model(table = "invoices")] struct Invoice { id: i64 }"#);
        let parse = |value: &str| syn::parse_str::<syn::Macro>(value).unwrap();
        let scope = Scope::build(&syn::parse_file("").unwrap(), "src/models.rs");
        assert_eq!(
            models
                .create_targets(&parse("create!(Invoice { id: 1 })"), &scope)
                .unwrap(),
            BTreeSet::from(["table:invoices".into()])
        );
        assert!(
            models
                .create_targets(
                    &parse("create!(Invoice { customer: Customer { id: 1 } })"),
                    &scope
                )
                .is_err()
        );
        assert!(
            models
                .create_targets(&parse("create!(Invoice { ..input })"), &scope)
                .is_err()
        );
    }
}
