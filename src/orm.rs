use std::collections::{BTreeMap, BTreeSet};
use syn::{Expr, Item, Lit, Meta, Pat, Token, Type, punctuated::Punctuated, visit::Visit};

use crate::scope::{Scope, canonical_modules, module_path};

pub(crate) fn query_modifier(name: &str) -> bool {
    matches!(
        name,
        "filter"
            | "select"
            | "add_select"
            | "order_by"
            | "oldest"
            | "latest"
            | "limit"
            | "offset"
            | "distinct"
            | "group_by"
    )
}

pub(crate) fn lookup_method(name: &str) -> bool {
    matches!(name, "first" | "first_or_fail" | "find" | "find_or_fail")
}

pub struct MutationField {
    pub name: String,
    pub value: Expr,
    pub arithmetic: bool,
}

pub struct ModelMutation {
    pub target: Expr,
    pub fields: Vec<MutationField>,
}

impl syn::parse::Parse for ModelMutation {
    fn parse(input: syn::parse::ParseStream<'_>) -> syn::Result<Self> {
        let target = input.call(Expr::parse_without_eager_brace)?;
        let content;
        syn::braced!(content in input);
        let mut fields = Vec::new();
        let mut names = BTreeSet::new();
        while !content.is_empty() {
            let name: syn::Ident = content.parse()?;
            if !names.insert(name.to_string()) {
                return Err(content.error("duplicate model mutation field"));
            }
            let (value, arithmetic) = if content.peek(syn::Token![:]) {
                content.parse::<syn::Token![:]>()?;
                (content.parse()?, false)
            } else if content.peek(syn::Token![+=]) {
                content.parse::<syn::Token![+=]>()?;
                (content.parse()?, true)
            } else if content.peek(syn::Token![-=]) {
                content.parse::<syn::Token![-=]>()?;
                (content.parse()?, true)
            } else {
                (syn::parse_quote!(#name), false)
            };
            fields.push(MutationField {
                name: name.to_string(),
                value,
                arithmetic,
            });
            if !content.is_empty() {
                content.parse::<syn::Token![,]>()?;
            }
        }
        Ok(Self { target, fields })
    }
}

#[derive(Clone)]
pub struct Relationship {
    pub related: String,
    pub pivot: Option<String>,
}

#[derive(Default)]
pub struct Models {
    tables: BTreeMap<String, Option<String>>,
    paths: BTreeMap<Vec<String>, String>,
    relationships: BTreeMap<(String, String), Option<Relationship>>,
    factories: BTreeSet<String>,
}

impl Models {
    pub fn build(
        files: &[(String, syn::File)],
        owns: impl Fn(&str) -> bool,
    ) -> (Self, Vec<String>) {
        let mut models = Self::default();
        let mut findings = Vec::new();
        let modules = canonical_modules(files);
        for (relative, file) in files {
            for item in &file.items {
                let Item::Struct(item) = item else { continue };
                if item.attrs.iter().any(|attr| {
                    attr.path()
                        .segments
                        .last()
                        .is_some_and(|part| part.ident == "factory")
                }) {
                    models.factories.insert(item.ident.to_string());
                }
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
                    if let Some(mut path) = module_path(relative)
                        && (modules.is_empty() || modules.get(&path) == Some(relative))
                    {
                        path.push(name.clone());
                        models.paths.insert(path, name.clone());
                    }
                    models.tables.insert(name, if valid { table } else { None });
                }
            }
        }
        let aliases: Vec<_> = files
            .iter()
            .filter(|(relative, _)| {
                module_path(relative).is_some_and(|path| modules.get(&path) == Some(relative))
            })
            .flat_map(|(relative, file)| Scope::build(file, relative).direct_imports())
            .collect();
        for _ in 0..aliases.len() {
            let mut changed = false;
            for (alias, target) in &aliases {
                if let Some(model) = models.paths.get(target).cloned()
                    && !models.paths.contains_key(alias)
                {
                    models.paths.insert(alias.clone(), model);
                    changed = true;
                }
            }
            if !changed {
                break;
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
                        if !matches!(
                            kind.as_str(),
                            "has_many"
                                | "has_one"
                                | "belongs_to_many"
                                | "has_many_through"
                                | "has_one_through"
                                | "morph_many"
                                | "morph_one"
                                | "morph_to_many"
                                | "morphed_by_many"
                        ) {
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
                related: target.to_owned(),
                pivot: None,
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
            related: target.to_owned(),
            pivot: Some(format!("table:{table}")),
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

    pub fn relationship_fields(
        &self,
        table: &str,
        fields: impl Iterator<Item = String>,
    ) -> Result<BTreeSet<String>, String> {
        let mut resources = BTreeSet::new();
        for field in fields {
            if self
                .relationships
                .contains_key(&(table.to_owned(), field.clone()))
            {
                let relation = self
                    .relation(table, &field)
                    .ok_or("unresolved native relationship field")?;
                resources.insert(relation.related.clone());
                resources.extend(relation.pivot.iter().cloned());
            }
        }
        Ok(resources)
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

    pub fn factory(&self, path: &syn::Path) -> bool {
        path.segments
            .last()
            .is_some_and(|part| self.factories.contains(&part.ident.to_string()))
    }

    pub fn table(&self, name: &str) -> Option<Option<&str>> {
        self.tables.get(name).map(|value| value.as_deref())
    }

    pub fn type_table(&self, ty: &Type, scope: &Scope) -> Option<Option<&str>> {
        match ty {
            Type::Path(ty) if ty.qself.is_none() => {
                if self.factory(&ty.path) {
                    Some(None)
                } else {
                    self.path_table(&ty.path, scope)
                }
            }
            Type::Reference(ty) => self.type_table(&ty.elem, scope),
            Type::Paren(ty) => self.type_table(&ty.elem, scope),
            _ => None,
        }
    }

    fn local_origin(
        &self,
        expression: &Expr,
        scope: &Scope,
        bindings: &BTreeMap<String, Option<String>>,
    ) -> Option<Option<String>> {
        let expression = match expression {
            Expr::Try(value) => return self.local_origin(&value.expr, scope, bindings),
            Expr::Await(value) => return self.local_origin(&value.base, scope, bindings),
            Expr::Paren(value) => return self.local_origin(&value.expr, scope, bindings),
            _ => expression,
        };
        match expression {
            Expr::Macro(value) if value.mac.path.segments.last()?.ident == "create" => {
                if let Ok(Expr::Struct(model)) = value.mac.parse_body::<Expr>() {
                    return self
                        .path_table(&model.path, scope)
                        .map(|table| table.map(str::to_owned));
                }
                let mutation = value.mac.parse_body::<ModelMutation>().ok()?;
                let Expr::MethodCall(method) = mutation.target else {
                    return None;
                };
                let Expr::Path(receiver) = *method.receiver else {
                    return None;
                };
                let parent = bindings.get(&receiver.path.get_ident()?.to_string())?;
                if !method.args.is_empty() || receiver.qself.is_some() {
                    return Some(None);
                }
                Some(parent.as_deref().and_then(|table| {
                    self.relation(table, &method.method.to_string())
                        .map(|relation| relation.related.clone())
                }))
            }
            Expr::Call(value) => {
                let Expr::Path(path) = value.func.as_ref() else {
                    return None;
                };
                let mut segments = path.path.segments.iter().rev();
                if !matches!(
                    segments.next()?.ident.to_string().as_str(),
                    "find" | "find_or_fail" | "first_where"
                ) {
                    return None;
                }
                let mut model = path.path.clone();
                model.segments.pop();
                self.path_table(&model, scope)
                    .map(|table| table.map(str::to_owned))
            }
            Expr::MethodCall(method) if lookup_method(&method.method.to_string()) => {
                let mut root = &*method.receiver;
                let mut proven = true;
                while let Expr::MethodCall(modifier) = root {
                    proven &= query_modifier(&modifier.method.to_string());
                    root = &modifier.receiver;
                }
                let Expr::Call(call) = root else {
                    return None;
                };
                let Expr::Path(path) = &*call.func else {
                    return None;
                };
                let mut model = path.path.clone();
                if path.qself.is_some() || model.segments.pop()?.into_value().ident != "query" {
                    return None;
                }
                self.path_table(&model, scope).map(|table| {
                    if proven && call.args.is_empty() {
                        table.map(str::to_owned)
                    } else {
                        None
                    }
                })
            }
            _ => None,
        }
    }

    fn nested_targets<'a>(
        &self,
        expressions: impl IntoIterator<Item = &'a Expr>,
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
                        let fields =
                            expression
                                .fields
                                .iter()
                                .filter_map(|field| match &field.member {
                                    syn::Member::Named(name) => Some(name.to_string()),
                                    _ => None,
                                });
                        match self.models.relationship_fields(table, fields) {
                            Ok(resources) => self.resources.extend(resources),
                            Err(_) => self.unresolved = true,
                        }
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
        let mut targets = Targets {
            models: self,
            scope,
            resources: BTreeSet::new(),
            unresolved: false,
        };
        for expression in expressions {
            syn::visit::Visit::visit_expr(&mut targets, expression);
        }
        if targets.unresolved {
            return Err("unresolved model creation target or opaque nested expression".into());
        }
        Ok(targets.resources)
    }

    pub fn create_fields<'a>(
        &self,
        table: &str,
        fields: impl IntoIterator<Item = (&'a str, &'a Expr)>,
        scope: &Scope,
    ) -> Result<BTreeSet<String>, String> {
        let fields: Vec<_> = fields.into_iter().collect();
        let mut resources =
            self.relationship_fields(table, fields.iter().map(|(name, _)| (*name).to_owned()))?;
        resources.extend(self.nested_targets(fields.iter().map(|(_, value)| *value), scope)?);
        Ok(resources)
    }

    pub fn create_targets(
        &self,
        mac: &syn::Macro,
        scope: &Scope,
    ) -> Result<BTreeSet<String>, String> {
        let expression = mac
            .parse_body::<Expr>()
            .map_err(|_| "unsupported model creation syntax")?;
        if !matches!(expression, Expr::Struct(_) | Expr::Array(_)) {
            return Err("expected explicit native model struct creation".into());
        }
        let resources = self.nested_targets([&expression], scope)?;
        if resources.is_empty() {
            return Err("unresolved model creation target".into());
        }
        Ok(resources)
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
                            .local_origin(&init.expr, self.scope, self.tables)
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
    fn canonical_model_reexports_preserve_the_actual_table() {
        let files = [
            ("src/lib.rs", "mod models;"),
            (
                "src/models/mod.rs",
                "mod invoice; pub use invoice::Invoice;",
            ),
            (
                "src/models/invoice.rs",
                r#"#[model(table = "invoices")] pub struct Invoice {}"#,
            ),
        ]
        .map(|(path, source)| (path.to_owned(), syn::parse_file(source).unwrap()));
        let (models, findings) = Models::build(&files, |_| true);
        assert!(findings.is_empty());
        let scope = Scope::build(
            &syn::parse_file("use crate::models::Invoice;").unwrap(),
            "src/actions.rs",
        );
        assert_eq!(
            models.path_table(&syn::parse_str("Invoice").unwrap(), &scope),
            Some(Some("table:invoices"))
        );
        let opaque = Scope::build(
            &syn::parse_file("#[cfg(test)] use crate::models::Invoice;").unwrap(),
            "src/actions.rs",
        );
        assert_eq!(
            models.path_table(&syn::parse_str("Invoice").unwrap(), &opaque),
            Some(None)
        );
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
            "async fn issue() { let invoice = Invoice::query().filter(condition).first_or_fail().await?; }",
        ] {
            let function = syn::parse_str(source).unwrap();
            assert_eq!(
                InstanceBindings::build(&function, &models, &scope).table("invoice"),
                Some(Some("table:invoices"))
            );
        }
        for source in [
            "async fn issue(invoice: other::Invoice) {}",
            "async fn issue() { let invoice = Invoice::query().connection(other).first_or_fail().await?; }",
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
