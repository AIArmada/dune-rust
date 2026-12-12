use crate::policy::{Catalog, Metadata, Package};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use syn::{
    Attribute, Expr, Item, Lit, LitStr, Macro, Meta, Token, punctuated::Punctuated, visit::Visit,
};

#[derive(Default)]
struct Suppressions {
    findings: BTreeSet<String>,
}

impl Suppressions {
    fn inspect(&mut self, meta: &Meta) {
        let path = meta.path();
        if path.is_ident("allow") || path.is_ident("expect") || path.is_ident("ignore") {
            self.findings
                .insert(format!("no-suppression: {}", path.segments[0].ident));
        }
        if path.is_ident("path") {
            self.findings
                .insert("source-safety: custom module path".into());
        }
        if path.is_ident("cfg_attr")
            && let Meta::List(list) = meta
        {
            match list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) {
                Ok(items) => {
                    for item in items.iter().skip(1) {
                        self.inspect(item);
                    }
                }
                Err(_) => {
                    self.findings
                        .insert("source-safety: unresolved cfg_attr".into());
                }
            }
        }
    }
}

impl<'ast> Visit<'ast> for Suppressions {
    fn visit_attribute(&mut self, attribute: &'ast Attribute) {
        self.inspect(&attribute.meta);
        syn::visit::visit_attribute(self, attribute);
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        if mac
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "include")
        {
            self.findings
                .insert("source-safety: unexpanded include!".into());
        }
        syn::visit::visit_macro(self, mac);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Reference {
    Source(String),
    Generated(String),
}

fn include_reference(mac: &Macro) -> Option<Reference> {
    if let Ok(path) = mac.parse_body::<LitStr>() {
        return Some(Reference::Source(path.value()));
    }
    let Expr::Macro(expression) = mac.parse_body::<Expr>().ok()? else {
        return None;
    };
    if !expression.mac.path.is_ident("concat") {
        return None;
    }
    let parts = expression
        .mac
        .parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
        .ok()?;
    if parts.len() != 2 {
        return None;
    }
    let Expr::Macro(environment) = parts.first()? else {
        return None;
    };
    if !environment.mac.path.is_ident("env")
        || environment.mac.parse_body::<LitStr>().ok()?.value() != "OUT_DIR"
    {
        return None;
    }
    let Expr::Lit(value) = parts.last()? else {
        return None;
    };
    let Lit::Str(value) = &value.lit else {
        return None;
    };
    Some(Reference::Generated(
        value.value().strip_prefix('/')?.to_owned(),
    ))
}

fn inspect_file(file: &syn::File) -> (BTreeSet<String>, Vec<Reference>) {
    let mut visitor = Suppressions::default();
    let mut references = Vec::new();
    for attribute in &file.attrs {
        visitor.visit_attribute(attribute);
    }
    for item in &file.items {
        match item {
            Item::Mod(module) if module.content.is_none() => {
                let mut module = module.clone();
                let paths: Vec<_> = module
                    .attrs
                    .iter()
                    .filter(|attribute| attribute.path().is_ident("path"))
                    .collect();
                if paths.len() == 1
                    && let Meta::NameValue(value) = &paths[0].meta
                    && let Expr::Lit(value) = &value.value
                    && let Lit::Str(value) = &value.lit
                {
                    references.push(Reference::Source(value.value()));
                    module
                        .attrs
                        .retain(|attribute| !attribute.path().is_ident("path"));
                }
                visitor.visit_item_mod(&module);
            }
            Item::Macro(item) if item.mac.path.is_ident("include") => {
                if let Some(reference) = include_reference(&item.mac) {
                    references.push(reference);
                    for attribute in &item.attrs {
                        visitor.visit_attribute(attribute);
                    }
                } else {
                    visitor.visit_item_macro(item);
                }
            }
            _ => visitor.visit_item(item),
        }
    }
    (visitor.findings, references)
}

#[cfg(test)]
fn inspect_text(source: &str) -> Result<BTreeSet<String>, String> {
    syn::parse_file(source)
        .map(|file| inspect_file(&file).0)
        .map_err(|error| error.to_string())
}

fn generated_directories(
    metadata: &Metadata,
    catalog: &Catalog,
) -> Result<BTreeMap<String, PathBuf>, String> {
    let packages: BTreeSet<_> = metadata
        .members()
        .filter(|package| !catalog.generated_sources(package).is_empty())
        .map(|package| package.id.as_str())
        .collect();
    if packages.is_empty() {
        return Ok(BTreeMap::new());
    }
    let output = crate::evidence::capture(
        std::process::Command::new("cargo")
            .args([
                "check",
                "--locked",
                "--workspace",
                "--all-features",
                "--all-targets",
                "--message-format=json",
            ])
            .current_dir(&metadata.workspace_root),
    )?;
    if !metadata.build_directory.is_absolute() {
        return Err("Cargo build_directory must be absolute".into());
    }
    let mut directories = BTreeMap::new();
    for line in output.lines() {
        let value: serde_json::Value =
            serde_json::from_str(line).map_err(|error| error.to_string())?;
        if value["reason"] != "build-script-executed" {
            continue;
        }
        let package = value["package_id"]
            .as_str()
            .ok_or("missing generated package identity")?;
        if !packages.contains(package) {
            continue;
        }
        let out = PathBuf::from(value["out_dir"].as_str().ok_or("missing Cargo out_dir")?);
        let relative = crate::paths::relative_to(&metadata.build_directory, &out)?;
        let out = crate::paths::within(&metadata.build_directory, &relative)?;
        if directories
            .insert(package.to_owned(), out.clone())
            .is_some_and(|previous| previous != out)
        {
            return Err(format!(
                "ambiguous generated output directory for {package}"
            ));
        }
    }
    for package in packages {
        if !directories.contains_key(package) {
            return Err(format!("Cargo did not report build output for {package}"));
        }
    }
    Ok(directories)
}

fn resolve_reference(
    package_root: &Path,
    current: &Path,
    reference: &Reference,
    generated: Option<&Path>,
    declared: &[String],
) -> Result<PathBuf, String> {
    let path = match reference {
        Reference::Generated(name) => {
            if !declared.contains(name) {
                return Err(format!("undeclared generated Rust output {name}"));
            }
            crate::paths::within(
                generated.ok_or("missing Cargo build output")?,
                Path::new(name),
            )?
        }
        Reference::Source(name) => {
            let name = Path::new(name);
            let generated_file = generated.is_some_and(|directory| current.starts_with(directory));
            let candidate = if name.is_absolute() && generated_file {
                name.to_owned()
            } else if !name.is_absolute() {
                current.parent().ok_or("missing source parent")?.join(name)
            } else {
                return Err(
                    "absolute source path is only supported in inventoried generated code".into(),
                );
            };
            let relative = crate::paths::relative_to(package_root, &candidate)?;
            crate::paths::within(package_root, &relative)?
        }
    };
    if path.extension().is_none_or(|extension| extension != "rs")
        || !fs::metadata(&path)
            .map_err(|error| error.to_string())?
            .is_file()
    {
        return Err(format!(
            "source reference is not a regular .rs file: {}",
            path.display()
        ));
    }
    Ok(path)
}

struct SourceContext<'a> {
    runtime: Option<(&'a Package, &'a Catalog, &'a Path)>,
    package_root: &'a Path,
    generated: Option<&'a Path>,
    declared: &'a [String],
    targets: &'a [crate::policy::Target],
}

fn plain_modules(items: &[Item], directory: &Path, paths: &mut Vec<PathBuf>) {
    for item in items {
        if let Item::Mod(module) = item {
            let name = module.ident.to_string();
            let name = name.strip_prefix("r#").unwrap_or(&name);
            let directory = directory.join(name);
            if let Some((_, items)) = &module.content {
                plain_modules(items, &directory, paths);
            } else if !module.attrs.iter().any(|attr| attr.path().is_ident("path")) {
                paths.push(directory);
            }
        }
    }
}

fn custom_modules(
    file: &syn::File,
    path: &Path,
    context: &SourceContext<'_>,
) -> Result<Vec<PathBuf>, String> {
    let relative = crate::paths::relative_to(context.package_root, path);
    if relative.as_ref().is_ok_and(|path| {
        ["src", "tests", "examples", "benches"]
            .iter()
            .any(|directory| path.starts_with(directory))
    }) {
        return Ok(Vec::new());
    }
    let parent = path.parent().ok_or("missing module parent")?;
    let directory = if context.targets.iter().any(|target| {
        let target = crate::paths::relative_to(context.package_root, &target.src_path);
        target.is_ok() && target == relative
    }) || path.file_name().is_some_and(|name| name == "mod.rs")
    {
        parent.to_owned()
    } else {
        parent.join(path.file_stem().ok_or("missing module name")?)
    };
    let mut modules = Vec::new();
    plain_modules(&file.items, &directory, &mut modules);
    let mut resolved = Vec::new();
    for module in modules {
        let mut candidates = Vec::new();
        for candidate in [module.with_extension("rs"), module.join("mod.rs")] {
            let relative = crate::paths::relative_to(context.package_root, &candidate)?;
            let candidate = crate::paths::within(context.package_root, &relative)?;
            match fs::symlink_metadata(&candidate) {
                Ok(meta) if meta.is_file() => candidates.push(candidate),
                Ok(_) => return Err(format!("invalid module file {}", candidate.display())),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => return Err(format!("{}: {error}", candidate.display())),
            }
        }
        if candidates.len() != 1 {
            return Err(format!(
                "unresolved or ambiguous module {}",
                module.display()
            ));
        }
        resolved.extend(candidates);
    }
    Ok(resolved)
}

fn scan(
    path: &Path,
    root: &Path,
    visited: &mut BTreeSet<(PathBuf, bool)>,
    findings: &mut Vec<String>,
    runtime_files: &mut Vec<(String, syn::File)>,
    context: &SourceContext<'_>,
) {
    let label = path.strip_prefix(root).unwrap_or(path).display();
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => {
            findings.push(format!("source-safety: {label}: {error}"));
            return;
        }
    };
    if crate::paths::is_indirection(&metadata) {
        findings.push(format!("source-safety: {label}: symlink"));
        return;
    }
    if metadata.is_dir() {
        match fs::read_dir(path) {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(entry) => scan(
                            &entry.path(),
                            root,
                            visited,
                            findings,
                            runtime_files,
                            context,
                        ),
                        Err(error) => findings.push(format!("source-safety: {label}: {error}")),
                    }
                }
            }
            Err(error) => findings.push(format!("source-safety: {label}: {error}")),
        }
    } else if path.extension().is_some_and(|extension| extension == "rs")
        && visited.insert((path.to_owned(), context.runtime.is_some()))
    {
        match fs::read_to_string(path)
            .map_err(|error| error.to_string())
            .and_then(|source| syn::parse_file(&source).map_err(|error| error.to_string()))
        {
            Ok(file) => {
                let (attributes, references) = inspect_file(&file);
                if let Some((_, _, package_root)) = context.runtime {
                    let relative = crate::paths::relative_to(package_root, path)
                        .unwrap_or_else(|_| path.to_owned())
                        .to_string_lossy()
                        .replace('\\', "/");
                    runtime_files.push((relative, file.clone()));
                }
                match custom_modules(&file, path, context) {
                    Ok(modules) => {
                        for module in modules {
                            scan(&module, root, visited, findings, runtime_files, context);
                        }
                    }
                    Err(error) => findings.push(format!("source-safety: {label}: {error}")),
                }
                for reference in references {
                    match resolve_reference(
                        context.package_root,
                        path,
                        &reference,
                        context.generated,
                        context.declared,
                    ) {
                        Ok(source) => {
                            scan(&source, root, visited, findings, runtime_files, context)
                        }
                        Err(error) => findings.push(format!("source-safety: {label}: {error}")),
                    }
                }
                for attribute in attributes {
                    if let Some((rule, message)) = attribute.split_once(": ") {
                        findings.push(format!("{rule}: {label}: {message}"));
                    } else {
                        findings.push(format!(
                            "source-safety: {label}: malformed source diagnostic: {attribute}"
                        ));
                    }
                }
            }
            Err(error) => findings.push(format!("source-safety: {label}: {error}")),
        }
    }
}

