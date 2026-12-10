use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

const START: &str = "<!-- dune-rust:start -->";
const END: &str = "<!-- dune-rust:end -->";
const GUIDANCE: &str = include_str!("../resources/guidance.md");
const SKILL: &str = include_str!("../resources/skill.md");
const BOOTSTRAP: &str = include_str!("../resources/bootstrap.md");
const REMEDIATION: &str = include_str!("../resources/remediation.md");
const VERIFICATION: &str = include_str!("../resources/verification.md");
const STATE: &str = ".dune/managed.json";
static NEXT: AtomicU64 = AtomicU64::new(0);

pub fn scaffold(role: &str, feature: Option<&str>) -> Result<String, String> {
    if let Some(name) = feature
        && (!crate::policy::valid_name(name) || syn::parse_str::<syn::Ident>(name).is_err())
    {
        return Err(format!("invalid native feature identifier {name}"));
    }
    let mut files = BTreeMap::new();
    let mut metadata = format!("[package.metadata.dune]\nschema = 1\nrole = \"{role}\"\n");
    match (role, feature) {
        ("application" | "package", Some(name)) => {
            files.insert(
                "src/features/mod.rs".to_owned(),
                format!("pub(crate) mod {name};\n"),
            );
            files.insert(
                format!("src/features/{name}/mod.rs"),
                "pub(crate) mod api;\nmod actions;\n".to_owned(),
            );
            files.insert(format!("src/features/{name}/api.rs"), String::new());
            files.insert(format!("src/features/{name}/actions.rs"), String::new());
            metadata.push_str(&format!(
                "\n[package.metadata.dune.features.{name}]\nowns = []\n"
            ));
        }
        ("api" | "feature", Some(name)) => {
            files.insert("src/lib.rs".to_owned(), String::new());
            metadata.push_str(&format!("feature = \"{name}\"\n"));
        }
        ("application" | "package" | "composition" | "adapter" | "shared" | "tooling", None) => {}
        ("api" | "feature", None) => {
            return Err(format!("scaffold {role} requires a feature name"));
        }
        ("composition" | "adapter" | "shared" | "tooling", Some(_)) => {
            return Err(format!("scaffold {role} does not accept a feature name"));
        }
        _ => return Err(format!("unknown scaffold role {role}")),
    }
    serde_json::to_string_pretty(&serde_json::json!({
        "role": role,
        "cargo_metadata": metadata,
        "files": files,
        "instructions": "Preview only. Merge metadata into Cargo.toml and module declarations into existing files. For application/package features, add mod features; to src/lib.rs. Preserve Laravel's native app, handlers, model and provider wiring. Implement the feature's actual API and actions; do not leave empty placeholders."
    })).map(|json| json + "\n").map_err(|error| error.to_string())
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct State {
    files: BTreeMap<String, String>,
}

pub(crate) fn templates() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("AGENTS.md".into(), format!("{START}\n{GUIDANCE}{END}\n")),
        (
            ".agents/skills/dune-development/SKILL.md".into(),
            SKILL.into(),
        ),
        (
            ".agents/skills/dune-development/references/bootstrap.md".into(),
            BOOTSTRAP.into(),
        ),
        (
            ".agents/skills/dune-development/references/remediation.md".into(),
            REMEDIATION.into(),
        ),
        (
            ".agents/skills/dune-development/references/verification.md".into(),
            VERIFICATION.into(),
        ),
    ])
}

fn safe_path(root: &Path, relative: &str) -> Result<PathBuf, String> {
    crate::paths::within(root, Path::new(relative))
        .map_err(|error| format!("managed-file: {error}"))
}

fn read(root: &Path, name: &str) -> Result<Option<String>, String> {
    let path = safe_path(root, name)?;
    match fs::read_to_string(&path) {
        Ok(content) => Ok(Some(content)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("managed-file: {name}: {error}")),
    }
}

