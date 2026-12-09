#![forbid(unsafe_code)]

mod adoption;
mod durable;
mod modules;
mod paths;
mod policy;
mod provider;
mod source;
mod sql;

pub use provider::service_provider;

use policy::{Catalog, Metadata};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

const RULES: &str = include_str!("../resources/rules.json");

fn rules() -> Result<serde_json::Value, String> {
    serde_json::from_str(RULES).map_err(|error| error.to_string())
}

fn diagnostics_json(findings: &[String]) -> Result<String, String> {
    let diagnostics: Vec<_> = findings
        .iter()
        .map(|finding| {
            let (rule, message) = finding.split_once(": ").unwrap_or(("unknown", finding));
            serde_json::json!({"rule": rule, "message": message})
        })
        .collect();
    serde_json::to_string_pretty(&serde_json::json!({"schema": 1, "diagnostics": diagnostics}))
        .map_err(|error| error.to_string())
}

/// Run the development CLI using arguments after the executable name.
pub fn run(arguments: impl Iterator<Item = String>) -> Result<(), String> {
    let mut args = arguments.peekable();
    if args.peek().is_some_and(|arg| arg == "dune") {
        args.next();
    }
    let command = args.next().unwrap_or_else(|| "help".to_owned());
    let mut manifest = PathBuf::from("Cargo.toml");
    let mut resource = None;
    let mut dry_run = false;
    let mut json = false;
    let mut scaffold_role = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" if command == "check" => json = true,
            "--dry-run" if matches!(command.as_str(), "install" | "sync") => dry_run = true,
            "--manifest-path" => {
                manifest = PathBuf::from(args.next().ok_or("missing manifest path")?);
            }
            _ if command == "scaffold" && scaffold_role.is_none() && !arg.starts_with('-') => {
                scaffold_role = Some(arg);
            }
            _ if command == "inventory" && resource.is_none() && !arg.starts_with('-') => {
                resource = Some(arg);
            }
            _ => return Err(format!("unexpected argument: {arg}")),
        }
    }
    match command.as_str() {
        "help" | "--help" | "-h" => {
            println!(
                "cargo dune <check|inventory [resource]|rules|coverage|ci|install|sync|doctor|scaffold> [--manifest-path Cargo.toml]"
            );
            return Ok(());
        }
        "rules" => {
            let catalog = rules()?;
            for rule in catalog["rules"].as_array().ok_or("invalid rule registry")? {
                println!(
                    "{}: {}",
                    rule["id"].as_str().ok_or("missing rule id")?,
                    rule["summary"].as_str().ok_or("missing summary")?
                );
            }
            return Ok(());
        }
        "coverage" => {
            println!(
                "{}",
                serde_json::to_string_pretty(&rules()?).map_err(|error| error.to_string())?
            );
            return Ok(());
        }
        "install" | "sync" | "doctor" => {
            let manifest =
                fs::canonicalize(&manifest).map_err(|error| format!("manifest: {error}"))?;
            let metadata = Metadata::load(&manifest)?;
            return adoption::manage(&metadata.workspace_root, &command, dry_run);
        }
        "scaffold" => {
            print!(
                "{}",
                adoption::scaffold(scaffold_role.as_deref().unwrap_or("application"))?
            );
            return Ok(());
        }
        "check" | "inventory" | "ci" => {}
        _ => return Err(format!("unknown command: {command}")),
    }
    let (metadata, catalog, findings) = inspect(&manifest, command != "inventory")?;
    if json {
        println!("{}", diagnostics_json(&findings)?);
    }
    if !findings.is_empty() {
        return Err(if json {
            "Dune architecture checks failed.".to_owned()
        } else {
            findings.join("\n")
        });
    }
    if command == "inventory" {
        let rows = catalog.inventory(resource.as_deref());
        if resource.is_some() && rows.is_empty() {
            return Err("unknown resource".to_owned());
        }
        println!(
            "{}",
            serde_json::to_string_pretty(&rows).map_err(|error| error.to_string())?
        );
    } else if !json {
        println!("Dune architecture checks passed.");
    }
    if command == "ci" {
        ci(&metadata.workspace_root, &metadata)?;
    }
    Ok(())
}

/// Check a Laravel Rust project without booting its application.
pub fn check(manifest: &Path) -> Result<(), String> {
    let (_, _, findings) = inspect(manifest, true)?;
    if findings.is_empty() {
        Ok(())
    } else {
        Err(findings.join("\n"))
    }
}

fn inspect(manifest: &Path, scan_source: bool) -> Result<(Metadata, Catalog, Vec<String>), String> {
    let manifest = fs::canonicalize(manifest).map_err(|error| format!("manifest: {error}"))?;
    let metadata = Metadata::load(&manifest)?;
    let (catalog, mut findings) = Catalog::build(&metadata);
    findings.extend(catalog.edges(&metadata));
    if scan_source {
        findings.extend(source::check(&metadata, &catalog));
        findings.extend(modules::check(&metadata, &catalog));
    }
    findings.sort();
    findings.dedup();
    Ok((metadata, catalog, findings))
}

fn cargo(root: &Path, args: &[&str]) -> Result<(), String> {
    let status = Command::new("cargo")
        .args(args)
        .current_dir(root)
        .status()
        .map_err(|error| format!("cargo: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("cargo {} failed: {status}", args.join(" ")))
    }
}

fn ci(root: &Path, metadata: &Metadata) -> Result<(), String> {
    cargo(root, &["fmt", "--all", "--", "--check"])?;
    cargo(
        root,
        &[
            "clippy",
            "--locked",
            "--workspace",
            "--all-targets",
            "--all-features",
            "--",
            "-D",
            "warnings",
        ],
    )?;
    cargo(
        root,
        &[
            "test",
            "--locked",
            "--workspace",
            "--all-features",
            "--all-targets",
        ],
    )?;
    if metadata.members().any(|package| {
        package.targets.iter().any(|target| {
            target
                .kind
                .iter()
                .any(|kind| matches!(kind.as_str(), "lib" | "rlib" | "proc-macro"))
        })
    }) {
        cargo(
            root,
            &["test", "--locked", "--workspace", "--all-features", "--doc"],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_has_unique_ids_and_explicit_proof_boundaries() {
        let registry = rules().unwrap();
        let rules = registry["rules"].as_array().unwrap();
        let ids: std::collections::BTreeSet<_> = rules
            .iter()
            .map(|rule| rule["id"].as_str().unwrap())
            .collect();
        assert_eq!(ids.len(), rules.len());
        assert!(rules.iter().all(|rule| {
            rule["proof"]
                .as_str()
                .is_some_and(|value| !value.is_empty())
                && rule["limits"]
                    .as_str()
                    .is_some_and(|value| !value.is_empty())
        }));
        let output: serde_json::Value =
            serde_json::from_str(&diagnostics_json(&["manifest: invalid".into()]).unwrap())
                .unwrap();
        assert_eq!(output["diagnostics"][0]["rule"], "manifest");
    }
}
