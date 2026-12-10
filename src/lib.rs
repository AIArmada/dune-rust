#![forbid(unsafe_code)]

mod adoption;
mod diagnostics;
mod evaluation;
mod evidence;
mod modules;
mod ownership;
mod paths;
mod policy;
mod scope;
mod source;
mod sql;
mod syntax;
mod test_inventory;
mod verification;

use policy::{Catalog, Metadata};
use std::{
    fs,
    path::{Path, PathBuf},
};

const RULES: &str = include_str!("../resources/rules.json");

fn rules() -> Result<serde_json::Value, String> {
    serde_json::from_str(RULES).map_err(|error| error.to_string())
}

/// Run the development CLI and preserve the structured diagnostic exit contract.
pub fn run_cli(arguments: impl Iterator<Item = String>) -> u8 {
    let mut arguments = arguments.peekable();
    if arguments.peek().is_some_and(|arg| arg == "dune") {
        arguments.next();
    }
    if arguments.peek().is_some_and(|arg| {
        matches!(
            arg.as_str(),
            "diagnose" | "explain" | "check" | "architecture"
        )
    }) {
        return diagnostics::run(arguments);
    }
    match run(arguments) {
        Ok(()) => 0,
        Err(message) => {
            eprintln!("{message}");
            1
        }
    }
}