fn agents(existing: &str, previous: Option<&str>, desired: &str) -> Result<String, String> {
    let count_start = existing.matches(START).count();
    let count_end = existing.matches(END).count();
    match (count_start, count_end, previous) {
        (0, 0, None) => {
            let separator = if existing.is_empty() || existing.ends_with('\n') {
                ""
            } else {
                "\n"
            };
            Ok(format!("{existing}{separator}{desired}"))
        }
        (1, 1, Some(previous)) if existing.matches(previous).count() == 1 => {
            Ok(existing.replacen(previous, desired, 1))
        }
        (1, 1, None) if existing.contains(desired) => Ok(existing.to_owned()),
        _ => Err("managed-file: AGENTS.md managed block drift or ambiguous markers".into()),
    }
}

fn atomic_write(root: &Path, name: &str, content: &str) -> Result<(), String> {
    let path = safe_path(root, name)?;
    let parent = path.parent().ok_or("managed-file: missing parent")?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    let temporary = parent.join(format!(
        ".dune-{}-{}.tmp",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)
        .map_err(|error| error.to_string())?;
    let result = file
        .write_all(content.as_bytes())
        .and_then(|_| file.sync_all());
    drop(file);
    let result = result.and_then(|_| fs::rename(&temporary, &path));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result.map_err(|error| format!("managed-file: {name}: {error}"))
}

fn check_reserved_skill(root: &Path, desired: &BTreeMap<String, String>) -> Result<(), String> {
    for directory in [
        ".agents/skills/dune-development",
        ".agents/skills/dune-development/references",
    ] {
        let path = safe_path(root, directory)?;
        let entries = match fs::read_dir(path) {
            Ok(entries) => entries,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("managed-file: {directory}: {error}")),
        };
        for entry in entries {
            let entry = entry.map_err(|error| error.to_string())?;
            let name = format!("{directory}/{}", entry.file_name().to_string_lossy());
            let kind = entry.file_type().map_err(|error| error.to_string())?;
            if !(kind.is_file() && desired.contains_key(&name)
                || kind.is_dir() && name == ".agents/skills/dune-development/references")
            {
                return Err(format!(
                    "managed-file: unexpected reserved skill entry: {name}"
                ));
            }
        }
    }
    Ok(())
}

