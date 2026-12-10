use crate::policy::{Catalog, Metadata, Package};
use serde::Serialize;
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    process::{Command, Output},
};

#[derive(Default, Serialize)]
struct Filters {
    rule: Option<String>,
    feature: Option<String>,
    id: Option<String>,
}

struct Options {
    manifest: PathBuf,
    architecture_only: bool,
    filters: Filters,
}

fn parse(mut args: impl Iterator<Item = String>) -> Result<Options, String> {
    let explain = args.next().as_deref() == Some("explain");
    let mut options = Options {
        manifest: PathBuf::from("Cargo.toml"),
        architecture_only: false,
        filters: Filters::default(),
    };
    if explain {
        let id = args.next().ok_or("explain requires a diagnostic ID")?;
        if !id.strip_prefix("DUNE-").is_some_and(|hash| {
            hash.len() == 64
                && hash
                    .bytes()
                    .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        }) {
            return Err("invalid diagnostic ID".into());
        }
        options.filters.id = Some(id);
    }
    let mut json = false;
    let mut manifest = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" if !explain && !json => json = true,
            "--architecture-only" if !options.architecture_only => options.architecture_only = true,
            "--manifest-path" if !manifest => {
                let path = args
                    .next()
                    .filter(|path| !path.is_empty() && !path.starts_with('-'))
                    .ok_or("missing manifest path")?;
                options.manifest = PathBuf::from(path);
                manifest = true;
            }
            _ if !explain
                && options.filters.rule.is_none()
                && arg.starts_with("--rule=")
                && arg.len() > 7 =>
            {
                options.filters.rule = Some(arg[7..].to_owned());
            }
            _ if !explain
                && options.filters.feature.is_none()
                && arg.starts_with("--feature=")
                && arg.len() > 10 =>
            {
                options.filters.feature = Some(arg[10..].to_owned());
            }
            _ => return Err(format!("unexpected argument: {arg}")),
        }
    }
    Ok(options)
}

#[derive(Default)]
struct Report {
    findings: Vec<Value>,
    blockers: Vec<Value>,
    checks: Vec<&'static str>,
}

impl Report {
    fn block(&mut self, check: &str, message: impl Into<String>) {
        let remediation = match check {
            "catalog" => {
                "Repair the actual Cargo metadata, source mapping or ownership declarations; never infer an owner from an invalid catalog."
            }
            "doctor" => {
                "Review cargo dune sync --dry-run, reconcile managed files, then run cargo dune sync and doctor."
            }
            "feature-map" => {
                "Restore a readable, contained feature-map directory and regular Markdown files before retrying."
            }
            "clippy" => {
                "Resolve the analysis prerequisite or tool failure and rerun the unfiltered native analysis."
            }
            _ => "Resolve the source or tool failure before claiming architectural conformance.",
        };
        self.blockers.push(json!({
            "check": check, "message": message.into(), "remediation": remediation,
            "forbidden": "Do not weaken enforcement, exclude source, invent ownership or treat blocked checks as passed."
        }));
    }

    fn finish(mut self, options: &Options) -> (Value, u8) {
        self.findings.sort_by(|a, b| {
            let key = |value: &Value| {
                (
                    value["file"].as_str().unwrap_or_default().to_owned(),
                    value["line"].as_u64(),
                    value["rule"].as_str().unwrap_or_default().to_owned(),
                    value["id"].as_str().unwrap_or_default().to_owned(),
                )
            };
            key(a).cmp(&key(b))
        });
        self.findings.dedup_by(|a, b| a["id"] == b["id"]);
        let total = self.findings.len();
        self.findings.retain(|finding| {
            options
                .filters
                .rule
                .as_ref()
                .is_none_or(|rule| finding["rule"] == *rule)
                && options.filters.feature.as_ref().is_none_or(|feature| {
                    finding["feature"] == *feature
                        || finding["feature"]
                            .as_str()
                            .and_then(|name| name.rsplit_once("::"))
                            .is_some_and(|(_, name)| name == feature)
                })
                && options
                    .filters
                    .id
                    .as_ref()
                    .is_none_or(|id| finding["id"] == *id)
        });
        let selected = self.findings.len();
        let missing = options.filters.id.is_some() && selected == 0;
        let status = if !self.blockers.is_empty() {
            "blocked"
        } else if total == 0 {
            "clean"
        } else {
            "violations"
        };
        let exit = if !self.blockers.is_empty() || missing {
            2
        } else if total == 0 {
            0
        } else {
            1
        };
        let mut result = json!({
            "schema": 1, "scope": if options.architecture_only { "architecture-only" } else { "architecture-and-clippy" },
            "status": status, "checks": self.checks, "filters": options.filters,
            "total_findings": total, "selected_findings": selected, "blockers": self.blockers, "findings": self.findings,
        });
        if missing {
            result["explanation"] =
                json!("No current finding matches this diagnostic ID. Run diagnose again.");
        }
        (result, exit)
    }
}