/// Run the development CLI using arguments after the executable name.
pub fn run(arguments: impl Iterator<Item = String>) -> Result<(), String> {
    let mut args = arguments.peekable();
    if args.peek().is_some_and(|arg| arg == "dune") {
        args.next();
    }
    let command = args.next().unwrap_or_else(|| "help".to_owned());
    if matches!(
        command.as_str(),
        "diagnose" | "explain" | "check" | "architecture"
    ) {
        return match diagnostics::run(std::iter::once(command).chain(args)) {
            0 => Ok(()),
            status => Err(format!("diagnostic command exited with status {status}")),
        };
    }
    let mut manifest = PathBuf::from("Cargo.toml");
    let mut resource = None;
    let mut dry_run = false;
    let mut scaffold_role = None;
    let mut scaffold_feature = None;
    let mut positional = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--dry-run" if matches!(command.as_str(), "install" | "sync" | "verify:run") => {
                dry_run = true
            }
            "--manifest-path" => {
                manifest = PathBuf::from(args.next().ok_or("missing manifest path")?);
            }
            _ if matches!(
                command.as_str(),
                "verify:run"
                    | "routes:snapshot"
                    | "routes:compare"
                    | "commands:snapshot"
                    | "commands:compare"
                    | "tests:discover"
                    | "tests:shard"
                    | "tests:reconcile"
                    | "benchmark"
                    | "eval:run"
            ) && !arg.starts_with('-') =>
            {
                positional.push(arg);
            }
            _ if command == "scaffold" && scaffold_role.is_none() && !arg.starts_with('-') => {
                scaffold_role = Some(arg);
            }
            _ if command == "scaffold" && scaffold_feature.is_none() && !arg.starts_with('-') => {
                scaffold_feature = Some(arg);
            }
            _ if matches!(command.as_str(), "inventory" | "feature:context")
                && resource.is_none()
                && !arg.starts_with('-') =>
            {
                resource = Some(arg);
            }
            _ => return Err(format!("unexpected argument: {arg}")),
        }
    }
    match command.as_str() {
        "help" | "--help" | "-h" => {
            println!(
                "cargo dune <architecture|check|diagnose|explain|inventory [resource]|feature:context <path>|rules|coverage|dependencies|ci|install|sync|doctor|scaffold [role] [feature]|verify:map|verify:run|routes:snapshot|routes:compare|commands:snapshot|commands:compare|tests|tests:discover|tests:shard|tests:reconcile|benchmark|eval:run> [--manifest-path Cargo.toml]"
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
                adoption::scaffold(
                    scaffold_role.as_deref().unwrap_or("application"),
                    scaffold_feature.as_deref(),
                )?
            );
            return Ok(());
        }
        "verify:map" | "verify:run" | "routes:snapshot" | "routes:compare"
        | "commands:snapshot" | "commands:compare" | "tests" | "tests:discover" | "tests:shard"
        | "tests:reconcile" => {
            let manifest =
                fs::canonicalize(&manifest).map_err(|error| format!("manifest: {error}"))?;
            let metadata = Metadata::load(&manifest)?;
            let root = &metadata.workspace_root;
            return match (command.as_str(), positional.as_slice()) {
                ("verify:map", []) => {
                    verification::maps(root, true).map_err(|error| error.to_string())
                }
                ("verify:run", [name]) => verification::journey(root, name, dry_run),
                ("routes:snapshot", [output]) => verification::snapshot(root, &manifest, output),
                ("routes:compare", [before, after]) => verification::compare(root, before, after),
                ("commands:snapshot", [output]) => {
                    verification::command_snapshot(root, &manifest, output)
                }
                ("commands:compare", [before, after]) => {
                    verification::command_compare(root, before, after)
                }
                ("tests", []) => test_inventory::run(&metadata),
                ("tests:discover", [output]) => test_inventory::discover(&metadata, output),
                ("tests:shard", [inventory, selector, output]) => {
                    test_inventory::shard(&metadata, inventory, selector, output)
                }
                ("tests:reconcile", [inventory, receipts @ ..]) if !receipts.is_empty() => {
                    test_inventory::reconcile(&metadata, inventory, receipts)
                }
                _ => Err(format!("invalid arguments for {command}")),
            };
        }
        "eval:run" => {
            let manifest =
                fs::canonicalize(&manifest).map_err(|error| format!("manifest: {error}"))?;
            let metadata = Metadata::load(&manifest)?;
            return match positional.as_slice() {
                [spec, output] => evaluation::run(&metadata.workspace_root, spec, output),
                _ => Err("eval:run requires specification and fresh output directory".into()),
            };
        }
        "benchmark" => {
            let runs = match positional.as_slice() {
                [] => 5,
                [runs] => runs.parse::<usize>().map_err(|error| error.to_string())?,
                _ => return Err("benchmark accepts one run count".into()),
            };
            if !(1..=100).contains(&runs) {
                return Err("benchmark run count must be between 1 and 100".into());
            }
            let mut samples = Vec::with_capacity(runs);
            let mut reference = None;
            for _ in 0..runs {
                let start = std::time::Instant::now();
                let absolute = fs::canonicalize(&manifest).map_err(|error| error.to_string())?;
                let metadata = Metadata::load(&absolute)?;
                let (catalog, mut findings) = Catalog::build(&metadata);
                let (structural, evidence) = architecture_findings(&metadata, &catalog);
                findings.extend(structural);
                findings.extend(
                    evidence
                        .into_iter()
                        .filter(|row| row.classification == "violation")
                        .map(|row| row.message),
                );
                let elapsed = start.elapsed().as_micros();
                if reference
                    .as_ref()
                    .is_some_and(|previous| previous != &findings)
                {
                    return Err("architecture diagnostics changed during benchmark".into());
                }
                let packages = metadata.members().count();
                samples.push(serde_json::json!({"elapsed_us": elapsed, "packages": packages, "findings": findings.len()}));
                reference = Some(findings);
            }
            println!("{}", serde_json::to_string_pretty(&serde_json::json!({
                "schema": 1,
                "scope": "full architecture check including Cargo metadata; first and repeated runs, not controlled cold-cache timings",
                "samples": samples
            })).map_err(|error| error.to_string())?);
            if reference.is_some_and(|findings| !findings.is_empty()) {
                return Err("benchmark measured a failing architecture check".into());
            }
            return Ok(());
        }
        "inventory" | "feature:context" | "dependencies" | "ci" => {}
        _ => return Err(format!("unknown command: {command}")),
    }
    let manifest = fs::canonicalize(&manifest).map_err(|error| format!("manifest: {error}"))?;
    let metadata = Metadata::load(&manifest)?;
    let (catalog, findings) = Catalog::build(&metadata);
    if !findings.is_empty() {
        return Err(findings.join("\n"));
    }
    match command.as_str() {
        "dependencies" => println!(
            "{}",
            serde_json::to_string_pretty(&catalog.dependency_boundaries(&metadata))
                .map_err(|error| error.to_string())?
        ),
        "inventory" => println!(
            "{}",
            serde_json::to_string_pretty(&catalog.inventory_report(&metadata, resource.as_deref()))
                .map_err(|error| error.to_string())?
        ),
        "feature:context" => println!(
            "{}",
            serde_json::to_string_pretty(
                &catalog.context(
                    &metadata,
                    resource
                        .as_deref()
                        .ok_or("feature:context requires an exact workspace-relative path")?
                )?
            )
            .map_err(|error| error.to_string())?
        ),
        "ci" => {
            if diagnostics::gate(&manifest, false) != 0 {
                return Err("Dune check failed".into());
            }
            test_inventory::run(&metadata)?;
        }
        _ => return Err(format!("unknown command: {command}")),
    }
    Ok(())
}

/// Check the Laravel Rust structural boundaries without treating unknown evidence as a violation.
pub fn check(manifest: &Path) -> Result<(), String> {
    if diagnostics::gate(manifest, true) == 0 {
        Ok(())
    } else {
        Err("Dune architecture checks failed".into())
    }
}

fn architecture_findings(
    metadata: &Metadata,
    catalog: &Catalog,
) -> (Vec<String>, Vec<ownership::Evidence>) {
    let mut findings = catalog.edges(metadata);
    let (source, evidence) = source::check(metadata, catalog);
    findings.extend(source);
    findings.extend(modules::check(metadata, catalog));
    findings.sort();
    findings.dedup();
    (findings, evidence)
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
            rule["fixtures"]
                .as_array()
                .is_some_and(|fixtures| !fixtures.is_empty())
        }));
        assert!(rules.iter().all(|rule| {
            rule["proof"]
                .as_str()
                .is_some_and(|value| !value.is_empty())
                && rule["limits"]
                    .as_str()
                    .is_some_and(|value| !value.is_empty())
        }));
    }
}
