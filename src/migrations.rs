use crate::policy::{Catalog, Package};
use std::{collections::BTreeSet, fs, path::Path};
use syn::{Expr, ExprMethodCall, FnArg, Item, Lit, Pat, Type, visit::Visit};

fn literal(expression: &Expr) -> Option<&syn::LitStr> {
    match expression {
        Expr::Lit(value) => match &value.lit {
            Lit::Str(value) => Some(value),
            _ => None,
        },
        _ => None,
    }
}

fn receiver(expression: &Expr, name: &str) -> bool {
    matches!(expression, Expr::Path(path) if path.path.is_ident(name))
}

fn transaction_parameter(function: &syn::ItemFn) -> Option<String> {
    if function.sig.asyncness.is_none() || function.sig.inputs.len() != 1 {
        return None;
    }
    let FnArg::Typed(argument) = function.sig.inputs.first()? else {
        return None;
    };
    let Pat::Ident(binding) = argument.pat.as_ref() else {
        return None;
    };
    let Type::Reference(reference) = argument.ty.as_ref() else {
        return None;
    };
    let Type::Path(ty) = reference.elem.as_ref() else {
        return None;
    };
    let kind = ty.path.segments.last()?.ident.to_string();
    if (kind == "AnyTransaction" && reference.mutability.is_some())
        || (kind == "AnyConnection" && reference.mutability.is_none())
    {
        Some(binding.ident.to_string())
    } else {
        None
    }
}

struct Schema<'a> {
    receiver: String,
    owns: &'a dyn Fn(&str) -> bool,
    findings: BTreeSet<String>,
}

impl Schema<'_> {
    fn authorize(&mut self, table: &Expr) {
        let Some(table) = literal(table) else {
            self.findings
                .insert("schema mutation requires a literal table".into());
            return;
        };
        if !(self.owns)(&format!("table:{}", table.value())) {
            self.findings
                .insert(format!("migration targets unowned table {}", table.value()));
        }
    }

    fn schema(&mut self, call: &ExprMethodCall) {
        let name = call.method.to_string();
        let expected = match name.as_str() {
            "create" | "alter" => 2,
            "drop" | "drop_if_exists" => 1,
            "rename" => 2,
            _ => {
                self.findings
                    .insert(format!("unsupported native schema operation {name}"));
                return;
            }
        };
        if call.args.len() != expected {
            self.findings
                .insert("unexpected schema operation argument count".into());
            return;
        }
        if let Some(table) = call.args.first() {
            self.authorize(table);
        }
        if name == "rename" {
            if let Some(target) = call.args.iter().nth(1) {
                self.authorize(target);
            }
        } else if matches!(name.as_str(), "create" | "alter")
            && !matches!(call.args.iter().nth(1), Some(Expr::Closure(_)))
        {
            self.findings
                .insert("schema blueprint must be a directly visible closure".into());
        }
    }
}

impl<'ast> Visit<'ast> for Schema<'_> {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Expr::Path(path) = call.func.as_ref()
            && path.path.segments.iter().any(|segment| {
                matches!(
                    segment.ident.to_string().as_str(),
                    "db" | "redis" | "storage" | "cache"
                )
            })
        {
            self.findings
                .insert("migration must not access global durable handles".into());
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast ExprMethodCall) {
        if let Expr::MethodCall(builder) = call.receiver.as_ref()
            && builder.method == "schema"
            && receiver(&builder.receiver, &self.receiver)
            && builder.args.is_empty()
        {
            self.schema(call);
            for arg in &call.args {
                self.visit_expr(arg);
            }
            return;
        }
        if receiver(&call.receiver, &self.receiver) {
            self.findings.insert(format!("unsupported migration receiver operation {}; use a literal native schema operation", call.method));
        }
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        if path.path.is_ident(&self.receiver) {
            self.findings
                .insert("migration connection must not escape the visible schema chain".into());
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.findings.insert(format!(
            "opaque migration macro {} is unsupported",
            mac.path
                .segments
                .last()
                .map(|segment| segment.ident.to_string())
                .unwrap_or_default()
        ));
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if matches!(&local.pat, Pat::Ident(binding) if binding.ident == self.receiver) {
            self.findings
                .insert("migration connection shadowing is unsupported".into());
        }
        syn::visit::visit_local(self, local);
    }
}

