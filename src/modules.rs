use crate::policy::{Catalog, Metadata};
use std::{collections::BTreeSet, fs, path::Path};
use syn::{Item, Visibility};

fn read(root: &Path, relative: &str) -> Result<syn::File, String> {
    let path = crate::paths::within(root, Path::new(relative))?;
    let text = fs::read_to_string(&path).map_err(|error| format!("{relative}: {error}"))?;
    syn::parse_file(&text).map_err(|error| format!("{relative}: {error}"))
}

fn public(visibility: &Visibility) -> bool {
    !matches!(visibility, Visibility::Inherited)
}

fn visibility(item: &Item) -> Option<&Visibility> {
    match item {
        Item::Const(item) => Some(&item.vis),
        Item::Enum(item) => Some(&item.vis),
        Item::Fn(item) => Some(&item.vis),
        Item::Mod(item) => Some(&item.vis),
        Item::Static(item) => Some(&item.vis),
        Item::Struct(item) => Some(&item.vis),
        Item::Trait(item) => Some(&item.vis),
        Item::TraitAlias(item) => Some(&item.vis),
        Item::Type(item) => Some(&item.vis),
        Item::Union(item) => Some(&item.vis),
        Item::Use(item) => Some(&item.vis),
        Item::ExternCrate(item) => Some(&item.vis),
        _ => None,
    }
}

fn canonical_module(module: &syn::ItemMod) -> bool {
    module.content.is_none()
        && !module.attrs.iter().any(|attribute| {
            attribute.path().is_ident("path")
                || attribute.path().is_ident("cfg_attr")
                || attribute.path().is_ident("cfg")
        })
}

fn root_declarations(file: &syn::File, declared: &BTreeSet<String>) -> Vec<String> {
    let mut findings = Vec::new();
    let mut found = BTreeSet::new();
    for item in &file.items {
        match item {
            Item::Mod(module) if canonical_module(module) => {
                let name = module.ident.to_string();
                if !declared.contains(&name) || !found.insert(name.clone()) {
                    findings.push(format!("unexpected or duplicate feature module {name}"));
                }
            }
            _ => findings.push(
                "features/mod.rs may contain only out-of-line feature module declarations".into(),
            ),
        }
    }
    for missing in declared.difference(&found) {
        findings.push(format!("missing feature module {missing}"));
    }
    findings
}

fn feature_declarations(file: &syn::File) -> Vec<String> {
    let mut findings = Vec::new();
    let mut api = 0;
    for item in &file.items {
        if let Item::Mod(module) = item
            && module.ident == "api"
        {
            api += 1;
            if !public(&module.vis) || !canonical_module(module) {
                findings.push("api must be a visible out-of-line module".into());
            }
            continue;
        }
        if visibility(item).is_some_and(public) {
            findings.push("feature internals must be private; expose contracts in api.rs".into());
        }
        if matches!(item, Item::Macro(_) | Item::Verbatim(_)) {
            findings.push("opaque items in feature module root are unsupported".into());
        }
    }
    if api != 1 {
        findings.push("feature requires exactly one api module".into());
    }
    findings
}

fn api_declarations(file: &syn::File) -> Vec<String> {
    let mut findings = Vec::new();
    for item in &file.items {
        if visibility(item).is_some_and(public)
            && matches!(item, Item::Use(_) | Item::Mod(_) | Item::ExternCrate(_))
        {
            findings.push("public API re-exports and nested modules are forbidden; declare the contract directly".into());
        }
        if matches!(item, Item::Macro(_) | Item::Verbatim(_)) {
            findings.push("opaque API items are unsupported".into());
        }
    }
    findings
}

