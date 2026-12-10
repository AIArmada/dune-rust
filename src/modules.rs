use crate::policy::{Catalog, Metadata};
use std::{collections::BTreeSet, fs, path::Path};

pub fn check(metadata: &Metadata, catalog: &Catalog) -> Vec<String> {
    let mut findings = Vec::new();
    for package in metadata.members() {
        let Some(features) = catalog.local_features(package) else {
            continue;
        };
        let Some(root) = package.manifest_path.parent() else {
            continue;
        };
        let directory = match crate::paths::within(root, Path::new("src/features")) {
            Ok(path) => path,
            Err(error) => {
                findings.push(format!("source-safety: {}: {error}", package.name));
                continue;
            }
        };
        let mut actual = BTreeSet::new();
        match fs::read_dir(&directory) {
            Ok(entries) => {
                for entry in entries {
                    match entry {
                        Ok(entry) if entry.file_type().is_ok_and(|kind| kind.is_dir()) => {
                            if let Some(name) = entry.file_name().to_str() {
                                actual.insert(name.to_owned());
                            }
                        }
                        Ok(_) => {}
                        Err(error) => {
                            findings.push(format!("source-safety: {}: {error}", package.name))
                        }
                    }
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => findings.push(format!("source-safety: {}: {error}", package.name)),
        }
        let declared: BTreeSet<_> = features.into_iter().map(str::to_owned).collect();
        for name in declared.difference(&actual) {
            findings.push(format!("module-boundary: {}:src/features/{name}/mod.rs: declared feature directory missing",package.name));
        }
        for name in actual.difference(&declared) {
            findings.push(format!("module-boundary: {}:src/features/{name}/mod.rs: feature directory has no declaration",package.name));
        }
    }
    findings
}