fn normalized(root: &Path, path: &Path) -> String {
    crate::paths::relative_to(root, path)
        .unwrap_or_else(|_| path.to_owned())
        .to_string_lossy()
        .replace('\\', "/")
}

fn member_for_file<'a>(metadata: &'a Metadata, file: &Path) -> Option<&'a Package> {
    metadata
        .members()
        .filter(|package| {
            package
                .manifest_path
                .parent()
                .is_some_and(|root| crate::paths::relative_to(root, file).is_ok())
        })
        .max_by_key(|package| package.manifest_path.components().count())
}

fn architecture_location<'a>(
    metadata: &'a Metadata,
    message: &str,
) -> (Option<&'a Package>, Option<PathBuf>) {
    for package in metadata.members() {
        if message.starts_with(&format!("{} -> ", package.name))
            || message.starts_with(&format!("{} reaches ", package.name))
        {
            return (Some(package), Some(package.manifest_path.clone()));
        }
        let Some(rest) = message.strip_prefix(&format!("{}:", package.name)) else {
            continue;
        };
        let rest = rest.trim_start();
        if let Some((relative, _)) = rest.split_once(": ")
            && relative.ends_with(".rs")
        {
            let candidate = Path::new(relative);
            if candidate.is_absolute() {
                for root in [&metadata.build_directory, &metadata.workspace_root] {
                    if let Ok(relative) = crate::paths::relative_to(root, candidate)
                        && let Ok(file) = crate::paths::within(root, &relative)
                    {
                        return (Some(package), Some(file));
                    }
                }
            } else if let Some(root) = package.manifest_path.parent()
                && let Ok(file) = crate::paths::within(root, candidate)
            {
                return (Some(package), Some(file));
            }
        }
        if let Some((relative, _)) = rest.split_once("::")
            && relative.ends_with(".rs")
            && let Some(root) = package.manifest_path.parent()
            && let Ok(file) = crate::paths::within(root, Path::new(relative))
        {
            return (Some(package), Some(file));
        }
        return (Some(package), Some(package.manifest_path.clone()));
    }
    if let Some((relative, _)) = message.split_once(": ") {
        let path = PathBuf::from(relative);
        let file = if path.is_absolute() {
            path
        } else {
            metadata.workspace_root.join(path)
        };
        if crate::paths::relative_to(&metadata.workspace_root, &file).is_ok()
            && file
                .extension()
                .is_some_and(|ext| ext == "rs" || ext == "md" || ext == "toml")
        {
            return (member_for_file(metadata, &file), Some(file));
        }
    }
    (None, None)
}

fn resource_context(
    metadata: &Metadata,
    catalog: &Catalog,
    package: Option<&Package>,
    feature: Option<&str>,
    rule: &str,
    message: &str,
) -> Vec<Value> {
    if rule != "write-owner" {
        return Vec::new();
    }
    let Some((_, resource)) = message.rsplit_once(" for ") else {
        return Vec::new();
    };
    if !message
        .split(": ")
        .last()
        .is_some_and(|detail| detail.starts_with("unauthorized writer "))
        || !resource.split_once(':').is_some_and(|(kind, name)| {
            matches!(kind, "table" | "store" | "redis-key" | "redis-prefix")
                && crate::policy::valid_name(name)
        })
    {
        return Vec::new();
    }
    match catalog.inventory(Some(resource)).first() {
        Some(owner) => {
            let relationship = match (package, feature) {
                (None, _) => "unresolved",
                (Some(_), None) => "outside_feature",
                (Some(caller), Some(feature))
                    if caller.id == owner.package_id && feature == owner.feature =>
                {
                    "same_feature"
                }
                _ => "foreign_feature",
            };
            let manifest = metadata
                .members()
                .find(|package| package.id == owner.package_id)
                .map(|package| normalized(&metadata.workspace_root, &package.manifest_path));
            let mut identity = serde_json::to_value(owner).expect("ownership serializes");
            identity["manifest"] = json!(manifest);
            identity["qualified_feature"] = json!(format!("{}::{}", owner.package, owner.feature));
            vec![
                json!({"resource":resource, "status":"declared", "owner":identity, "relationship":relationship}),
            ]
        }
        None => vec![
            json!({"resource":resource, "status":"undeclared", "owner":null, "relationship":"unresolved"}),
        ],
    }
}