pub fn check(metadata: &Metadata, catalog: &Catalog) -> Vec<String> {
    let mut findings = Vec::new();
    for package in metadata.members() {
        let Some(features) = catalog.local_features(package) else {
            continue;
        };
        let Some(root) = package.manifest_path.parent() else {
            continue;
        };
        let path = root.join("src/features");
        if features.is_empty() && !path.exists() {
            continue;
        }
        let declared: BTreeSet<_> = features.into_iter().map(str::to_owned).collect();
        let mut report = |file: &str, issues: Vec<String>| {
            findings.extend(issues.into_iter().map(|issue| {
                if let Some(message) = issue.strip_prefix("api-leak: ") {
                    format!("api-leak: {}:{file}: {message}", package.name)
                } else {
                    format!("module-boundary: {}:{file}: {issue}", package.name)
                }
            }));
        };
        match read(root, "src/lib.rs") {
            Ok(file) => {
                let count = file.items.iter().filter(|item| matches!(item, Item::Mod(module) if module.ident == "features" && canonical_module(module))).count();
                if count != 1 {
                    report(
                        "src/lib.rs",
                        vec!["expected one out-of-line features module".into()],
                    );
                }
            }
            Err(error) => report("src/lib.rs", vec![error]),
        }
        match read(root, "src/features/mod.rs") {
            Ok(file) => report("src/features/mod.rs", root_declarations(&file, &declared)),
            Err(error) => report("src/features/mod.rs", vec![error]),
        }
        for feature in &declared {
            if syn::parse_str::<syn::Ident>(feature).is_err() {
                report(
                    "src/features/mod.rs",
                    vec![format!("feature {feature} is not a Rust module identifier")],
                );
                continue;
            }
            let module = format!("src/features/{feature}/mod.rs");
            match read(root, &module) {
                Ok(file) => report(&module, feature_declarations(&file)),
                Err(error) => report(&module, vec![error]),
            }
            let api = format!("src/features/{feature}/api.rs");
            match read(root, &api) {
                Ok(file) => {
                    report(&api, api_declarations(&file));
                    report(&api, crate::api::signatures(&file).into_iter().collect());
                }
                Err(error) => report(&api, vec![error]),
            }
        }
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_has_one_visible_api_and_private_implementation() {
        let source = syn::parse_file("pub(crate) mod api; mod actions; mod persistence;").unwrap();
        assert!(feature_declarations(&source).is_empty());
        let source =
            syn::parse_file("pub mod api; pub(crate) mod actions; pub use actions::issue;")
                .unwrap();
        assert_eq!(feature_declarations(&source).len(), 2);
    }

    #[test]
    fn rejects_public_reexports_and_opaque_api_items() {
        let source =
            syn::parse_file("pub use super::actions::issue; pub mod hidden; generate!();").unwrap();
        assert_eq!(api_declarations(&source).len(), 3);
        assert!(
            api_declarations(&syn::parse_file("pub struct Invoice { pub cents: u64 }").unwrap())
                .is_empty()
        );
    }

    #[test]
    fn canonical_boundaries_cannot_be_retargeted_with_path_attributes() {
        let declared = BTreeSet::from(["billing".to_owned()]);
        let root = syn::parse_file(r#"#[path = "alternate.rs"] mod billing;"#).unwrap();
        assert!(!root_declarations(&root, &declared).is_empty());
        let feature = syn::parse_file(r#"#[path = "alternate.rs"] pub(crate) mod api;"#).unwrap();
        assert!(!feature_declarations(&feature).is_empty());
        let conditional =
            syn::parse_file(r#"#[cfg_attr(unix, path = "alternate.rs")] pub(crate) mod api;"#)
                .unwrap();
        assert!(!feature_declarations(&conditional).is_empty());
        let disabled = syn::parse_file("#[cfg(any())] pub(crate) mod api;").unwrap();
        assert!(!feature_declarations(&disabled).is_empty());
        let disabled = syn::parse_file("#[cfg(any())] mod billing;").unwrap();
        assert!(!root_declarations(&disabled, &declared).is_empty());
    }

    #[test]
    fn declared_feature_modules_match_metadata() {
        let declared = BTreeSet::from(["billing".to_owned()]);
        assert!(
            root_declarations(
                &syn::parse_file("pub(crate) mod billing;").unwrap(),
                &declared
            )
            .is_empty()
        );
        assert_eq!(
            root_declarations(&syn::parse_file("mod other;").unwrap(), &declared).len(),
            2
        );
    }
}