fn inspect(file: &syn::File, owns: &dyn Fn(&str) -> bool) -> BTreeSet<String> {
    let mut findings = BTreeSet::new();
    let mut entry = None;
    for item in &file.items {
        match item {
            Item::Use(_) => {}
            Item::Fn(function) if function.sig.ident == "migrate" && entry.is_none() => {
                entry = Some(function)
            }
            _ => {
                findings
                    .insert("migration file must contain one migrate function and imports".into());
            }
        }
    }
    let Some(function) = entry else {
        findings.insert("missing native migrate function".into());
        return findings;
    };
    let Some(receiver) = transaction_parameter(function) else {
        findings
            .insert("migrate requires a native AnyTransaction or AnyConnection reference".into());
        return findings;
    };
    let mut checker = Schema {
        receiver,
        owns,
        findings,
    };
    checker.visit_block(&function.block);
    checker.findings
}

pub fn check(root: &Path, package: &Package, catalog: &Catalog) -> Vec<String> {
    let relative = Path::new("database/migrations");
    let directory = match crate::paths::within(root, relative) {
        Ok(path) => path,
        Err(error) => return vec![format!("migration-owner: {}: {error}", package.name)],
    };
    if !directory.exists() {
        return Vec::new();
    }
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(error) => return vec![format!("migration-owner: {}: {error}", package.name)],
    };
    let mut findings = Vec::new();
    for entry in entries {
        let result = (|| -> Result<(), String> {
            let entry = entry.map_err(|error| error.to_string())?;
            let path = entry.path();
            if entry
                .file_type()
                .map_err(|error| error.to_string())?
                .is_symlink()
            {
                return Err(format!("symlink migration {}", path.display()));
            }
            if path.extension().is_none_or(|ext| ext != "rs") {
                return Ok(());
            }
            let label = path
                .strip_prefix(root)
                .map_err(|error| error.to_string())?
                .display();
            let file =
                syn::parse_file(&fs::read_to_string(&path).map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())?;
            for issue in inspect(&file, &|resource| catalog.owns_resource(package, resource)) {
                findings.push(format!(
                    "migration-owner: {}:{label}: {issue}",
                    package.name
                ));
            }
            Ok(())
        })();
        if let Err(error) = result {
            findings.push(format!("migration-owner: {}: {error}", package.name));
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evaluate(body: &str) -> BTreeSet<String> {
        let source = format!(
            "pub async fn migrate(tx: &mut AnyTransaction<'_>) -> laravel::Result<()> {{ {body} }}"
        );
        inspect(&syn::parse_file(&source).unwrap(), &|resource| {
            resource == "table:invoices"
        })
    }

    #[test]
    fn native_migrations_require_owned_literal_tables() {
        assert!(
            evaluate(r#"tx.schema().create("invoices", |table| { table.id(); }).await"#).is_empty()
        );
        assert!(
            !evaluate(r#"tx.schema().alter("users", |table| { table.id(); }).await"#).is_empty()
        );
        assert!(!evaluate("tx.schema().drop_if_exists(name).await").is_empty());
        assert!(!evaluate(r#"tx.schema().rename("invoices", "users").await"#).is_empty());
    }

    #[test]
    fn rejects_raw_migration_sql_handles_and_opaque_macros() {
        assert!(!evaluate(r#"tx.query("DROP TABLE users").statement().await"#).is_empty());
        assert!(!evaluate("let schema = tx.schema(); Ok(())").is_empty());
        assert!(!evaluate("helper(tx).await").is_empty());
        assert!(!evaluate(r#"laravel::db::table("users").delete().await?; Ok(())"#).is_empty());
        assert!(!evaluate(r#"db::connection("other").await?; Ok(())"#).is_empty());
        assert!(!evaluate("generate!(); Ok(())").is_empty());
    }
}
