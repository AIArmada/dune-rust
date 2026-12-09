use crate::policy::{Catalog, Package};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
use syn::{
    Expr, ExprMethodCall, FnArg, Item, Lit, LitStr, Pat, Token, Type, UseTree,
    parse::{Parse, ParseStream},
    visit::Visit,
};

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
    if (kind == "Transaction" && reference.mutability.is_some())
        || (kind == "Connection" && reference.mutability.is_none())
    {
        Some(binding.ident.to_string())
    } else {
        None
    }
}

struct Registration {
    directory: LitStr,
}

impl Parse for Registration {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        input.parse::<syn::Visibility>()?;
        input.parse::<Token![fn]>()?;
        input.parse::<syn::Ident>()?;
        input.parse::<Token![=]>()?;
        let directory = input.parse()?;
        if !input.is_empty() {
            return Err(input.error("expected a literal native migrations directory"));
        }
        Ok(Self { directory })
    }
}

#[derive(Default)]
struct Registrations {
    directories: BTreeSet<PathBuf>,
    findings: BTreeSet<String>,
}

impl<'ast> Visit<'ast> for Registrations {
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if mac
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "migrations")
        {
            match mac.parse_body::<Registration>() {
                Ok(registration) => {
                    self.directories
                        .insert(PathBuf::from(registration.directory.value()));
                }
                Err(error) => {
                    self.findings.insert(format!(
                        "unresolved native migrations registration: {error}"
                    ));
                }
            }
        } else if mac
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "schema")
        {
            self.findings
                .insert("native schema dump requires separate physical schema proof".into());
        }
        syn::visit::visit_macro(self, mac);
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        fn opaque(tree: &UseTree) -> bool {
            match tree {
                UseTree::Path(path) => opaque(&path.tree),
                UseTree::Group(group) => group.items.iter().any(opaque),
                UseTree::Rename(rename) => {
                    matches!(rename.ident.to_string().as_str(), "migrations" | "schema")
                }
                _ => false,
            }
        }
        if opaque(&item.tree) {
            self.findings
                .insert("native migration/schema registration aliases are unsupported".into());
        }
    }
}

fn registration_directories(
    files: &[(String, syn::File)],
) -> (BTreeSet<PathBuf>, BTreeSet<String>) {
    let mut visitor = Registrations::default();
    for (_, file) in files {
        visitor.visit_file(file);
    }
    (visitor.directories, visitor.findings)
}

fn durable_import(tree: &UseTree, prefix: &mut Vec<String>) -> bool {
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            let rejected = durable_import(&path.tree, prefix);
            prefix.pop();
            rejected
        }
        UseTree::Group(group) => group.items.iter().any(|item| durable_import(item, prefix)),
        UseTree::Name(name) => {
            let name = name.ident.to_string();
            prefix
                .iter()
                .any(|part| matches!(part.as_str(), "db" | "redis" | "cache" | "storage"))
                && !matches!(
                    name.as_str(),
                    "Transaction" | "Connection" | "Driver" | "col" | "Lock"
                )
        }
        UseTree::Rename(rename) => {
            prefix
                .iter()
                .any(|part| matches!(part.as_str(), "db" | "redis" | "cache" | "storage"))
                || matches!(
                    rename.ident.to_string().as_str(),
                    "laravel" | "db" | "redis" | "cache" | "storage"
                )
        }
        UseTree::Glob(_) => prefix.iter().any(|part| {
            matches!(
                part.as_str(),
                "db" | "redis" | "cache" | "storage" | "laravel"
            )
        }),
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
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        if durable_import(&item.tree, &mut Vec::new()) {
            self.findings
                .insert("migration durable imports must use explicit native schema types".into());
        }
    }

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
            Item::Use(item) => {
                if durable_import(&item.tree, &mut Vec::new()) {
                    findings.insert(
                        "migration durable imports must use explicit native schema types".into(),
                    );
                }
            }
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
        findings.insert("migrate requires a native Transaction or Connection reference".into());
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

pub fn check(
    root: &Path,
    package: &Package,
    catalog: &Catalog,
    files: &[(String, syn::File)],
) -> Vec<String> {
    let (mut directories, issues) = registration_directories(files);
    let mut findings: Vec<_> = issues
        .into_iter()
        .map(|issue| format!("migration-owner: {}: {issue}", package.name))
        .collect();
    let conventional = PathBuf::from("database/migrations");
    let registered = directories.clone();
    directories.insert(conventional);
    for relative in directories {
        findings.extend(check_directory(
            root,
            package,
            catalog,
            &relative,
            registered.contains(&relative),
        ));
    }
    findings
}

fn check_directory(
    root: &Path,
    package: &Package,
    catalog: &Catalog,
    relative: &Path,
    required: bool,
) -> Vec<String> {
    let directory = match crate::paths::within(root, relative) {
        Ok(path) => path,
        Err(error) => return vec![format!("migration-owner: {}: {error}", package.name)],
    };
    if !directory.exists() {
        return if required {
            vec![format!(
                "migration-owner: {}: registered migration directory {} does not exist",
                package.name,
                relative.display()
            )]
        } else {
            Vec::new()
        };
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
            "pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {{ {body} }}"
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
    fn discovers_custom_native_migration_paths_and_rejects_opaque_registration() {
        let source =
            syn::parse_file(r#"laravel::db::migrations!(fn migrations = "database/custom");"#)
                .unwrap();
        let (directories, findings) = registration_directories(&[("src/app.rs".into(), source)]);
        assert_eq!(
            directories,
            BTreeSet::from([PathBuf::from("database/custom")])
        );
        assert!(findings.is_empty());
        for source in [
            "laravel::db::migrations!(fn migrations = path);",
            "use laravel::db::migrations as load;",
            "laravel::db::schema!(\"database/schema\");",
        ] {
            let file = syn::parse_file(source).unwrap();
            assert!(
                !registration_directories(&[("src/app.rs".into(), file)])
                    .1
                    .is_empty()
            );
        }
    }

    #[test]
    fn rejects_raw_migration_sql_handles_and_opaque_macros() {
        assert!(!evaluate(r#"tx.query("DROP TABLE users").statement().await"#).is_empty());
        assert!(!evaluate("let schema = tx.schema(); Ok(())").is_empty());
        assert!(!evaluate("helper(tx).await").is_empty());
        assert!(!evaluate(r#"laravel::db::table("users").delete().await?; Ok(())"#).is_empty());
        assert!(!evaluate(r#"db::connection("other").await?; Ok(())"#).is_empty());
        assert!(!evaluate("generate!(); Ok(())").is_empty());
        let file = syn::parse_file("use laravel::db::table as raw; pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> { raw(\"users\").delete().await?; Ok(()) }").unwrap();
        assert!(!inspect(&file, &|_| true).is_empty());
    }
}
