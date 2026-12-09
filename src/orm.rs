use std::collections::{BTreeMap, BTreeSet};
use syn::{Expr, Item, Lit, Meta, Token, punctuated::Punctuated};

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
