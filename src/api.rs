use std::collections::{BTreeMap, BTreeSet};
use syn::{Item, UseTree, Visibility, visit::Visit};

fn visible(visibility: &Visibility) -> bool {
    !matches!(visibility, Visibility::Inherited)
}

fn record_import(
    alias: String,
    path: Vec<String>,
    imports: &mut BTreeMap<String, Vec<String>>,
    findings: &mut BTreeSet<String>,
) {
    if imports
        .insert(alias.clone(), path.clone())
        .is_some_and(|previous| previous != path)
    {
        findings.insert(format!("api-leak: ambiguous conditional import {alias}"));
    }
}

fn collect_imports(
    tree: &UseTree,
    prefix: &mut Vec<String>,
    imports: &mut BTreeMap<String, Vec<String>>,
    findings: &mut BTreeSet<String>,
) {
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            collect_imports(&path.tree, prefix, imports, findings);
            prefix.pop();
        }
        UseTree::Group(group) => {
            for item in &group.items {
                collect_imports(item, prefix, imports, findings);
            }
        }
        UseTree::Name(name) => {
            let name = name.ident.to_string();
            let mut path = prefix.clone();
            let alias = if name == "self" {
                prefix.last().cloned().unwrap_or(name)
            } else {
                path.push(name.clone());
                name
            };
            record_import(alias, path, imports, findings);
        }
        UseTree::Rename(rename) => {
            let mut path = prefix.clone();
            if rename.ident != "self" {
                path.push(rename.ident.to_string());
            }
            record_import(rename.rename.to_string(), path, imports, findings);
        }
        UseTree::Glob(_) => {
            findings.insert("api-leak: API glob import obscures boundary type resolution".into());
        }
    }
}

struct Types {
    imports: BTreeMap<String, Vec<String>>,
    findings: BTreeSet<String>,
}

impl Types {
    fn inspect(&mut self, path: &syn::Path) {
        let mut names: Vec<_> = path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        let mut seen = BTreeSet::new();
        while let Some(first) = names.first()
            && let Some(import) = self.imports.get(first)
        {
            if !seen.insert(first.clone()) {
                self.findings
                    .insert("api-leak: cyclic import resolution".into());
                return;
            }
            let mut resolved = import.clone();
            resolved.extend(names.iter().skip(1).cloned());
            if resolved == names {
                break;
            }
            names = resolved;
        }
        let Some(first) = names.first() else { return };
        let forbidden = matches!(
            first.as_str(),
            "laravel" | "laravel_rust" | "sqlx" | "redis" | "reqwest" | "axum" | "super"
        ) || first == "crate"
            && !matches!(names.get(1).map(String::as_str), Some("shared" | "api"))
            && !(names.get(1).is_some_and(|name| name == "features")
                && names.get(3).is_some_and(|name| name == "api"))
            || matches!(first.as_str(), "std" | "core")
                && names.iter().any(|name| {
                    matches!(
                        name.as_str(),
                        "Mutex" | "RwLock" | "RefCell" | "Cell" | "UnsafeCell"
                    )
                });
        if forbidden {
            self.findings.insert(format!(
                "api-leak: forbidden boundary path {}",
                names.join("::")
            ));
        }
    }
}

impl<'ast> Visit<'ast> for Types {
    fn visit_type_macro(&mut self, _: &'ast syn::TypeMacro) {
        self.findings
            .insert("api-leak: opaque macro in contract type".into());
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        self.inspect(path);
        syn::visit::visit_path(self, path);
    }
}