pub fn manage(root: &Path, command: &str, dry_run: bool) -> Result<(), String> {
    let previous_state = read(root, STATE)?;
    let previous: State = previous_state
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| format!("managed-file: state: {error}"))?
        .unwrap_or_default();
    let desired = templates();
    check_reserved_skill(root, &desired)?;
    if previous
        .files
        .keys()
        .any(|name| !desired.contains_key(name))
    {
        return Err("managed-file: unknown managed file in state".into());
    }
    let mut changes = BTreeMap::new();
    for (name, content) in &desired {
        let existing = read(root, name)?;
        let old = previous.files.get(name).map(String::as_str);
        let next = if name == "AGENTS.md" {
            agents(existing.as_deref().unwrap_or_default(), old, content)?
        } else {
            if let Some(current) = &existing
                && current != content
                && Some(current.as_str()) != old
            {
                return Err(format!(
                    "managed-file: {name}: refusing to overwrite unmanaged or edited content"
                ));
            }
            if existing.is_none() && old.is_some() {
                return Err(format!("managed-file: {name}: managed file deleted"));
            }
            content.clone()
        };
        if existing.as_deref() != Some(next.as_str()) {
            changes.insert(name.clone(), next);
        }
    }
    let state = serde_json::to_string_pretty(&State { files: desired })
        .map_err(|error| error.to_string())?
        + "\n";
    if previous_state.as_deref() != Some(&state) {
        changes.insert(STATE.to_owned(), state);
    }
    if command == "doctor" && !changes.is_empty() {
        return Err(format!(
            "managed-file: missing or outdated: {}",
            changes.keys().cloned().collect::<Vec<_>>().join(", ")
        ));
    }
    for name in changes.keys() {
        println!("{} {name}", if dry_run { "would update" } else { "update" });
    }
    if command != "doctor" && !dry_run {
        for (name, content) in changes.iter().filter(|(name, _)| name.as_str() != STATE) {
            atomic_write(root, name, content)?;
        }
        if let Some(content) = changes.get(STATE) {
            atomic_write(root, STATE, content)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestRoot(PathBuf);

    impl TestRoot {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!(
                "dune-adoption-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&root).unwrap();
            Self(root)
        }
    }

    impl Drop for TestRoot {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn scaffold_previews_role_metadata_and_native_module_files() {
        for role in [
            "application",
            "package",
            "composition",
            "adapter",
            "shared",
            "tooling",
        ] {
            let value: serde_json::Value =
                serde_json::from_str(&scaffold(role, None).unwrap()).unwrap();
            assert_eq!(value["role"], role);
            assert!(value["cargo_metadata"].as_str().unwrap().contains(role));
            assert!(value["files"].as_object().unwrap().is_empty());
        }
        for role in ["application", "package", "api", "feature"] {
            let value: serde_json::Value =
                serde_json::from_str(&scaffold(role, Some("orders_v2")).unwrap()).unwrap();
            assert_eq!(value["role"], role);
            assert!(
                value["cargo_metadata"]
                    .as_str()
                    .unwrap()
                    .contains("orders_v2")
            );
            assert!(
                !value["cargo_metadata"]
                    .as_str()
                    .unwrap()
                    .contains("billing")
            );
            if matches!(role, "application" | "package") {
                assert_eq!(
                    value["files"]["src/features/mod.rs"],
                    "pub(crate) mod orders_v2;\n"
                );
                assert!(value["files"]["src/features/orders_v2/api.rs"].is_string());
            }
        }
        for name in ["../escape", "type", "with-dash", "Upper", ""] {
            assert!(scaffold("application", Some(name)).is_err());
        }
        assert!(scaffold("api", None).is_err());
        assert!(scaffold("shared", Some("orders")).is_err());
        assert!(scaffold("unknown", None).is_err());
    }

    #[test]
    fn dry_run_install_sync_doctor_and_preserve_user_text() {
        let root = TestRoot::new();
        fs::write(root.0.join("AGENTS.md"), "# User instructions\n").unwrap();
        manage(&root.0, "install", true).unwrap();
        assert!(!root.0.join(".dune").exists());
        assert!(manage(&root.0, "doctor", false).is_err());
        manage(&root.0, "install", false).unwrap();
        manage(&root.0, "sync", false).unwrap();
        manage(&root.0, "doctor", false).unwrap();
        assert!(
            fs::read_to_string(root.0.join("AGENTS.md"))
                .unwrap()
                .starts_with("# User instructions\n")
        );
        let skill = root.0.join(".agents/skills/dune-development/SKILL.md");
        fs::write(&skill, "local edit").unwrap();
        assert!(manage(&root.0, "sync", false).is_err());
        assert_eq!(fs::read_to_string(skill).unwrap(), "local edit");
    }

    #[test]
    fn rejects_unmanaged_entries_in_reserved_skill_without_touching_other_skills() {
        let root = TestRoot::new();
        let other = root.0.join(".agents/skills/other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("SKILL.md"), "consumer skill").unwrap();
        manage(&root.0, "install", false).unwrap();
        let unexpected = root
            .0
            .join(".agents/skills/dune-development/references/obsolete.md");
        fs::write(&unexpected, "obsolete").unwrap();
        for command in ["doctor", "sync"] {
            assert!(manage(&root.0, command, false).is_err());
        }
        assert_eq!(fs::read_to_string(&unexpected).unwrap(), "obsolete");
        fs::remove_file(unexpected).unwrap();
        manage(&root.0, "doctor", false).unwrap();
        assert_eq!(
            fs::read_to_string(other.join("SKILL.md")).unwrap(),
            "consumer skill"
        );
    }

    #[test]
    fn rejects_ambiguous_agents_markers_without_writing() {
        let root = TestRoot::new();
        fs::write(root.0.join("AGENTS.md"), START).unwrap();
        assert!(manage(&root.0, "install", false).is_err());
        assert!(!root.0.join(".dune").exists());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_symlinked_agent_directory() {
        let root = TestRoot::new();
        let outside = TestRoot::new();
        std::os::unix::fs::symlink(&outside.0, root.0.join(".agents")).unwrap();
        assert!(manage(&root.0, "install", false).is_err());
        assert!(!root.0.join("AGENTS.md").exists());
        assert_eq!(fs::read_dir(&outside.0).unwrap().count(), 0);
    }
}
