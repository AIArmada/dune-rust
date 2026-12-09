use std::collections::{BTreeMap, BTreeSet};
use syn::{Expr, Item, Lit, Meta, Pat, Token, Type, punctuated::Punctuated, visit::Visit};

#[derive(Default)]
pub struct Models {
    tables: BTreeMap<String, Option<String>>,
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
                    models.tables.insert(name, if valid { table } else { None });
                }
            }
        }
        (models, findings)
    }

    pub fn table(&self, name: &str) -> Option<Option<&str>> {
        self.tables.get(name).map(|value| value.as_deref())
    }

    pub fn type_table(&self, ty: &Type) -> Option<Option<&str>> {
        match ty {
            Type::Path(ty) if ty.qself.is_none() => {
                self.table(&ty.path.segments.last()?.ident.to_string())
            }
            Type::Reference(ty) => self.type_table(&ty.elem),
            Type::Paren(ty) => self.type_table(&ty.elem),
            _ => None,
        }
    }

    fn local_origin(&self, expression: &Expr) -> Option<Option<String>> {
        let expression = match expression {
            Expr::Try(value) => return self.local_origin(&value.expr),
            Expr::Await(value) => return self.local_origin(&value.base),
            Expr::Paren(value) => return self.local_origin(&value.expr),
            _ => expression,
        };
        match expression {
            Expr::Macro(value) if value.mac.path.segments.last()?.ident == "create" => {
                let expression = value.mac.parse_body::<Expr>().ok()?;
                let Expr::Struct(model) = expression else {
                    return None;
                };
                self.table(&model.path.segments.last()?.ident.to_string())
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
                self.table(&segments.next()?.ident.to_string())
                    .map(|table| table.map(str::to_owned))
            }
            _ => None,
        }
    }

    pub fn create_targets(&self, mac: &syn::Macro) -> Result<BTreeSet<String>, String> {
        struct Targets<'a> {
            models: &'a Models,
            resources: BTreeSet<String>,
            unresolved: bool,
        }
        impl<'ast> syn::visit::Visit<'ast> for Targets<'_> {
            fn visit_expr_struct(&mut self, expression: &'ast syn::ExprStruct) {
                let name = expression
                    .path
                    .segments
                    .last()
                    .map(|segment| segment.ident.to_string());
                match name.as_deref().and_then(|name| self.models.table(name)) {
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
    pub fn build(function: &syn::ItemFn, models: &Models) -> Self {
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
                && models.type_table(&argument.ty).is_some()
            {
                tables.insert(binding.ident.to_string(), None);
            }
        }
        struct Locals<'a> {
            models: &'a Models,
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
                        self.models.type_table(&typed.ty),
                    ),
                    _ => (None, None),
                };
                if let Some(binding) = binding {
                    let name = binding.ident.to_string();
                    let origin = local.init.as_ref().and_then(|init| {
                        self.models.local_origin(&init.expr).or_else(|| {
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
        for source in [
            "async fn issue() { let mut invoice = create!(Invoice { id: 1 }).await?; }",
            "async fn issue() { let invoice: Invoice = Invoice::find_or_fail(1).await?; }",
        ] {
            let function = syn::parse_str(source).unwrap();
            assert_eq!(
                InstanceBindings::build(&function, &models).table("invoice"),
                Some(Some("table:invoices"))
            );
        }
        for source in [
            "async fn issue(invoice: Invoice) {}",
            "async fn issue() { let invoice: Invoice = helper(); }",
            "async fn issue() { let mut invoice = create!(Invoice { id: 1 }).await?; invoice = helper(); }",
            "async fn issue() { let mut invoice = create!(Invoice { id: 1 }).await?; helper(&mut invoice); }",
            "async fn issue() { let invoice = create!(Invoice { id: 1 }).await?; let invoice = helper(); }",
        ] {
            let function = syn::parse_str(source).unwrap();
            assert_eq!(
                InstanceBindings::build(&function, &models).table("invoice"),
                Some(None),
                "{source}"
            );
        }
    }

    #[test]
    fn creation_rejects_unresolved_related_models_and_opaque_spreads() {
        let (models, _) = models(r#"#[model(table = "invoices")] struct Invoice { id: i64 }"#);
        let parse = |value: &str| syn::parse_str::<syn::Macro>(value).unwrap();
        assert_eq!(
            models
                .create_targets(&parse("create!(Invoice { id: 1 })"))
                .unwrap(),
            BTreeSet::from(["table:invoices".into()])
        );
        assert!(
            models
                .create_targets(&parse("create!(Invoice { customer: Customer { id: 1 } })"))
                .is_err()
        );
        assert!(
            models
                .create_targets(&parse("create!(Invoice { ..input })"))
                .is_err()
        );
    }
}