fn resolution(rule: &str, resources: &[Value]) -> &'static str {
    if !matches!(rule, "write-owner" | "redis-owner" | "model-owner") {
        "review_required"
    } else if resources.is_empty()
        || resources
            .iter()
            .any(|row| row["status"] != "declared" || row["relationship"] == "unresolved")
    {
        "ownership_proof_required"
    } else if resources
        .iter()
        .any(|row| row["relationship"] != "same_feature")
    {
        "delegate_via_public_api"
    } else {
        "use_declared_writer"
    }
}

struct Context<'a> {
    metadata: &'a Metadata,
    catalog: &'a Catalog,
    registry: &'a Value,
}

impl Context<'_> {
    fn finding(
        &self,
        engine: &str,
        rule: &str,
        message: &str,
        location: (Option<&Package>, Option<PathBuf>),
        line: Option<u64>,
    ) -> Value {
        let (package, path) = location;
        let feature = package
            .zip(path.as_deref())
            .and_then(|(package, path)| self.catalog.caller_feature(package, path));
        let qualified = package
            .zip(feature.as_ref())
            .map(|(package, feature)| format!("{}::{feature}", package.name));
        let manifest = package
            .map(|package| normalized(&self.metadata.workspace_root, &package.manifest_path));
        let file = path
            .as_deref()
            .map(|path| normalized(&self.metadata.workspace_root, path));
        let resources = resource_context(
            self.metadata,
            self.catalog,
            package,
            feature.as_deref(),
            rule,
            message,
        );
        let resolution = resolution(rule, &resources);
        let identity = json!([engine, rule, file, line, message]);
        let id = format!(
            "DUNE-{}",
            crate::evidence::digest(identity.to_string().as_bytes())
        );
        let policy = self.registry["rules"]
            .as_array()
            .and_then(|rules| rules.iter().find(|entry| entry["id"] == rule))
            .or_else(|| self.registry["native_diagnostics"].get(rule));
        let guidance = policy
            .map(|entry| &entry["diagnostics"])
            .unwrap_or(&Value::Null);
        let remediation = if resolution == "delegate_via_public_api" {
            "Delegate through the existing owning public API at a permitted entry/composition boundary. Shared/core layers depend on a permitted contract, not a feature implementation."
        } else if resolution == "ownership_proof_required" {
            "Stop and establish the actual durable target and its declared owner before editing."
        } else {
            policy.and_then(|entry| entry["remediation"].as_str()).unwrap_or("Inspect the original Laravel Rust diagnostic and preserve the actual type and behavior.")
        };
        json!({
            "id":id, "engine":engine, "rule":rule, "file":file, "line":line, "message":message,
            "principle":policy.and_then(|entry| entry["summary"].as_str()).unwrap_or("Resolve the original Laravel Rust analysis diagnostic."),
            "feature":qualified, "manifest":manifest, "resources":resources, "resolution":resolution,
            "risk":guidance["risk"].as_str().unwrap_or("semantic"), "remediation":remediation,
            "correct_example":guidance["correct_example"], "incorrect_example":guidance["incorrect_example"],
            "forbidden":guidance["forbidden"].as_str().unwrap_or("Do not suppress diagnostics, change analysis scope or weaken tests."),
            "auto_fixable":false,
            "preserve":["public contracts","resource ownership","authorization","transaction and connection semantics","runtime behavior","existing test coverage"],
            "verify":["rerun the reported check","run focused behavioral regression tests","run cargo dune doctor and cargo dune ci"],
        })
    }

    fn architecture(&self, messages: Vec<String>, report: &mut Report) {
        for message in messages {
            let Some((rule, detail)) = message.split_once(": ") else {
                report.block(
                    "architecture",
                    format!("unrecognized architecture diagnostic: {message}"),
                );
                continue;
            };
            if !self.registry["rules"]
                .as_array()
                .is_some_and(|rules| rules.iter().any(|entry| entry["id"] == rule))
            {
                report.block(
                    "architecture",
                    format!("unknown architecture diagnostic: {message}"),
                );
                continue;
            }
            if rule == "source-safety" && detail.starts_with("generated Cargo output:") {
                report.block("architecture", detail);
            }
            report.findings.push(self.finding(
                "architecture",
                rule,
                detail,
                architecture_location(self.metadata, detail),
                None,
            ));
        }
    }

    fn clippy(&self, output: &Output, report: &mut Report) {
        let mut finished = None;
        let mut malformed = false;
        let before = report.blockers.len();
        let mut errors = 0;
        let mut artifacts = BTreeSet::new();
        let stdout = match std::str::from_utf8(&output.stdout) {
            Ok(stdout) => stdout,
            Err(error) => {
                report.block("clippy", format!("invalid UTF-8 report: {error}"));
                report.block(
                    "clippy",
                    crate::evidence::process_detail("cargo clippy", output),
                );
                return;
            }
        };
        for line in stdout.lines().filter(|line| !line.trim().is_empty()) {
            let Ok(record) = serde_json::from_str::<Value>(line) else {
                malformed = true;
                continue;
            };
            if finished.is_some() {
                malformed = true;
                continue;
            }
            match record["reason"].as_str() {
                Some("build-finished") => {
                    finished = record["success"].as_bool();
                    malformed |= finished.is_none();
                }
                Some("compiler-artifact") => {
                    if let (Some(id), Some(name), Some(kinds), Some(files)) = (
                        record["package_id"].as_str(),
                        record["target"]["name"].as_str(),
                        record["target"]["kind"].as_array(),
                        record["filenames"].as_array(),
                    ) && !id.is_empty()
                        && !name.is_empty()
                        && !kinds.is_empty()
                        && kinds.iter().all(Value::is_string)
                        && files.iter().all(Value::is_string)
                    {
                        artifacts.insert(id.to_owned());
                    } else {
                        malformed = true;
                    }
                }
                Some("build-script-executed") => {
                    if record["package_id"].as_str().is_none_or(str::is_empty)
                        || record["out_dir"].as_str().is_none_or(str::is_empty)
                    {
                        malformed = true;
                    }
                }
                Some("compiler-message") => {
                    let (Some(id), Some(level), Some(message), Some(spans)) = (
                        record["package_id"].as_str(),
                        record["message"]["level"].as_str(),
                        record["message"]["message"].as_str(),
                        record["message"]["spans"].as_array(),
                    ) else {
                        malformed = true;
                        continue;
                    };
                    if id.is_empty()
                        || message.is_empty()
                        || !record["message"].as_object().is_some_and(|object| {
                            object.get("code").is_some_and(|code| {
                                code.is_null()
                                    || code["code"].as_str().is_some_and(|code| !code.is_empty())
                            })
                        })
                        || !spans.iter().all(|span| {
                            span["is_primary"].is_boolean()
                                && span["file_name"]
                                    .as_str()
                                    .is_some_and(|name| !name.is_empty())
                                && span["line_start"].as_u64().is_some_and(|line| line > 0)
                        })
                    {
                        malformed = true;
                        continue;
                    }
                    if !matches!(
                        level,
                        "error" | "warning" | "failure-note" | "note" | "help"
                    ) {
                        malformed = true;
                        continue;
                    }
                    if level == "warning" && self.metadata.members().any(|package| package.id == id)
                    {
                        report.block("clippy", format!("workspace warning was not denied by the mandatory analysis gate: {message}"));
                    }
                    if level != "error" {
                        continue;
                    }
                    errors += 1;
                    let Some(package) = self.metadata.members().find(|package| package.id == id)
                    else {
                        report.block("clippy", format!("dependency analysis failed: {message}"));
                        continue;
                    };
                    let Some(span) = spans.iter().find(|span| span["is_primary"] == true) else {
                        report.block(
                            "clippy",
                            format!("compiler error without a primary source location: {message}"),
                        );
                        continue;
                    };
                    let (Some(name), Some(line)) =
                        (span["file_name"].as_str(), span["line_start"].as_u64())
                    else {
                        malformed = true;
                        continue;
                    };
                    if line == 0 || name.is_empty() {
                        malformed = true;
                        continue;
                    }
                    let path = PathBuf::from(name);
                    let path = if path.is_absolute() {
                        path
                    } else {
                        self.metadata.workspace_root.join(path)
                    };
                    let location = Some(path);
                    let rule = record["message"]["code"]["code"]
                        .as_str()
                        .unwrap_or("rustc.unidentified");
                    report.findings.push(self.finding(
                        "clippy",
                        rule,
                        message,
                        (Some(package), location.clone()),
                        location.map(|_| line),
                    ));
                }
                _ => malformed = true,
            }
        }
        let expected = match (output.status.code(), finished, errors) {
            (Some(0), Some(true), 0) => self
                .metadata
                .members()
                .all(|package| artifacts.contains(&package.id)),
            (Some(101), Some(false), count) if count > 0 => true,
            _ => false,
        };
        if malformed || !expected {
            report.block(
                "clippy",
                "invalid, incomplete or inconsistent Cargo JSON analysis report",
            );
        }
        if report.blockers.len() != before {
            report.block(
                "clippy",
                crate::evidence::process_detail("cargo clippy", output),
            );
        } else {
            report.checks.push("clippy");
            if !output.stderr.is_empty() {
                eprint!("{}", String::from_utf8_lossy(&output.stderr));
            }
        }
    }
}

