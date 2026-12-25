use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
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
const LARAVEL_NATIVE_FIRST: &str = include_str!("../resources/laravel-native-first.md");
const REMEDIATION: &str = include_str!("../resources/remediation.md");
const VERIFICATION: &str = include_str!("../resources/verification.md");
const STATE: &str = ".dune/managed.json";
const CONFIG: &str = ".dune/config.json";
const AGENT_TARGETS: [(&str, &str, &str); 3] = [
    (
        "claude_code",
        "CLAUDE.md",
        ".claude/skills/dune-development",
    ),
    ("cursor", "", ".cursor/skills/dune-development"),
    (
        "copilot",
        ".github/copilot-instructions.md",
        ".github/skills/dune-development",
    ),
];
const NATIVE_SKILL: &str = ".agents/skills/dune-development";
static NEXT: AtomicU64 = AtomicU64::new(0);

pub fn scaffold(role: &str, feature: Option<&str>) -> Result<String, String> {
    if let Some(name) = feature
        && (!crate::policy::valid_name(name) || syn::parse_str::<syn::Ident>(name).is_err())
    {
        return Err(format!("invalid native feature identifier {name}"));
    }
    let mut files = BTreeMap::new();
    let mut metadata = format!("[package.metadata.dune]\nschema = 2\nrole = \"{role}\"\n");
    match (role, feature) {
        ("application" | "package", Some(name)) => {
            files.insert(
                "src/features/mod.rs".to_owned(),
                format!("pub(crate) mod {name};\n"),
            );
            files.insert(
                format!("src/features/{name}/mod.rs"),
                "pub(crate) mod api;\n".to_owned(),
            );
            files.insert(format!("src/features/{name}/api.rs"), String::new());
            metadata.push_str(&format!(
                "\n[package.metadata.dune.features.{name}]\nowns = []\n"
            ));
        }
        ("application" | "package" | "tooling", None) => {}
        ("tooling", Some(_)) => return Err("tooling cannot declare a feature".into()),
        _ => return Err(format!("unknown scaffold role {role}")),
    }
    serde_json::to_string_pretty(&serde_json::json!({
        "role": role,
        "cargo_metadata": metadata,
        "files": files,
        "instructions": "Preview only. Merge metadata into Cargo.toml and module declarations into existing files. For application/package features, add mod features; to src/lib.rs. Preserve Laravel's native app, handlers, model and provider wiring. Implement only actual feature behavior; no required action or service shape."
    })).map(|json| json + "\n").map_err(|error| error.to_string())
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct State {
    files: BTreeMap<String, String>,
}

pub(crate) fn templates() -> BTreeMap<String, String> {
    let mut files = BTreeMap::from([("AGENTS.md".into(), format!("{START}\n{GUIDANCE}{END}\n"))]);
    skill_files(NATIVE_SKILL, &mut files);
    files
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

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    #[serde(default)]
    agents: BTreeSet<String>,
}

fn skill_files(prefix: &str, files: &mut BTreeMap<String, String>) {
    for (suffix, content) in [
        ("SKILL.md", SKILL),
        ("references/bootstrap.md", BOOTSTRAP),
        ("references/laravel-native-first.md", LARAVEL_NATIVE_FIRST),
        ("references/remediation.md", REMEDIATION),
        ("references/verification.md", VERIFICATION),
    ] {
        files.insert(format!("{prefix}/{suffix}"), content.into());
    }
}

fn known_files() -> BTreeMap<String, String> {
    let mut files = templates();
    for (_, guideline, skill) in AGENT_TARGETS {
        if !guideline.is_empty() {
            files.insert(guideline.into(), format!("{START}\n{GUIDANCE}{END}\n"));
        }
        skill_files(skill, &mut files);
    }
    files
}

fn is_guideline(name: &str) -> bool {
    name == "AGENTS.md"
        || AGENT_TARGETS
            .iter()
            .any(|(_, guideline, _)| *guideline == name)
}

fn configured_templates(config: Config) -> Result<BTreeMap<String, String>, String> {
    let mut files = templates();
    for agent in &config.agents {
        let (_, guideline, skill) = AGENT_TARGETS
            .iter()
            .find(|(name, _, _)| *name == agent.as_str())
            .ok_or_else(|| format!("managed-file: unknown agent target {agent}"))?;
        if !guideline.is_empty() {
            files.insert((*guideline).into(), format!("{START}\n{GUIDANCE}{END}\n"));
        }
        skill_files(skill, &mut files);
    }
    Ok(files)
}

fn check_reserved_skill(
    root: &Path,
    prefix: &str,
    owned: &BTreeMap<String, String>,
) -> Result<(), String> {
    let references = format!("{prefix}/references");
    for directory in [prefix, references.as_str()] {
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
            if !(kind.is_file() && owned.contains_key(&name) || kind.is_dir() && name == references)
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
    let config: Config = read(root, CONFIG)?
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| format!("managed-file: config: {error}"))?
        .unwrap_or_default();
    let previous_state = read(root, STATE)?;
    let previous: State = previous_state
        .as_deref()
        .map(serde_json::from_str)
        .transpose()
        .map_err(|error| format!("managed-file: state: {error}"))?
        .unwrap_or_default();
    let desired = configured_templates(config)?;
    let known = known_files();
    if previous.files.keys().any(|name| !known.contains_key(name)) {
        return Err("managed-file: unknown managed file in state".into());
    }
    let mut owned = previous.files.clone();
    owned.extend(desired.clone());
    check_reserved_skill(root, NATIVE_SKILL, &owned)?;
    for (_, _, prefix) in AGENT_TARGETS {
        if owned
            .keys()
            .any(|name| name.starts_with(&format!("{prefix}/")))
        {
            check_reserved_skill(root, prefix, &owned)?;
        }
    }
    let mut changes = BTreeMap::new();
    let mut removals = BTreeSet::new();
    for (name, content) in &desired {
        let existing = read(root, name)?;
        let old = previous.files.get(name).map(String::as_str);
        let next = if is_guideline(name) {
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
    for (name, old) in &previous.files {
        if desired.contains_key(name) {
            continue;
        }
        let current = read(root, name)?
            .ok_or_else(|| format!("managed-file: {name}: managed file deleted"))?;
        let remaining = if is_guideline(name) {
            agents(&current, Some(old), "")?
        } else if current == *old {
            String::new()
        } else {
            return Err(format!(
                "managed-file: {name}: refusing to remove edited content"
            ));
        };
        if remaining.is_empty() {
            removals.insert(name.clone());
        } else {
            changes.insert(name.clone(), remaining);
        }
    }
    let state = serde_json::to_string_pretty(&State { files: desired })
        .map_err(|error| error.to_string())?
        + "\n";
    if previous_state.as_deref() != Some(&state) {
        changes.insert(STATE.to_owned(), state);
    }
    if command == "doctor" && (!changes.is_empty() || !removals.is_empty()) {
        let paths: Vec<_> = changes.keys().chain(removals.iter()).cloned().collect();
        return Err(format!(
            "managed-file: missing or outdated: {}",
            paths.join(", ")
        ));
    }
    for name in changes.keys() {
        println!("{} {name}", if dry_run { "would update" } else { "update" });
    }
    for name in &removals {
        println!("{} {name}", if dry_run { "would remove" } else { "remove" });
    }
    if command != "doctor" && !dry_run {
        for (name, content) in changes.iter().filter(|(name, _)| name.as_str() != STATE) {
            atomic_write(root, name, content)?;
        }
        for name in &removals {
            fs::remove_file(safe_path(root, name)?).map_err(|error| error.to_string())?;
        }
        for (_, _, prefix) in AGENT_TARGETS {
            if removals
                .iter()
                .any(|name| name.starts_with(&format!("{prefix}/")))
            {
                for directory in [format!("{prefix}/references"), prefix.to_owned()] {
                    fs::remove_dir(safe_path(root, &directory)?)
                        .map_err(|error| error.to_string())?;
                }
            }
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
    fn scaffold_previews_native_locality_without_required_implementation_shape() {
        let output: serde_json::Value =
            serde_json::from_str(&scaffold("application", Some("billing")).unwrap()).unwrap();
        assert!(
            output["cargo_metadata"]
                .as_str()
                .unwrap()
                .contains("schema = 2")
        );
        assert!(output["files"]["src/features/billing/api.rs"].is_string());
        assert!(output["files"]["src/features/billing/actions.rs"].is_null());
        assert!(scaffold("feature", Some("billing")).is_err());
        assert!(scaffold("package", None).is_ok());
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
        let agents = fs::read_to_string(root.0.join("AGENTS.md")).unwrap();
        assert!(agents.starts_with("# User instructions\n"));
        assert!(agents.contains("Laravel-native first"));
        assert!(agents.contains(GUIDANCE));
        assert_eq!(
            fs::read_to_string(
                root.0
                    .join(".agents/skills/dune-development/references/laravel-native-first.md")
            )
            .unwrap(),
            LARAVEL_NATIVE_FIRST
        );
        assert!(
            fs::read_to_string(root.0.join(STATE))
                .unwrap()
                .contains("references/laravel-native-first.md")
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
    fn consumer_ci_and_quality_files_are_never_managed() {
        let root = TestRoot::new();
        fs::create_dir_all(root.0.join(".github/workflows")).unwrap();
        fs::create_dir_all(root.0.join(".dune")).unwrap();
        let workflow = root.0.join(".github/workflows/dune.yml");
        let quality = root.0.join("clippy.toml");
        fs::write(&workflow, "consumer workflow").unwrap();
        fs::write(&quality, "consumer quality").unwrap();
        fs::write(
            root.0.join(CONFIG),
            r#"{"agents":["claude_code","cursor"]}"#,
        )
        .unwrap();
        manage(&root.0, "install", true).unwrap();
        manage(&root.0, "install", false).unwrap();
        manage(&root.0, "sync", false).unwrap();
        manage(&root.0, "doctor", false).unwrap();
        assert_eq!(fs::read_to_string(workflow).unwrap(), "consumer workflow");
        assert_eq!(fs::read_to_string(quality).unwrap(), "consumer quality");
    }

    #[test]
    fn installs_laravel_native_first_reference_for_every_agent_target() {
        let root = TestRoot::new();
        fs::create_dir_all(root.0.join(".dune")).unwrap();
        fs::write(
            root.0.join(CONFIG),
            r#"{"agents":["claude_code","cursor","copilot"]}"#,
        )
        .unwrap();
        manage(&root.0, "install", false).unwrap();
        for guideline in ["AGENTS.md", "CLAUDE.md", ".github/copilot-instructions.md"] {
            let content = fs::read_to_string(root.0.join(guideline)).unwrap();
            assert!(content.contains("Laravel-native first"), "{guideline}");
            assert!(content.contains("laravel-native-first.md"), "{guideline}");
        }
        for (_, _, prefix) in AGENT_TARGETS {
            let reference = root
                .0
                .join(prefix)
                .join("references/laravel-native-first.md");
            assert_eq!(fs::read_to_string(reference).unwrap(), LARAVEL_NATIVE_FIRST);
        }
    }

    #[test]
    fn sync_upgrades_existing_managed_state_with_laravel_native_first_reference() {
        let root = TestRoot::new();
        manage(&root.0, "install", false).unwrap();
        let reference = root
            .0
            .join(".agents/skills/dune-development/references/laravel-native-first.md");
        fs::remove_file(&reference).unwrap();
        let state_path = root.0.join(STATE);
        let mut state: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&state_path).unwrap()).unwrap();
        state["files"]
            .as_object_mut()
            .unwrap()
            .remove(".agents/skills/dune-development/references/laravel-native-first.md");
        fs::write(
            &state_path,
            format!("{}\n", serde_json::to_string_pretty(&state).unwrap()),
        )
        .unwrap();
        let error = manage(&root.0, "doctor", false).unwrap_err();
        assert!(
            error.contains("references/laravel-native-first.md"),
            "{error}"
        );
        manage(&root.0, "sync", false).unwrap();
        assert_eq!(
            fs::read_to_string(&reference).unwrap(),
            LARAVEL_NATIVE_FIRST
        );
        manage(&root.0, "doctor", false).unwrap();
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
