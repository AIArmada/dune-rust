#![forbid(unsafe_code)]

mod policy;
mod source;

use policy::{Catalog, Metadata};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
};

const RULES: &str = "manifest: explicit workspace roles and feature identities\nresource-owner: unique declared durable resource owner\nlayer-direction: permitted workspace dependency edges\ndevelopment-only: no governance tooling on production dependency paths\nno-suppression: no allow, expect or ignore attributes in scanned source\nsource-safety: readable, parseable, non-symlinked source";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<(), String> {
    let mut args = env::args().skip(1).peekable();
    if args.peek().is_some_and(|arg| arg == "dune") {
        args.next();
    }
    let command = args.next().unwrap_or_else(|| "help".to_owned());
    let mut manifest = PathBuf::from("Cargo.toml");
    let mut resource = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--manifest-path" => {
                manifest = PathBuf::from(args.next().ok_or("missing manifest path")?);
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
                "cargo dune <check|inventory [resource]|rules|ci> [--manifest-path Cargo.toml]"
            );
            return Ok(());
        }
        "rules" => {
            println!("{}", RULES.trim());
            return Ok(());
        }
        "check" | "inventory" | "ci" => {}
        _ => return Err(format!("unknown command: {command}")),
    }
    let manifest = fs::canonicalize(&manifest).map_err(|error| format!("manifest: {error}"))?;
    let metadata = Metadata::load(&manifest)?;
    let (catalog, mut findings) = Catalog::build(&metadata);
    findings.extend(catalog.edges(&metadata));
    if command != "inventory" {
        findings.extend(source::check(&metadata));
    }
    findings.sort();
    findings.dedup();
    if !findings.is_empty() {
        return Err(findings.join("\n"));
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
    } else {
        println!("Dune architecture checks passed.");
    }
    if command == "ci" {
        ci(&metadata.workspace_root, &metadata)?;
    }
    Ok(())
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
        &["test", "--workspace", "--all-features", "--all-targets"],
    )?;
    if metadata.members().any(|package| {
        package.targets.iter().any(|target| {
            target
                .kind
                .iter()
                .any(|kind| matches!(kind.as_str(), "lib" | "rlib" | "proc-macro"))
        })
    }) {
        cargo(root, &["test", "--workspace", "--all-features", "--doc"])?;
    }
    Ok(())
}
