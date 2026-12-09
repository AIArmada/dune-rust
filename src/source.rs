use crate::policy::Metadata;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};
use syn::{Attribute, Meta, Token, punctuated::Punctuated, visit::Visit};

#[derive(Default)]
struct Suppressions {
    findings: BTreeSet<String>,
}

impl Suppressions {
    fn inspect(&mut self, meta: &Meta) {
        let path = meta.path();
        if path.is_ident("allow") || path.is_ident("expect") || path.is_ident("ignore") {
            self.findings.insert(path.segments[0].ident.to_string());
        }
        if path.is_ident("cfg_attr") {
            if let Meta::List(list) = meta {
                match list.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated) {
                    Ok(items) => {
                        for item in items.iter().skip(1) {
                            self.inspect(item);
                        }
                    }
                    Err(_) => {
                        self.findings.insert("unresolved cfg_attr".to_owned());
                    }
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
}

fn inspect_text(source: &str) -> Result<BTreeSet<String>, String> {
    let file = syn::parse_file(source).map_err(|error| error.to_string())?;
    let mut visitor = Suppressions::default();
    visitor.visit_file(&file);
    Ok(visitor.findings)
}

fn scan(path: &Path, root: &Path, visited: &mut BTreeSet<PathBuf>, findings: &mut Vec<String>) {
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
                        Ok(entry) => scan(&entry.path(), root, visited, findings),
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
            .and_then(|source| inspect_text(&source))
        {
            Ok(attributes) => {
                for attribute in attributes {
                    findings.push(format!("no-suppression: {label}: {attribute}"));
                }
            }
            Err(error) => findings.push(format!("source-safety: {label}: {error}")),
        }
    }
}

pub fn check(metadata: &Metadata) -> Vec<String> {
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
        for directory in ["src", "tests", "examples", "benches"] {
            let path = root.join(directory);
            match fs::symlink_metadata(&path) {
                Ok(_) => scan(&path, &metadata.workspace_root, &mut visited, &mut findings),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(error) => findings.push(format!("source-safety: {}: {error}", path.display())),
            }
        }
        for target in &package.targets {
            if !target.src_path.starts_with(root) {
                findings.push(format!(
                    "source-safety: {}: target escapes package",
                    target.src_path.display()
                ));
                continue;
            }
            scan(
                &target.src_path,
                &metadata.workspace_root,
                &mut visited,
                &mut findings,
            );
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
            BTreeSet::from(["allow".to_owned(), "ignore".to_owned()])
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
    fn fails_on_unparseable_source() {
        assert!(inspect_text("fn broken(").is_err());
    }
}
