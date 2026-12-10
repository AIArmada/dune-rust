use crate::{adoption, evidence, paths};
use serde::Deserialize;
use serde_json::json;
use std::{collections::BTreeMap, fs, path::Path, process::Command};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    schema: u32,
    seed: String,
    prompt: String,
    adapter: Vec<String>,
    oracle: Vec<String>,
    repetitions: usize,
}

fn collect(
    root: &Path,
    relative: &Path,
    entries: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let directory = paths::within(root, relative)?;
    let mut children = fs::read_dir(&directory)
        .map_err(|error| error.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| error.to_string())?;
    children.sort_by_key(|entry| entry.file_name());
    for child in children {
        let path = relative.join(child.file_name());
        let name = path
            .to_str()
            .ok_or("evaluation requires UTF-8 file names")?
            .replace('\\', "/");
        if matches!(name.as_str(), "target" | ".git") {
            continue;
        }
        let ty = child.file_type().map_err(|error| error.to_string())?;
        if ty.is_dir() {
            collect(root, &path, entries)?;
        } else if ty.is_file() {
            entries.insert(
                name,
                evidence::digest(&fs::read(child.path()).map_err(|error| error.to_string())?),
            );
        } else {
            return Err(format!(
                "evaluation: unsupported file type {}",
                path.display()
            ));
        }
    }
    Ok(())
}

fn tree(root: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut entries = BTreeMap::new();
    collect(root, Path::new(""), &mut entries)?;
    Ok(entries)
}

fn copy_seed(
    source: &Path,
    destination: &Path,
    entries: &BTreeMap<String, String>,
) -> Result<(), String> {
    for (name, expected) in entries {
        let bytes = evidence::read(source, name)?;
        if evidence::digest(&bytes) != *expected {
            return Err(format!("evaluation seed changed: {name}"));
        }
        evidence::write(destination, name, &bytes)?;
    }
    Ok(())
}

fn treatment(name: &str, templates: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    templates
        .iter()
        .filter(|(path, _)| match name {
            "guidance" => path.as_str() == "AGENTS.md",
            "skill" => path.as_str() != "AGENTS.md",
            "both" => true,
            _ => false,
        })
        .map(|(name, content)| (name.clone(), content.clone()))
        .collect()
}

fn execute(
    argv: &[String],
    root: &Path,
    workspace: &Path,
    prompt: &str,
) -> Result<serde_json::Value, String> {
    let program = argv
        .first()
        .filter(|value| !value.is_empty())
        .ok_or("empty evaluation command")?;
    let args: Vec<_> = argv[1..]
        .iter()
        .map(|arg| arg.replace("{root}", &root.to_string_lossy()))
        .collect();
    let result = Command::new(program)
        .args(args)
        .current_dir(workspace)
        .env("DUNE_EVALUATION_PROMPT", prompt)
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .output()
        .map_err(|error| format!("evaluation: {program}: {error}"))?;
    Ok(json!({
        "passed": result.status.success(),
        "exit_code": result.status.code(),
        "stdout": String::from_utf8_lossy(&result.stdout),
        "stderr": String::from_utf8_lossy(&result.stderr)
    }))
}

pub fn run(root: &Path, spec: &str, output: &str) -> Result<(), String> {
    let spec_bytes = evidence::read(root, spec)?;
    let spec: Spec = serde_json::from_slice(&spec_bytes).map_err(|error| error.to_string())?;
    if spec.schema != 1
        || spec.prompt.trim().is_empty()
        || !(1..=100).contains(&spec.repetitions)
        || spec.adapter.is_empty()
        || spec.oracle.is_empty()
    {
        return Err("invalid evaluation specification".into());
    }
    if !output.starts_with("target/evaluation/") || output == "target/evaluation/" {
        return Err("evaluation output must be a fresh target/evaluation/<run> directory".into());
    }
    let seed = paths::within(root, Path::new(&spec.seed))?;
    let output = paths::within(root, Path::new(output))?;
    if output.exists() || output.starts_with(&seed) || seed.starts_with(&output) {
        return Err("evaluation output overlaps the seed or already exists".into());
    }
    let files = tree(&seed)?;
    let templates = adoption::templates();
    if files.is_empty() || templates.keys().any(|path| files.contains_key(path)) {
        return Err("evaluation seed must be nonempty and free of Dune context files".into());
    }
    fs::create_dir_all(&output).map_err(|error| error.to_string())?;
    let mut receipts = Vec::new();
    for index in 0..spec.repetitions {
        for name in ["none", "guidance", "skill", "both"] {
            let relative = format!("{index:03}-{name}");
            let workspace = output.join(&relative);
            fs::create_dir(&workspace).map_err(|error| error.to_string())?;
            copy_seed(&seed, &workspace, &files)?;
            let context = treatment(name, &templates);
            for (path, content) in &context {
                evidence::write(&workspace, path, content.as_bytes())?;
            }
            let before = tree(&workspace)?;
            let adapter = execute(&spec.adapter, root, &workspace, &spec.prompt)?;
            let after_adapter = tree(&workspace)?;
            let oracle = execute(&spec.oracle, root, &workspace, &spec.prompt)?;
            let after_oracle = tree(&workspace)?;
            let passed = adapter["passed"] == true
                && oracle["passed"] == true
                && after_adapter == after_oracle;
            receipts.push(json!({
                "trial": relative,
                "treatment": name,
                "seed": files,
                "context": context.keys().collect::<Vec<_>>(),
                "before": before,
                "after_adapter": after_adapter,
                "after_oracle": after_oracle,
                "adapter": adapter,
                "oracle": oracle,
                "passed": passed
            }));
        }
    }
    let mut totals = BTreeMap::new();
    for name in ["none", "guidance", "skill", "both"] {
        let passed = receipts
            .iter()
            .filter(|receipt| receipt["treatment"] == name && receipt["passed"] == true)
            .count();
        totals.insert(name, json!({"passed": passed, "trials": spec.repetitions}));
    }
    let result = json!({
        "schema": 1,
        "spec_sha256": evidence::digest(&spec_bytes),
        "seed_files": files,
        "totals": totals,
        "trials": receipts,
        "trust_boundary": "Caller must sandbox external adapter/oracle processes; this harness copies files but is not an OS sandbox."
    });
    evidence::write(
        &output,
        "result.json",
        &serde_json::to_vec_pretty(&result).map_err(|error| error.to_string())?,
    )?;
    println!(
        "{}",
        serde_json::to_string_pretty(&result["totals"]).map_err(|error| error.to_string())?
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn context_ablation_is_exact() {
        let templates = adoption::templates();
        assert!(treatment("none", &templates).is_empty());
        assert_eq!(treatment("guidance", &templates).len(), 1);
        assert!(!treatment("skill", &templates).contains_key("AGENTS.md"));
        assert_eq!(treatment("both", &templates), templates);
        assert_eq!(treatment("skill", &templates).len() + 1, templates.len());
    }
}