pub fn signatures(file: &syn::File) -> BTreeSet<String> {
    let mut checker = Types {
        imports: BTreeMap::new(),
        findings: BTreeSet::new(),
    };
    for item in &file.items {
        match item {
            Item::Use(item) => collect_imports(
                &item.tree,
                &mut Vec::new(),
                &mut checker.imports,
                &mut checker.findings,
            ),
            Item::ExternCrate(item) => {
                let name = item.ident.to_string();
                let alias = item
                    .rename
                    .as_ref()
                    .map_or_else(|| name.clone(), |(_, alias)| alias.to_string());
                record_import(
                    alias,
                    vec![name],
                    &mut checker.imports,
                    &mut checker.findings,
                );
            }
            _ => {}
        }
    }
    for item in &file.items {
        match item {
            Item::Use(item) if visible(&item.vis) => {
                checker
                    .findings
                    .insert("api-leak: public re-export obscures the declared contract".into());
            }
            Item::ExternCrate(item) if visible(&item.vis) => {
                checker
                    .findings
                    .insert("api-leak: public external crate re-export".into());
            }
            Item::Mod(item) if visible(&item.vis) => {
                if let Some((_, items)) = &item.content {
                    let nested = syn::File {
                        shebang: None,
                        attrs: item.attrs.clone(),
                        items: items.clone(),
                    };
                    checker.findings.extend(signatures(&nested));
                }
            }
            Item::Macro(_) | Item::Verbatim(_) => {
                checker
                    .findings
                    .insert("api-leak: opaque contract item".into());
            }
            Item::Fn(item) if visible(&item.vis) => checker.visit_signature(&item.sig),
            Item::Struct(item) if visible(&item.vis) => {
                checker.visit_generics(&item.generics);
                for field in &item.fields {
                    checker.visit_type(&field.ty);
                }
            }
            Item::Enum(item) if visible(&item.vis) => {
                checker.visit_generics(&item.generics);
                for variant in &item.variants {
                    for field in &variant.fields {
                        checker.visit_type(&field.ty);
                    }
                }
            }
            Item::Trait(item) if visible(&item.vis) => {
                checker.visit_generics(&item.generics);
                for bound in &item.supertraits {
                    checker.visit_type_param_bound(bound);
                }
                for item in &item.items {
                    match item {
                        syn::TraitItem::Fn(item) => checker.visit_signature(&item.sig),
                        syn::TraitItem::Type(item) => {
                            checker.visit_generics(&item.generics);
                            for bound in &item.bounds {
                                checker.visit_type_param_bound(bound);
                            }
                            if let Some((_, ty)) = &item.default {
                                checker.visit_type(ty);
                            }
                        }
                        syn::TraitItem::Const(item) => checker.visit_type(&item.ty),
                        syn::TraitItem::Macro(_) | syn::TraitItem::Verbatim(_) => {
                            checker
                                .findings
                                .insert("api-leak: opaque trait contract item".into());
                        }
                        _ => {}
                    }
                }
            }
            Item::Union(item) if visible(&item.vis) => {
                checker.visit_generics(&item.generics);
                for field in &item.fields.named {
                    checker.visit_type(&field.ty);
                }
            }
            Item::TraitAlias(item) if visible(&item.vis) => {
                checker.visit_generics(&item.generics);
                for bound in &item.bounds {
                    checker.visit_type_param_bound(bound);
                }
            }
            Item::Type(item) => {
                checker.visit_generics(&item.generics);
                checker.visit_type(&item.ty);
            }
            Item::Const(item) if visible(&item.vis) => checker.visit_type(&item.ty),
            Item::Static(item) if visible(&item.vis) => checker.visit_type(&item.ty),
            Item::Impl(item) => {
                checker.visit_generics(&item.generics);
                checker.visit_type(&item.self_ty);
                if let Some((_, path, _)) = &item.trait_ {
                    checker.visit_path(path);
                }
                for child in &item.items {
                    match child {
                        syn::ImplItem::Fn(method)
                            if item.trait_.is_some() || visible(&method.vis) =>
                        {
                            checker.visit_signature(&method.sig)
                        }
                        syn::ImplItem::Type(item) => checker.visit_type(&item.ty),
                        syn::ImplItem::Const(item) if visible(&item.vis) => {
                            checker.visit_type(&item.ty)
                        }
                        syn::ImplItem::Macro(_) | syn::ImplItem::Verbatim(_) => {
                            checker
                                .findings
                                .insert("api-leak: opaque implementation contract item".into());
                        }
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
    checker.findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_direct_and_renamed_framework_or_private_boundary_types() {
        for source in [
            "pub fn handle(request: laravel::http::Request) {}",
            "use laravel::http::Request as Input; pub struct Dto { value: Input }",
            "use crate::features::billing::persistence::Row as Hidden; pub type Public = Hidden;",
            "use super::actions::Internal; pub trait Api { fn get(&self) -> Internal; }",
            "type Secret = laravel::Result<String>; pub fn get() -> Secret { todo!() }",
            "use std::cell::RefCell as Slot; pub struct Dto { data: Slot<String> }",
        ] {
            assert!(
                !signatures(&syn::parse_file(source).unwrap()).is_empty(),
                "{source}"
            );
        }
    }

    #[test]
    fn rejects_chained_imports_conditional_aliases_and_public_reexports() {
        for source in [
            "use laravel::http as h; use h::Request as Input; pub fn handle(input: Input) {}",
            "#[cfg(unix)] use laravel::http::Request as Input; #[cfg(windows)] use std::string::String as Input; pub fn handle(input: Input) {}",
            "pub use laravel::http::Request;",
            "pub mod nested { pub use laravel::http::Request; }",
            "extern crate laravel as framework; pub fn handle(value: framework::Request) {}",
            "pub fn handle(value: contract_type!()) {}",
            "pub trait Api { generate_method!(); }",
            "pub struct Dto; impl Dto { generate_method!(); }",
            "pub union Dto { field: laravel::Request }",
        ] {
            assert!(
                !signatures(&syn::parse_file(source).unwrap()).is_empty(),
                "{source}"
            );
        }
    }

    #[test]
    fn native_api_may_call_implementation_without_leaking_it() {
        let file = syn::parse_file("pub fn total(value: u64) -> u64 { super::actions::total(value) } pub struct Invoice { pub cents: u64 } pub fn shared() -> crate::features::other::api::Value { todo!() }").unwrap();
        assert!(signatures(&file).is_empty());
    }
}