fn diagnose(options: &Options) -> Report {
    let mut report = Report::default();
    let manifest = match std::fs::canonicalize(&options.manifest) {
        Ok(path) => path,
        Err(error) => {
            report.block("catalog", format!("manifest: {error}"));
            return report;
        }
    };
    let metadata = match Metadata::load(&manifest) {
        Ok(metadata) => metadata,
        Err(error) => {
            report.block("catalog", error);
            return report;
        }
    };
    let (catalog, findings) = Catalog::build(&metadata);
    let valid_catalog = findings.is_empty();
    if valid_catalog {
        report.checks.push("catalog");
    } else {
        for finding in findings {
            report.block("catalog", finding);
        }
    }
    let registry = match crate::rules() {
        Ok(registry) => registry,
        Err(error) => {
            report.block("architecture", error);
            return report;
        }
    };
    let context = Context {
        metadata: &metadata,
        catalog: &catalog,
        registry: &registry,
    };
    if valid_catalog {
        let before = report.blockers.len();
        context.architecture(
            crate::architecture_findings(&metadata, &catalog),
            &mut report,
        );
        if report.blockers.len() == before {
            report.checks.push("architecture");
        }
    } else {
        report.block(
            "architecture",
            "A valid catalog is required for architecture analysis.",
        );
    }
    let map = metadata.workspace_root.join("verify/feature-map");
    if !matches!(std::fs::symlink_metadata(&map), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
        || crate::paths::within(&metadata.workspace_root, Path::new("verify/feature-map")).is_err()
    {
        match crate::verification::maps(&metadata.workspace_root, true) {
            Ok(()) => report.checks.push("feature-map"),
            Err(crate::verification::MapError::Content(errors)) => {
                context.architecture(
                    errors
                        .into_iter()
                        .map(|error| format!("feature-map: {error}"))
                        .collect(),
                    &mut report,
                );
                report.checks.push("feature-map");
            }
            Err(crate::verification::MapError::Structural(error)) => {
                report.block("feature-map", error);
            }
        }
    }
    if !options.architecture_only {
        let doctor = crate::adoption::manage(&metadata.workspace_root, "doctor", false);
        let trusted = doctor.is_ok();
        match doctor {
            Ok(()) => report.checks.push("doctor"),
            Err(error) => report.block("doctor", error),
        }
        if !valid_catalog || !trusted {
            report.block("clippy", "Resolve catalog and managed configuration failures before relying on native analysis.");
        } else {
            match Command::new("cargo")
                .current_dir(&metadata.workspace_root)
                .args([
                    "clippy",
                    "--locked",
                    "--workspace",
                    "--all-targets",
                    "--all-features",
                    "--message-format=json",
                    "--",
                    "-D",
                    "warnings",
                ])
                .output()
            {
                Ok(output) => context.clippy(&output, &mut report),
                Err(error) => report.block("clippy", error.to_string()),
            }
        }
    }
    report
}

pub(crate) fn run(args: impl Iterator<Item = String>) -> u8 {
    let options = match parse(args) {
        Ok(options) => options,
        Err(error) => {
            eprintln!(
                "{error}\nUsage: cargo dune diagnose [--json] [--architecture-only] [--rule=<id>] [--feature=<name>] [--manifest-path Cargo.toml]\n       cargo dune explain <diagnostic-id> [--architecture-only] [--manifest-path Cargo.toml]"
            );
            return 2;
        }
    };
    let (result, status) = diagnose(&options).finish(&options);
    println!(
        "{}",
        serde_json::to_string_pretty(&result).expect("JSON report serializes")
    );
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_do_not_change_full_report_status_and_missing_ids_fail() {
        let options = parse(["diagnose", "--rule=other"].map(str::to_owned).into_iter()).unwrap();
        let report = Report {
            findings: vec![json!({"rule":"write-owner","id":"DUNE-test"})],
            ..Report::default()
        };
        let (value, status) = report.finish(&options);
        assert_eq!(status, 1);
        assert_eq!(value["total_findings"], 1);
        assert_eq!(value["selected_findings"], 0);
        let options =
            parse(["explain".to_owned(), format!("DUNE-{}", "a".repeat(64))].into_iter()).unwrap();
        assert_eq!(Report::default().finish(&options).1, 2);
        assert!(
            parse(
                ["diagnose", "--json", "--json"]
                    .map(str::to_owned)
                    .into_iter()
            )
            .is_err()
        );
        assert!(parse(["explain", "invalid"].map(str::to_owned).into_iter()).is_err());
    }

    #[test]
    fn dependency_findings_keep_feature_and_manifest() {
        let root = std::env::temp_dir();
        let manifest = root.join("billing/Cargo.toml");
        let metadata: Metadata = serde_json::from_value(json!({
            "workspace_root": root,
            "build_directory": root.join("target"),
            "workspace_members": ["billing", "api"],
            "packages": [
                {"id":"billing","name":"billing","manifest_path":manifest,"targets":[],"metadata":{"dune":{"schema":1,"role":"feature","feature":"billing"}}},
                {"id":"api","name":"billing-api","manifest_path":root.join("api/Cargo.toml"),"targets":[],"metadata":{"dune":{"schema":1,"role":"api","feature":"billing"}}}
            ],
            "resolve":{"nodes":[{"id":"billing","deps":[]},{"id":"api","deps":[]}]}
        }))
        .unwrap();
        let (catalog, findings) = Catalog::build(&metadata);
        assert!(findings.is_empty(), "{findings:?}");
        let registry = crate::rules().unwrap();
        let context = Context {
            metadata: &metadata,
            catalog: &catalog,
            registry: &registry,
        };
        let generated = root.join("target/build/billing/out/generated.rs");
        let message = format!("billing:{}: generated violation", generated.display());
        let (package, location) = architecture_location(&metadata, &message);
        assert_eq!(package.unwrap().name, "billing");
        assert_eq!(location.unwrap(), generated);
        let mut report = Report::default();
        context.architecture(
            [
                "layer-direction: billing -> other",
                "development-only: billing reaches other",
                "dependency-boundary: billing reaches unmanaged local crate other",
                "dependency-class: billing -> other: missing classification",
            ]
            .map(str::to_owned)
            .to_vec(),
            &mut report,
        );
        let options = parse(
            ["diagnose", "--feature=billing"]
                .map(str::to_owned)
                .into_iter(),
        )
        .unwrap();
        let (value, status) = report.finish(&options);
        assert_eq!(status, 1);
        assert_eq!(value["selected_findings"], 4);
        for finding in value["findings"].as_array().unwrap() {
            assert_eq!(finding["feature"], "billing::billing");
            assert_eq!(finding["manifest"], "billing/Cargo.toml");
            assert_eq!(finding["file"], "billing/Cargo.toml");
        }
    }

    #[test]
    fn blocked_report_precedes_filtered_violations() {
        let options = parse(["diagnose"].map(str::to_owned).into_iter()).unwrap();
        let mut report = Report::default();
        report.block("doctor", "drift");
        let (value, status) = report.finish(&options);
        assert_eq!(status, 2);
        assert_eq!(value["status"], "blocked");
        assert_eq!(value["blockers"][0]["check"], "doctor");
    }
}
