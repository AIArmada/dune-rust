use crate::{evidence, policy::Metadata};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Suite {
    key: String,
    doctest: bool,
    tests: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Inventory {
    schema: u32,
    revision: String,
    lock_sha256: String,
    toolchain: String,
    suites: Vec<Suite>,
}

enum Runner {
    Libtest(PathBuf),
    Doctest(String),
}

struct Executable {
    runner: Runner,
    cwd: PathBuf,
    suite: Suite,
}

impl Executable {
    fn invoke(&self, args: &[&str]) -> Result<String, String> {
        match &self.runner {
            Runner::Libtest(path) => libtest(path, &self.cwd, args),
            Runner::Doctest(package) => evidence::capture_test_output(
                Command::new("cargo")
                    .current_dir(&self.cwd)
                    .env_remove("RUST_TEST_NOCAPTURE")
                    .args([
                        "test",
                        "--locked",
                        "--all-features",
                        "--doc",
                        "-p",
                        package,
                        "--",
                    ])
                    .args(args),
            ),
        }
    }

    fn discover(&mut self) -> Result<(), String> {
        self.suite.tests = list_output(
            &self.invoke(&["--list", "--format", "pretty", "--color", "never"])?,
            self.suite.doctest,
        )?;
        let ignored = list_output(
            &self.invoke(&[
                "--ignored",
                "--list",
                "--format",
                "pretty",
                "--color",
                "never",
            ])?,
            self.suite.doctest,
        )?;
        if !ignored.is_empty() {
            return Err(format!(
                "{}: ignored tests: {}",
                self.suite.key,
                ignored.join(", ")
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Execution {
    suite: String,
    stdout: String,
    sha256: String,
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema: u32,
    inventory_sha256: String,
    shard: usize,
    total: usize,
    executions: Vec<Execution>,
}

fn rustdoc_timing(line: &str) -> bool {
    let Some((run, compile)) = line
        .strip_prefix("all doctests ran in ")
        .and_then(|value| value.split_once("; merged doctests compilation took "))
    else {
        return false;
    };
    [run, compile].iter().all(|value| {
        value
            .strip_suffix('s')
            .and_then(|value| value.parse::<f64>().ok())
            .is_some_and(|value| value.is_finite() && value >= 0.0)
    })
}

fn list_output(output: &str, doctest: bool) -> Result<Vec<String>, String> {
    let mut tests = BTreeSet::new();
    let mut summaries = 0;
    let mut total = 0usize;
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        if rustdoc_timing(line) {
            continue;
        }
        if let Some(name) = line.strip_suffix(": test") {
            if name.is_empty()
                || name.starts_with('-')
                || name.chars().any(char::is_control)
                || !tests.insert(name.to_owned())
            {
                return Err(format!("invalid or duplicate test identity {name}"));
            }
        } else if line.ends_with(": benchmark") {
            return Err(
                "custom benchmark targets are not supported by strict libtest reconciliation"
                    .into(),
            );
        } else if let Some(count) = line
            .strip_suffix(" tests, 0 benchmarks")
            .or_else(|| line.strip_suffix(" test, 0 benchmarks"))
        {
            summaries += 1;
            if !doctest && summaries > 1 {
                return Err("duplicate test listing summary".into());
            }
            let count = count
                .parse::<usize>()
                .map_err(|_| "invalid test listing count")?;
            total = total
                .checked_add(count)
                .ok_or("test listing count overflow")?;
        } else {
            return Err(format!("unexpected libtest listing output: {line}"));
        }
    }
    if summaries == 0 || total != tests.len() {
        return Err("test listing summary does not match discovered identities".into());
    }
    Ok(tests.into_iter().collect())
}

fn libtest(executable: &Path, cwd: &Path, args: &[&str]) -> Result<String, String> {
    evidence::capture_test_output(
        Command::new(executable)
            .current_dir(cwd)
            .env_remove("RUST_TEST_NOCAPTURE")
            .args(args),
    )
}

fn verify_target_flags(target: &crate::policy::Target) -> Result<(), String> {
    let library = target
        .kind
        .iter()
        .any(|kind| kind == "lib" || kind == "rlib");
    let standard = library
        || target
            .kind
            .iter()
            .any(|kind| kind == "bin" || kind == "test" || kind == "proc-macro");
    if standard && !target.test {
        return Err(format!(
            "test-integrity: disabled test target {}",
            target.name
        ));
    }
    if library && !target.doctest {
        return Err(format!(
            "test-integrity: disabled doctest target {}",
            target.name
        ));
    }
    Ok(())
}

fn verify_conventional_tests(root: &Path, targets: &[crate::policy::Target]) -> Result<(), String> {
    let directory = crate::paths::within(root, Path::new("tests"))?;
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.to_string()),
    };
    let mut candidates = BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        let relative = Path::new("tests").join(entry.file_name());
        let path = if kind.is_dir() {
            crate::paths::within(root, &relative.join("main.rs"))?
        } else {
            crate::paths::within(root, &relative)?
        };
        if path.extension().is_some_and(|ext| ext == "rs") && path.is_file() {
            candidates.insert(path);
        }
    }
    for path in candidates {
        if !targets.iter().any(|target| {
            target.test
                && target.kind.iter().any(|kind| kind == "test")
                && crate::paths::relative_to(root, &target.src_path).ok()
                    == crate::paths::relative_to(root, &path).ok()
                && crate::paths::relative_to(root, &path).is_ok()
        }) {
            return Err(format!(
                "test-integrity: conventional integration test is not enabled: {}",
                path.display()
            ));
        }
    }
    Ok(())
}

fn discover_executables(metadata: &Metadata) -> Result<Vec<Executable>, String> {
    for package in metadata.members() {
        for target in &package.targets {
            verify_target_flags(target)?;
        }
        let root = package
            .manifest_path
            .parent()
            .ok_or("missing package root")?;
        verify_conventional_tests(root, &package.targets)?;
    }
    let output = evidence::capture(
        Command::new("cargo")
            .args([
                "test",
                "--locked",
                "--workspace",
                "--all-features",
                "--all-targets",
                "--no-run",
                "--message-format=json",
            ])
            .current_dir(&metadata.workspace_root),
    )?;
    let packages: BTreeMap<_, _> = metadata
        .members()
        .map(|package| (package.id.as_str(), package))
        .collect();
    let mut suites = BTreeMap::new();
    for line in output.lines() {
        let item: Value = serde_json::from_str(line)
            .map_err(|error| format!("Cargo artifact stream: {error}"))?;
        if item["reason"] != "compiler-artifact" || item["profile"]["test"] != true {
            continue;
        }
        let Some(path) = item["executable"].as_str() else {
            continue;
        };
        let package_id = item["package_id"]
            .as_str()
            .ok_or("missing artifact package identity")?;
        let package = packages
            .get(package_id)
            .ok_or("test artifact is not a governed workspace member")?;
        let cwd = package
            .manifest_path
            .parent()
            .ok_or("missing package root")?
            .to_owned();
        let manifest = crate::paths::relative_to(&metadata.workspace_root, &package.manifest_path)?
            .to_string_lossy()
            .replace('\\', "/");
        let name = item["target"]["name"]
            .as_str()
            .ok_or("missing target name")?;
        let kind = item["target"]["kind"]
            .as_array()
            .ok_or("missing target kind")?
            .iter()
            .map(|value| value.as_str().ok_or("invalid target kind"))
            .collect::<Result<Vec<_>, _>>()?
            .join(",");
        let key = format!("{manifest}:{kind}:{name}");
        let mut executable = Executable {
            runner: Runner::Libtest(PathBuf::from(path)),
            cwd,
            suite: Suite {
                key: key.clone(),
                doctest: false,
                tests: Vec::new(),
            },
        };
        executable.discover()?;
        if suites.insert(key, executable).is_some() {
            return Err("duplicate test artifact identity".into());
        }
    }
    for package in metadata.members() {
        let manifest = crate::paths::relative_to(&metadata.workspace_root, &package.manifest_path)?
            .to_string_lossy()
            .replace('\\', "/");
        for target in &package.targets {
            if target.test && !target.kind.iter().any(|kind| kind == "custom-build") {
                let key = format!("{manifest}:{}:{}", target.kind.join(","), target.name);
                if !suites.contains_key(&key) {
                    return Err(format!(
                        "missing standard libtest artifact for declared test target {key}; custom harnesses are unsupported"
                    ));
                }
            }
            if target.doctest
                && target
                    .kind
                    .iter()
                    .any(|kind| kind == "lib" || kind == "rlib")
            {
                let key = format!("{manifest}:doctest:{}", target.name);
                let mut executable = Executable {
                    runner: Runner::Doctest(package.id.clone()),
                    cwd: metadata.workspace_root.clone(),
                    suite: Suite {
                        key: key.clone(),
                        doctest: true,
                        tests: Vec::new(),
                    },
                };
                executable.discover()?;
                if suites.insert(key, executable).is_some() {
                    return Err("duplicate doctest identity".into());
                }
            }
        }
    }
    let suites: Vec<_> = suites.into_values().collect();
    if suites
        .iter()
        .all(|executable| executable.suite.tests.is_empty())
    {
        return Err("no libtest tests discovered".into());
    }
    Ok(suites)
}

fn inventory(metadata: &Metadata, executables: &[Executable]) -> Result<Inventory, String> {
    Ok(Inventory {
        schema: 1,
        revision: evidence::revision(&metadata.workspace_root)?,
        lock_sha256: evidence::digest(&evidence::read(&metadata.workspace_root, "Cargo.lock")?),
        toolchain: evidence::capture(
            Command::new("rustc")
                .arg("-Vv")
                .current_dir(&metadata.workspace_root),
        )?,
        suites: executables
            .iter()
            .map(|entry| entry.suite.clone())
            .collect(),
    })
}

fn assignments(
    suites: &[Suite],
    shard: usize,
    total: usize,
) -> Result<BTreeMap<String, Vec<String>>, String> {
    let count = suites
        .iter()
        .map(|suite| {
            if suite.doctest {
                usize::from(!suite.tests.is_empty())
            } else {
                suite.tests.len()
            }
        })
        .sum::<usize>();
    if shard == 0 || total == 0 || shard > total || total > count {
        return Err(format!(
            "invalid shard {shard}/{total} for {count} independently executable groups"
        ));
    }
    let mut selected = BTreeMap::new();
    let mut index = 0;
    for suite in suites {
        if suite.doctest {
            if !suite.tests.is_empty() {
                if index % total == shard - 1 {
                    selected.insert(suite.key.clone(), suite.tests.clone());
                }
                index += 1;
            }
            continue;
        }
        for name in &suite.tests {
            if index % total == shard - 1 {
                selected
                    .entry(suite.key.clone())
                    .or_insert_with(Vec::new)
                    .push(name.clone());
            }
            index += 1;
        }
    }
    Ok(selected)
}

fn validate_inventory(inventory: &Inventory) -> Result<(), String> {
    if inventory.schema != 1
        || inventory.revision.is_empty()
        || inventory.lock_sha256.len() != 64
        || inventory.toolchain.is_empty()
    {
        return Err("invalid inventory header".into());
    }
    if inventory
        .suites
        .windows(2)
        .any(|pair| pair[0].key >= pair[1].key)
    {
        return Err("inventory suites must be unique and sorted".into());
    }
    for suite in &inventory.suites {
        if suite.key.is_empty()
            || suite.tests.windows(2).any(|pair| pair[0] >= pair[1])
            || suite.tests.iter().any(|name| {
                name.is_empty() || name.starts_with('-') || name.chars().any(char::is_control)
            })
        {
            return Err("invalid test inventory identity ordering".into());
        }
    }
    if inventory.suites.iter().all(|suite| suite.tests.is_empty()) {
        return Err("empty test inventory".into());
    }
    Ok(())
}

fn verify_stdout(
    stdout: &str,
    expected: &[String],
    full_count: usize,
    doctest: bool,
) -> Result<(), String> {
    let expected: BTreeSet<_> = expected.iter().map(String::as_str).collect();
    if expected.len() > full_count || (doctest && expected.len() != full_count) {
        return Err("invalid test assignment".into());
    }
    let mut actual = BTreeSet::new();
    let mut summaries = 0;
    let mut passed = 0usize;
    let mut filtered = 0usize;
    let mut group_count = 0usize;
    let mut running = None;
    for line in stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
    {
        if doctest && rustdoc_timing(line) {
            continue;
        }
        if let Some(summary) = line.strip_prefix("test result: ok. ") {
            summaries += 1;
            let fields: Vec<_> = summary.split(';').map(str::trim).collect();
            let parse = |index: usize, suffix: &str| -> Result<usize, String> {
                fields
                    .get(index)
                    .and_then(|value| value.strip_suffix(suffix))
                    .and_then(|value| value.parse::<usize>().ok())
                    .ok_or_else(|| format!("invalid libtest summary: {line}"))
            };
            let group_passed = parse(0, " passed")?;
            let group_filtered = parse(4, " filtered out")?;
            if fields.get(1..4) != Some(&["0 failed", "0 ignored", "0 measured"][..])
                || group_passed != group_count
                || running.take() != Some(group_passed)
                || (!doctest && summaries != 1)
                || (doctest && group_filtered != 0)
            {
                return Err(format!(
                    "libtest summary does not match expected execution: {line}"
                ));
            }
            passed = passed
                .checked_add(group_passed)
                .ok_or("test count overflow")?;
            filtered = filtered
                .checked_add(group_filtered)
                .ok_or("test count overflow")?;
            group_count = 0;
        } else if let Some(count) = line.strip_prefix("running ").and_then(|line| {
            line.strip_suffix(" tests")
                .or_else(|| line.strip_suffix(" test"))
        }) {
            if running
                .replace(
                    count
                        .parse::<usize>()
                        .map_err(|_| "invalid running test count")?,
                )
                .is_some()
            {
                return Err("test group began before its predecessor finished".into());
            }
        } else if let Some(name) = line
            .strip_prefix("test ")
            .and_then(|line| line.strip_suffix(" ... ok"))
        {
            if running.is_none() || !expected.contains(name) || !actual.insert(name) {
                return Err(format!("unexpected or duplicate test execution {name}"));
            }
            group_count += 1;
        } else {
            return Err(format!("unexpected libtest output: {line}"));
        }
    }
    if summaries == 0
        || running.is_some()
        || group_count != 0
        || actual != expected
        || passed != expected.len()
        || filtered != full_count - expected.len()
    {
        return Err("missing or mismatched libtest executions".into());
    }
    Ok(())
}

fn chunks(tests: &[String], doctest: bool) -> Vec<&[String]> {
    if doctest {
        return vec![tests];
    }
    let mut result = Vec::new();
    let mut start = 0;
    let mut bytes = 0;
    for (index, name) in tests.iter().enumerate() {
        if index > start && bytes + name.len() + 1 > 24_000 {
            result.push(&tests[start..index]);
            start = index;
            bytes = 0;
        }
        bytes += name.len() + 1;
    }
    if start < tests.len() {
        result.push(&tests[start..]);
    }
    result
}

fn execute(
    executables: &[Executable],
    selected: &BTreeMap<String, Vec<String>>,
) -> Result<Vec<Execution>, String> {
    let mut executions = Vec::new();
    for executable in executables {
        let Some(tests) = selected.get(&executable.suite.key) else {
            continue;
        };
        for batch in chunks(tests, executable.suite.doctest) {
            let mut args = vec!["--format", "pretty", "--color", "never"];
            if !executable.suite.doctest {
                args.push("--exact");
                args.extend(batch.iter().map(String::as_str));
            }
            let stdout = executable
                .invoke(&args)
                .map_err(|error| format!("{}: {error}", executable.suite.key))?;
            verify_stdout(
                &stdout,
                batch,
                executable.suite.tests.len(),
                executable.suite.doctest,
            )
            .map_err(|error| format!("{}: {error}\n{stdout}", executable.suite.key))?;
            executions.push(Execution {
                suite: executable.suite.key.clone(),
                sha256: evidence::digest(stdout.as_bytes()),
                stdout,
            });
        }
    }
    Ok(executions)
}

fn reconcile_receipt(inventory: &Inventory, hash: &str, receipt: &Receipt) -> Result<(), String> {
    if receipt.schema != 1 || receipt.inventory_sha256 != hash {
        return Err("receipt schema or inventory digest mismatch".into());
    }
    let selected = assignments(&inventory.suites, receipt.shard, receipt.total)?;
    let mut expected_batches = Vec::new();
    for suite in &inventory.suites {
        if let Some(tests) = selected.get(&suite.key) {
            expected_batches.extend(
                chunks(tests, suite.doctest)
                    .into_iter()
                    .map(|batch| (suite, batch)),
            );
        }
    }
    if expected_batches.len() != receipt.executions.len() {
        return Err("receipt contains missing or extra test batches".into());
    }
    for ((suite, tests), execution) in expected_batches.into_iter().zip(&receipt.executions) {
        if suite.key != execution.suite
            || evidence::digest(execution.stdout.as_bytes()) != execution.sha256
        {
            return Err("receipt batch identity or output digest mismatch".into());
        }
        verify_stdout(&execution.stdout, tests, suite.tests.len(), suite.doctest)?;
    }
    Ok(())
}

fn json<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    serde_json::to_vec_pretty(value).map_err(|error| error.to_string())
}

fn load_inventory(root: &Path, path: &str) -> Result<(Inventory, String), String> {
    let bytes = evidence::read(root, path)?;
    let inventory: Inventory = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    validate_inventory(&inventory)?;
    Ok((inventory, evidence::digest(&bytes)))
}

pub fn run(metadata: &Metadata) -> Result<(), String> {
    let executables = discover_executables(metadata)?;
    let suites: Vec<_> = executables
        .iter()
        .map(|entry| entry.suite.clone())
        .collect();
    let selected = assignments(&suites, 1, 1)?;
    let executions = execute(&executables, &selected)?;
    println!(
        "Reconciled {} tests across {} native test batches.",
        selected.values().map(Vec::len).sum::<usize>(),
        executions.len()
    );
    Ok(())
}

pub fn discover(metadata: &Metadata, path: &str) -> Result<(), String> {
    let before = evidence::revision(&metadata.workspace_root)?;
    let executables = discover_executables(metadata)?;
    let inventory = inventory(metadata, &executables)?;
    if before != inventory.revision {
        return Err("Git revision changed during test discovery".into());
    }
    validate_inventory(&inventory)?;
    evidence::write(&metadata.workspace_root, path, &json(&inventory)?)
}

pub fn shard(metadata: &Metadata, path: &str, selector: &str, output: &str) -> Result<(), String> {
    let root = &metadata.workspace_root;
    let (expected, hash) = load_inventory(root, path)?;
    let (shard, total) = selector
        .split_once('/')
        .ok_or("expected shard index/total")?;
    let shard = shard.parse::<usize>().map_err(|error| error.to_string())?;
    let total = total.parse::<usize>().map_err(|error| error.to_string())?;
    let selected = assignments(&expected.suites, shard, total)?;
    if evidence::revision(root)? != expected.revision {
        return Err("test shard source revision mismatch".into());
    }
    let executables = discover_executables(metadata)?;
    if inventory(metadata, &executables)? != expected {
        return Err("test shard inventory or toolchain mismatch".into());
    }
    let executions = execute(&executables, &selected)?;
    if evidence::revision(root)? != expected.revision {
        return Err("source revision changed during test shard".into());
    }
    let receipt = Receipt {
        schema: 1,
        inventory_sha256: hash.clone(),
        shard,
        total,
        executions,
    };
    reconcile_receipt(&expected, &hash, &receipt)?;
    evidence::write(root, output, &json(&receipt)?)
}

pub fn reconcile(metadata: &Metadata, path: &str, receipts: &[String]) -> Result<(), String> {
    let root = &metadata.workspace_root;
    let (inventory, hash) = load_inventory(root, path)?;
    if evidence::revision(root)? != inventory.revision {
        return Err("reconciliation source revision mismatch".into());
    }
    let mut seen = BTreeSet::new();
    for path in receipts {
        let receipt: Receipt = serde_json::from_slice(&evidence::read(root, path)?)
            .map_err(|error| error.to_string())?;
        if receipt.total != receipts.len() || !seen.insert(receipt.shard) {
            return Err("duplicate, missing or inconsistent shard receipt".into());
        }
        reconcile_receipt(&inventory, &hash, &receipt)?;
    }
    if seen.is_empty() || seen.len() != receipts.len() {
        return Err("missing shard receipts".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_disabled_native_targets_and_undiscovered_integration_files() {
        let root = std::env::temp_dir().join(format!("dune-test-targets-{}", std::process::id()));
        fs::create_dir_all(root.join("tests/nested")).unwrap();
        fs::create_dir_all(root.join("tests/common")).unwrap();
        fs::write(root.join("tests/ordinary.rs"), "").unwrap();
        fs::write(root.join("tests/nested/main.rs"), "").unwrap();
        fs::write(root.join("tests/common/mod.rs"), "").unwrap();
        let target = |name: &str, kind: &str, path: &str, test, doctest| crate::policy::Target {
            name: name.into(),
            kind: vec![kind.into()],
            src_path: root.join(path),
            test,
            doctest,
        };
        assert!(verify_target_flags(&target("lib", "lib", "src/lib.rs", false, true)).is_err());
        assert!(verify_target_flags(&target("lib", "lib", "src/lib.rs", true, false)).is_err());
        assert!(verify_target_flags(&target("bin", "bin", "src/main.rs", false, false)).is_err());
        assert!(
            verify_target_flags(&target("ex", "example", "examples/ex.rs", false, false)).is_ok()
        );
        let ordinary = target("ordinary", "test", "tests/ordinary.rs", true, false);
        let nested = target("nested", "test", "tests/nested/main.rs", true, false);
        assert!(verify_conventional_tests(&root, &[]).is_err());
        assert!(verify_conventional_tests(&root, &[ordinary]).is_err());
        let ordinary = target("ordinary", "test", "tests/ordinary.rs", true, false);
        assert!(verify_conventional_tests(&root, &[ordinary, nested]).is_ok());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn detects_omissions_ignored_tests_and_forged_summary() {
        let names = vec!["a".into(), "b".into()];
        let valid = "running 2 tests\ntest a ... ok\ntest b ... ok\ntest result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.01s\n";
        assert!(verify_stdout(valid, &names, 3, false).is_ok());
        assert!(verify_stdout(&valid.replace("test b ... ok\n", ""), &names, 3, false).is_err());
        assert!(verify_stdout(&valid.replace("0 ignored", "1 ignored"), &names, 3, false).is_err());
        assert!(
            verify_stdout(
                &valid.replace("test b ... ok", "test a ... ok"),
                &names,
                3,
                false
            )
            .is_err()
        );
    }

    #[test]
    fn partitions_individual_tests_deterministically() {
        let suites = vec![
            Suite {
                key: "a".into(),
                doctest: false,
                tests: vec!["a".into(), "b".into(), "c".into()],
            },
            Suite {
                key: "b".into(),
                doctest: false,
                tests: vec!["d".into()],
            },
        ];
        let first = assignments(&suites, 1, 2).unwrap();
        let second = assignments(&suites, 2, 2).unwrap();
        assert_eq!(first["a"], ["a", "c"]);
        assert_eq!(second["a"], ["b"]);
        assert_eq!(second["b"], ["d"]);
        assert!(assignments(&suites, 1, 5).is_err());
    }

    #[test]
    fn rustdoc_runs_as_an_atomic_suite_and_reconciles_multiple_groups() {
        let suite = Suite {
            key: "doc".into(),
            doctest: true,
            tests: vec!["a".into(), "b".into()],
        };
        let ordinary = Suite {
            key: "unit".into(),
            doctest: false,
            tests: vec!["c".into()],
        };
        let suites = [suite, ordinary];
        assert_eq!(assignments(&suites, 1, 2).unwrap()["doc"], ["a", "b"]);
        assert_eq!(assignments(&suites, 2, 2).unwrap()["unit"], ["c"]);
        let list = "a: test\n1 test, 0 benchmarks\nb: test\n1 test, 0 benchmarks\n";
        assert_eq!(list_output(list, true).unwrap(), ["a", "b"]);
        assert!(list_output(list, false).is_err());
        let output = "running 1 test\ntest a ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\nrunning 1 test\ntest b ... ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";
        assert!(verify_stdout(output, &suites[0].tests, 2, true).is_ok());
        assert!(
            verify_stdout(
                &output.replace("test b ... ok\n", ""),
                &suites[0].tests,
                2,
                true
            )
            .is_err()
        );
        assert!(
            verify_stdout(
                &output.replace("0 filtered out", "1 filtered out"),
                &suites[0].tests,
                2,
                true
            )
            .is_err()
        );
    }

    #[test]
    fn parses_libtest_listing_and_rejects_custom_outputs() {
        assert_eq!(
            list_output("b: test\na: test\n2 tests, 0 benchmarks\n", false).unwrap(),
            ["a", "b"]
        );
        assert!(list_output("a: test\na: test\n", false).is_err());
        assert!(list_output("arbitrary harness output", false).is_err());
        assert!(list_output("", false).is_err());
        assert!(list_output("a: test\n", false).is_err());
        assert!(
            list_output("0 tests, 0 benchmarks\n", false)
                .unwrap()
                .is_empty()
        );
        assert!(list_output("a: benchmark", false).is_err());
        assert!(rustdoc_timing(
            "all doctests ran in 0.27s; merged doctests compilation took 0.27s"
        ));
        assert!(!rustdoc_timing(
            "all doctests ran in invalid; merged doctests compilation took 0.27s"
        ));
        assert!(list_output("a: test\n2 tests, 0 benchmarks", false).is_err());
    }

    #[test]
    fn execute_prefixes_invocation_errors_with_suite_key() {
        let executable = Executable {
            runner: Runner::Libtest(PathBuf::from("dune-missing-test-binary")),
            cwd: PathBuf::from("."),
            suite: Suite {
                key: "missing/suite".into(),
                doctest: false,
                tests: vec!["a".into()],
            },
        };
        let selected = BTreeMap::from([("missing/suite".to_string(), vec!["a".to_string()])]);
        let error = execute(&[executable], &selected).unwrap_err();
        assert!(error.starts_with("missing/suite: "), "{error}");
    }
}