pub fn check(
    metadata: &Metadata,
    catalog: &Catalog,
) -> (Vec<String>, Vec<crate::ownership::Evidence>) {
    let mut findings = Vec::new();
    let mut evidence = Vec::new();
    let mut inventories = BTreeMap::new();
    let generated = match generated_directories(metadata, catalog) {
        Ok(directories) => directories,
        Err(error) => {
            return (
                vec![format!("source-safety: generated Cargo output: {error}")],
                evidence,
            );
        }
    };
    for package in metadata.members() {
        let mut visited = BTreeSet::new();
        let Some(root) = package.manifest_path.parent() else {
            findings.push(format!(
                "source-safety: {}: missing package root",
                package.name
            ));
            continue;
        };
        let relative = match crate::paths::relative_to(&metadata.workspace_root, root) {
            Ok(relative) => relative,
            Err(_) => {
                findings.push(format!(
                    "source-safety: {}: package escapes workspace",
                    root.display()
                ));
                continue;
            }
        };
        if let Err(error) = crate::paths::within(&metadata.workspace_root, &relative) {
            findings.push(format!("source-safety: {error}"));
            continue;
        }
        let mut runtime_files = Vec::new();
        let out = generated.get(&package.id).map(PathBuf::as_path);
        let declared = catalog.generated_sources(package);
        for directory in [
            "src",
            "tests",
            "examples",
            "benches",
            "database/migrations",
            "database/factories",
            "database/seeders",
        ] {
            let path = root.join(directory);
            match fs::symlink_metadata(&path) {
                Ok(_) => {
                    let runtime = (directory == "src" && catalog.runtime_governed(package))
                        .then_some((package, catalog, root));
                    scan(
                        &path,
                        &metadata.workspace_root,
                        &mut visited,
                        &mut findings,
                        &mut runtime_files,
                        &SourceContext {
                            runtime,
                            package_root: root,
                            generated: out,
                            declared,
                            targets: &package.targets,
                        },
                    );
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => findings.push(format!("source-safety: {}: {error}", path.display())),
            }
        }
        for target in &package.targets {
            let relative = match crate::paths::relative_to(root, &target.src_path) {
                Ok(relative) => relative,
                Err(_) => {
                    findings.push(format!(
                        "source-safety: {}: target escapes package",
                        target.src_path.display()
                    ));
                    continue;
                }
            };
            if let Err(error) = crate::paths::within(root, &relative) {
                findings.push(format!("source-safety: {error}"));
                continue;
            }
            scan(
                &target.src_path,
                &metadata.workspace_root,
                &mut visited,
                &mut findings,
                &mut runtime_files,
                &SourceContext {
                    runtime: (catalog.runtime_governed(package)
                        && !target
                            .kind
                            .iter()
                            .any(|kind| matches!(kind.as_str(), "test" | "example" | "bench")))
                    .then_some((package, catalog, root)),
                    package_root: root,
                    generated: out,
                    declared,
                    targets: &package.targets,
                },
            );
        }
        for name in declared {
            if let Some(directory) = out {
                match resolve_reference(
                    root,
                    &root.join("src/lib.rs"),
                    &Reference::Generated(name.clone()),
                    Some(directory),
                    declared,
                ) {
                    Ok(path) => scan(
                        &path,
                        &metadata.workspace_root,
                        &mut visited,
                        &mut findings,
                        &mut runtime_files,
                        &SourceContext {
                            runtime: catalog
                                .runtime_governed(package)
                                .then_some((package, catalog, root)),
                            package_root: root,
                            generated: out,
                            declared,
                            targets: &package.targets,
                        },
                    ),
                    Err(error) => {
                        findings.push(format!("source-safety: {}: {error}", package.name))
                    }
                }
            }
        }
        if catalog.runtime_governed(package) {
            inventories.insert(package.id.clone(), runtime_files);
        }
    }
    let workspace_modules = inventories
        .iter()
        .map(|(id, files)| (id.clone(), crate::scope::boundary_modules(files)))
        .collect();
    let workspace_models = metadata
        .members()
        .filter_map(|package| {
            inventories.get(&package.id).map(|files| {
                (
                    package.id.clone(),
                    crate::ownership::models(files, &metadata.native_aliases(package)),
                )
            })
        })
        .collect();
    for package in metadata.members() {
        if let Some(files) = inventories.get(&package.id) {
            evidence.extend(crate::ownership::check(
                metadata,
                package,
                catalog,
                files,
                &workspace_modules,
                &workspace_models,
            ));
        }
    }
    (findings, evidence)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_nested_conditional_suppression_and_ignored_tests() {
        let result =
            inspect_text("#![cfg_attr(unix, allow(dead_code))]\n#[ignore] #[test] fn example() {}")
                .unwrap();
        assert_eq!(
            result,
            BTreeSet::from([
                "no-suppression: allow".to_owned(),
                "no-suppression: ignore".to_owned()
            ])
        );
    }

    #[test]
    fn test_support_is_not_exempt_from_source_safety() {
        let result = inspect_text(
            "#[cfg(test)] mod support { #[allow(dead_code)] fn helper() {} #[ignore] #[test] fn case() {} }",
        )
        .unwrap();
        assert_eq!(
            result,
            BTreeSet::from([
                "no-suppression: allow".into(),
                "no-suppression: ignore".into(),
            ])
        );
    }

    #[test]
    fn rejects_recursively_nested_conditional_suppressions() {
        let result =
            inspect_text("#![cfg_attr(unix, cfg_attr(test, expect(dead_code), ignore))]").unwrap();
        assert_eq!(
            result,
            BTreeSet::from([
                "no-suppression: expect".into(),
                "no-suppression: ignore".into()
            ])
        );
    }

    #[test]
    fn accepts_forbid_and_attributes_in_strings() {
        assert!(
            inspect_text("#![forbid(unsafe_code)]\nconst TEXT: &str = \"#[ignore]\";")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn rejects_custom_paths_and_includes_without_rejecting_embedded_docs() {
        let findings = inspect_text(r#"#[cfg_attr(unix, path = "outside.rs")] mod other; include!(dynamic_path()); const DOCS: &str = include_str!("README.md");"#).unwrap();
        assert_eq!(
            findings,
            BTreeSet::from([
                "source-safety: custom module path".to_owned(),
                "source-safety: unexpanded include!".to_owned()
            ])
        );
    }

    #[test]
    fn direct_source_references_and_declared_out_dir_are_discovered() {
        let file = syn::parse_file(r#"#[path = "other.rs"] mod other; include!(concat!(env!("OUT_DIR"), "/generated.rs"));"#).unwrap();
        let (findings, references) = inspect_file(&file);
        assert!(findings.is_empty());
        assert_eq!(
            references,
            vec![
                Reference::Source("other.rs".into()),
                Reference::Generated("generated.rs".into())
            ]
        );
        assert!(
            resolve_reference(
                Path::new("/package"),
                Path::new("/package/src/lib.rs"),
                &Reference::Source("../../outside.rs".into()),
                None,
                &[]
            )
            .is_err()
        );
        assert!(
            resolve_reference(
                Path::new("/package"),
                Path::new("/package/src/lib.rs"),
                &Reference::Generated("undeclared.rs".into()),
                Some(Path::new("/out")),
                &[]
            )
            .is_err()
        );
    }

    #[test]
    fn custom_target_modules_are_scanned_recursively() {
        let root = std::env::temp_dir().join(format!("dune-custom-modules-{}", std::process::id()));
        fs::create_dir_all(root.join("custom/nested")).unwrap();
        fs::write(
            root.join("custom/lib.rs"),
            "mod child; mod nested { mod leaf; }",
        )
        .unwrap();
        fs::write(root.join("custom/child.rs"), "pub fn good() {}").unwrap();
        fs::write(
            root.join("custom/nested/leaf.rs"),
            "#[allow(dead_code)] fn bad() {}",
        )
        .unwrap();
        let target = crate::policy::Target {
            name: "custom".into(),
            test: false,
            doctest: false,
            kind: vec!["lib".into()],
            src_path: root.join("custom/lib.rs"),
        };
        let context = SourceContext {
            runtime: None,
            package_root: &root,
            generated: None,
            declared: &[],
            targets: &[target],
        };
        let mut findings = Vec::new();
        scan(
            &root.join("custom/lib.rs"),
            &root,
            &mut BTreeSet::new(),
            &mut findings,
            &mut Vec::new(),
            &context,
        );
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(findings[0].contains("no-suppression"));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn fails_on_unparseable_source() {
        assert!(inspect_text("fn broken(").is_err());
    }
}
