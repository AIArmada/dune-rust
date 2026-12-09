use crate::policy::{Catalog, Metadata, Package};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
use syn::{Attribute, Macro, Meta, Token, punctuated::Punctuated, visit::Visit};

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

fn inspect_file(file: &syn::File) -> BTreeSet<String> {
    let mut visitor = Suppressions::default();
    visitor.visit_file(file);
    visitor.findings
}

#[cfg(test)]
fn inspect_text(source: &str) -> Result<BTreeSet<String>, String> {
    syn::parse_file(source)
        .map(|file| inspect_file(&file))
        .map_err(|error| error.to_string())
}

fn scan(
    path: &Path,
    root: &Path,
    visited: &mut BTreeSet<PathBuf>,
    findings: &mut Vec<String>,
    runtime: Option<(&Package, &Catalog, &Path)>,
    runtime_files: &mut Vec<(String, syn::File)>,
) {
    let label = path.strip_prefix(root).unwrap_or(path).display();
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => {
            findings.push(format!("source-safety: {label}: {error}"));
            return;
        }
    };
    if metadata.file_type().is_symlink() {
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
                            runtime,
                            runtime_files,
                        ),
                        Err(error) => findings.push(format!("source-safety: {label}: {error}")),
                    }
                }
            }
            Err(error) => findings.push(format!("source-safety: {label}: {error}")),
        }
    } else if path.extension().is_some_and(|extension| extension == "rs")
        && visited.insert(path.to_owned())
    {
        match fs::read_to_string(path)
            .map_err(|error| error.to_string())
            .and_then(|source| syn::parse_file(&source).map_err(|error| error.to_string()))
        {
            Ok(file) => {
                let mut attributes = inspect_file(&file);
                if let Some((package, catalog, package_root)) = runtime {
                    let relative = path
                        .strip_prefix(package_root)
                        .unwrap_or(path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    runtime_files.push((relative, file.clone()));
                    if catalog.is_api(package) {
                        attributes.extend(crate::api::signatures(&file));
                    }
                }
                for attribute in attributes {
                    if let Some((rule, message)) = attribute.split_once(": ") {
                        findings.push(format!("{rule}: {label}: {message}"));
                    }
                }
            }
            Err(error) => findings.push(format!("source-safety: {label}: {error}")),
        }
    }
}

pub fn check(metadata: &Metadata, catalog: &Catalog) -> Vec<String> {
    let mut findings = Vec::new();
    let mut visited = BTreeSet::new();
    for package in metadata.members() {
        let Some(root) = package.manifest_path.parent() else {
            findings.push(format!(
                "source-safety: {}: missing package root",
                package.name
            ));
            continue;
        };
        let relative = match root.strip_prefix(&metadata.workspace_root) {
            Ok(relative) => relative,
            Err(_) => {
                findings.push(format!(
                    "source-safety: {}: package escapes workspace",
                    root.display()
                ));
                continue;
            }
        };
        if let Err(error) = crate::paths::within(&metadata.workspace_root, relative) {
            findings.push(format!("source-safety: {error}"));
            continue;
        }
        let mut runtime_files = Vec::new();
        for directory in ["src", "tests", "examples", "benches"] {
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
                        runtime,
                        &mut runtime_files,
                    );
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => findings.push(format!("source-safety: {}: {error}", path.display())),
            }
        }
        for target in &package.targets {
            let relative = match target.src_path.strip_prefix(root) {
                Ok(relative) => relative,
                Err(_) => {
                    findings.push(format!(
                        "source-safety: {}: target escapes package",
                        target.src_path.display()
                    ));
                    continue;
                }
            };
            if let Err(error) = crate::paths::within(root, relative) {
                findings.push(format!("source-safety: {error}"));
                continue;
            }
            scan(
                &target.src_path,
                &metadata.workspace_root,
                &mut visited,
                &mut findings,
                (catalog.runtime_governed(package)
                    && !target
                        .kind
                        .iter()
                        .any(|kind| matches!(kind.as_str(), "test" | "example" | "bench")))
                .then_some((package, catalog, root)),
                &mut runtime_files,
            );
        }
        if catalog.runtime_governed(package) {
            findings.extend(crate::migrations::check(root, package, catalog));
        }
        let (models, model_findings) = crate::orm::Models::build(&runtime_files, |resource| {
            catalog.owns_resource(package, resource)
        });
        findings.extend(
            model_findings
                .into_iter()
                .map(|finding| format!("model-owner: {}: {finding}", package.name)),
        );
        for (relative, file) in runtime_files {
            for finding in crate::durable::check(&file, &relative, package, catalog, &models) {
                if let Some((rule, message)) = finding.split_once(": ") {
                    findings.push(format!("{rule}: {}:{relative}: {message}", package.name));
                }
            }
        }
    }
    findings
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
    fn accepts_forbid_and_attributes_in_strings() {
        assert!(
            inspect_text("#![forbid(unsafe_code)]\nconst TEXT: &str = \"#[ignore]\";")
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn rejects_custom_paths_and_includes_without_rejecting_embedded_docs() {
        let findings = inspect_text(r#"#[cfg_attr(unix, path = "outside.rs")] mod other; include!("generated.rs"); const DOCS: &str = include_str!("README.md");"#).unwrap();
        assert_eq!(
            findings,
            BTreeSet::from([
                "source-safety: custom module path".to_owned(),
                "source-safety: unexpanded include!".to_owned()
            ])
        );
    }

    #[test]
    fn fails_on_unparseable_source() {
        assert!(inspect_text("fn broken(").is_err());
    }
}
