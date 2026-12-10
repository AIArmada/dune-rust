use crate::evidence;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    process::Command,
};

fn visible_line(mut line: &str, comment: &mut bool) -> String {
    let mut visible = String::new();
    loop {
        if *comment {
            if let Some(end) = line.find("-->") {
                *comment = false;
                line = &line[end + 3..];
            } else {
                break;
            }
        } else if let Some(start) = line.find("<!--") {
            visible.push_str(&line[..start]);
            *comment = true;
            line = &line[start + 4..];
        } else {
            visible.push_str(line);
            break;
        }
    }
    visible
}

fn fence_marker(line: &str) -> Option<(char, usize, &str)> {
    let trimmed = line.trim_start_matches(' ');
    if line.len() - trimmed.len() > 3 {
        return None;
    }
    let marker = trimmed.chars().next()?;
    if !matches!(marker, '\u{60}' | '~') {
        return None;
    }
    let count = trimmed.chars().take_while(|value| *value == marker).count();
    (count >= 3).then_some((marker, count, &trimmed[count..]))
}

fn map_sections(source: &str) -> Result<(), String> {
    let mut sections: Vec<(String, Vec<String>)> = Vec::new();
    let mut fence = None;
    let mut comment = false;
    for original in source.lines() {
        if let Some((marker, length)) = fence {
            if fence_marker(original).is_some_and(|(candidate, count, rest)| {
                candidate == marker && count >= length && rest.trim().is_empty()
            }) {
                fence = None;
            } else if let Some((_, lines)) = sections.last_mut()
                && !original.trim().is_empty()
            {
                lines.push(original.trim().to_owned());
            }
            continue;
        }
        let line = visible_line(original, &mut comment);
        let trimmed = line.trim();
        if let Some((marker, length, _)) = fence_marker(&line) {
            fence = Some((marker, length));
            continue;
        }
        if let Some(heading) = line.strip_prefix("## ") {
            sections.push((heading.trim().to_owned(), Vec::new()));
        } else if !trimmed.is_empty()
            && let Some((_, lines)) = sections.last_mut()
        {
            lines.push(trimmed.to_owned());
        }
    }
    if fence.is_some() || comment {
        return Err("unclosed top-level fence or HTML comment".into());
    }
    if sections.len() != 4
        || sections[0].0 != "Sub-features"
        || sections[1].0 != "How to get to it (user POV)"
        || !sections[2]
            .0
            .strip_prefix("Driving it with ")
            .is_some_and(|harness| !harness.trim().is_empty())
        || sections[3].0 != "Gotchas"
    {
        return Err("expected the four canonical H2 sections in order".into());
    }
    if sections.iter().any(|(_, lines)| lines.is_empty()) {
        return Err("feature-map sections must contain visible content".into());
    }
    if sections[2].1.first().map(String::as_str) != Some("Preconditions:")
        || sections[2].1.len() < 2
    {
        return Err(
            "driving section must start with Preconditions: followed by instructions".into(),
        );
    }
    Ok(())
}

pub enum MapError {
    Structural(String),
    Content(Vec<String>),
}

impl std::fmt::Display for MapError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Structural(message) => write!(formatter, "feature-map: {message}"),
            Self::Content(messages) => write!(
                formatter,
                "feature-map: {}",
                messages.join("\nfeature-map: ")
            ),
        }
    }
}

pub fn maps(root: &Path, required: bool) -> Result<(), MapError> {
    let directory = crate::paths::within(root, Path::new("verify/feature-map"))
        .map_err(MapError::Structural)?;
    if !required
        && matches!(fs::symlink_metadata(&directory), Err(error) if error.kind() == std::io::ErrorKind::NotFound)
    {
        return Ok(());
    }
    let mut paths = fs::read_dir(directory)
        .map_err(|error| MapError::Structural(error.to_string()))?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| MapError::Structural(error.to_string()))?;
    paths.sort();
    let mut count = 0;
    let mut violations = Vec::new();
    for path in paths {
        if path.extension().is_none_or(|ext| ext != "md") {
            continue;
        }
        let meta =
            fs::symlink_metadata(&path).map_err(|error| MapError::Structural(error.to_string()))?;
        if !meta.is_file() || crate::paths::is_indirection(&meta) {
            return Err(MapError::Structural(format!(
                "not a regular file: {}",
                path.display()
            )));
        }
        let source =
            fs::read_to_string(&path).map_err(|error| MapError::Structural(error.to_string()))?;
        if let Err(error) = map_sections(&source) {
            violations.push(format!("{}: {error}", path.display()));
        }
        count += 1;
    }
    if count == 0 {
        violations.push("no Markdown maps".into());
    }
    if violations.is_empty() {
        Ok(())
    } else {
        Err(MapError::Content(violations))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Harness {
    schema: u32,
    journeys: BTreeMap<String, Journey>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journey {
    launch: Vec<String>,
    doctor: Vec<String>,
    drive: Vec<String>,
    evidence: Vec<String>,
    cleanup: Vec<String>,
    artifacts: Vec<String>,
}

impl Journey {
    fn stages(&self) -> [(&str, &[String]); 5] {
        [
            ("launch", &self.launch),
            ("doctor", &self.doctor),
            ("drive", &self.drive),
            ("evidence", &self.evidence),
            ("cleanup", &self.cleanup),
        ]
    }

    fn validate(&self, root: &Path, name: &str, dry_run: bool) -> Result<(), String> {
        if name.is_empty()
            || !name
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            return Err("verification journey has an invalid name".into());
        }
        for (stage, argv) in self.stages() {
            if argv.first().is_none_or(|program| program.trim().is_empty())
                || argv.iter().any(|argument| argument.contains('\0'))
            {
                return Err(format!("verification: invalid argv for {stage}"));
            }
        }
        if self.artifacts.is_empty() {
            return Err("verification: journey requires evidence artifacts".into());
        }
        let prefix = format!("verify/evidence/{name}/");
        let mut paths = BTreeSet::new();
        for relative in &self.artifacts {
            if !relative.starts_with(&prefix) || relative == &prefix || !paths.insert(relative) {
                return Err(format!(
                    "verification: invalid or duplicate artifact path {relative}"
                ));
            }
            let path = crate::paths::within(root, Path::new(relative))?;
            if !dry_run && path.exists() {
                return Err(format!(
                    "verification: pre-existing artifact {relative}; use a fresh evidence directory"
                ));
            }
        }
        Ok(())
    }
}

fn stage(root: &Path, name: &str, argv: &[String]) -> Result<(), String> {
    let status = Command::new(&argv[0])
        .env_remove("GITHUB_TOKEN")
        .env_remove("GH_TOKEN")
        .args(&argv[1..])
        .current_dir(root)
        .status()
        .map_err(|error| format!("verification: {name}: {error}"))?;
    if !status.success() {
        return Err(format!("verification: {name}: {status}"));
    }
    Ok(())
}

pub fn journey(root: &Path, name: &str, dry_run: bool) -> Result<(), String> {
    let harness: Harness = serde_json::from_slice(&evidence::read(root, "verify/harness.json")?)
        .map_err(|error| format!("verification: {error}"))?;
    if harness.schema != 1 {
        return Err("verification: unsupported harness schema".into());
    }
    let journey = harness
        .journeys
        .get(name)
        .ok_or("verification: unknown journey")?;
    journey.validate(root, name, dry_run)?;
    if dry_run {
        println!(
            "{}",
            serde_json::to_string_pretty(journey).map_err(|error| error.to_string())?
        );
        return Ok(());
    }
    let mut result = Ok(());
    for (name, argv) in journey.stages().into_iter().take(4) {
        if let Err(error) = stage(root, name, argv) {
            result = Err(error);
            break;
        }
    }
    let cleanup = stage(root, "cleanup", &journey.cleanup);
    match (result, cleanup) {
        (Err(first), Err(second)) => return Err(format!("{first}\n{second}")),
        (Err(error), _) | (_, Err(error)) => return Err(error),
        _ => {}
    }
    for path in &journey.artifacts {
        if evidence::read(root, path)?.is_empty() {
            return Err(format!("verification: empty artifact {path}"));
        }
    }
    Ok(())
}

fn normalize_routes(value: Value) -> Result<Vec<Value>, String> {
    let Value::Array(mut routes) = value else {
        return Err("native route:list output must be a JSON array".into());
    };
    if routes.iter().any(|route| !route.is_object()) {
        return Err("route:list array contains a non-object entry".into());
    }
    routes.sort_by_cached_key(Value::to_string);
    Ok(routes)
}

pub fn snapshot(root: &Path, manifest: &Path, output: &str) -> Result<(), String> {
    let json = evidence::capture(
        Command::new("cargo")
            .args(["run", "--locked", "--manifest-path"])
            .arg(manifest)
            .args(["--", "route:list", "--json", "-v"])
            .current_dir(manifest.parent().ok_or("missing manifest parent")?),
    )?;
    let routes = normalize_routes(
        serde_json::from_str(&json).map_err(|error| format!("route:list: {error}"))?,
    )?;
    evidence::write(
        root,
        output,
        &serde_json::to_vec_pretty(&routes).map_err(|error| error.to_string())?,
    )
}

pub fn compare(root: &Path, before: &str, after: &str) -> Result<(), String> {
    let read = |name: &str| -> Result<Vec<Value>, String> {
        normalize_routes(
            serde_json::from_slice(&evidence::read(root, name)?)
                .map_err(|error| error.to_string())?,
        )
    };
    if read(before)? != read(after)? {
        return Err("route identities or metadata changed".into());
    }
    Ok(())
}

fn normalize_commands(output: &str) -> Result<String, String> {
    if output.contains('\u{1b}') || !output.lines().any(|line| line.trim() == "Commands:") {
        return Err("native console list must contain an uncolored Commands section".into());
    }
    Ok(output
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n")
}

pub fn command_snapshot(root: &Path, manifest: &Path, output: &str) -> Result<(), String> {
    let help = evidence::capture(
        Command::new("cargo")
            .args(["run", "--locked", "--manifest-path"])
            .arg(manifest)
            .args(["--", "list"])
            .env("NO_COLOR", "1")
            .env("COLUMNS", "160")
            .current_dir(manifest.parent().ok_or("missing manifest parent")?),
    )?;
    evidence::write(root, output, normalize_commands(&help)?.as_bytes())
}

pub fn command_compare(root: &Path, before: &str, after: &str) -> Result<(), String> {
    let read = |path: &str| -> Result<String, String> {
        let bytes = evidence::read(root, path)?;
        normalize_commands(&String::from_utf8(bytes).map_err(|error| error.to_string())?)
    };
    if read(before)? != read(after)? {
        return Err("native console command help changed".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "# Billing\n## Sub-features\nIssue invoice\n## How to get to it (user POV)\nOpen billing\n## Driving it with Browser\nPreconditions:\nStart app\n## Gotchas\nUse a test account\n";

    #[test]
    fn validates_canonical_feature_maps_without_counting_hidden_headings() {
        assert!(map_sections(MAP).is_ok());
        let fenced = MAP.replace("Start app", "Start app\n~~~text\n## Fake\n~~~");
        assert!(map_sections(&fenced).is_ok());
        let commented = MAP.replace("Issue invoice", "<!-- hidden\n## Fake\n-->Issue invoice");
        assert!(map_sections(&commented).is_ok());
        assert!(map_sections(&MAP.replace("Issue invoice", "<!-- invisible -->")).is_err());
        assert!(map_sections(&MAP.replace("Preconditions:", "Wrong:")).is_err());
        assert!(map_sections(&MAP.replace("Start app", "~~~rust\nfn main() {}")).is_err());
    }

    #[test]
    fn native_command_snapshot_retains_command_help() {
        let first = "Usage: app\n\nCommands:\n  migrate   Run migrations\n";
        assert_eq!(normalize_commands(first).unwrap(), first);
        assert_ne!(
            normalize_commands(first).unwrap(),
            normalize_commands(&first.replace("migrate", "deploy")).unwrap()
        );
        assert!(normalize_commands("unexpected output").is_err());
    }

    #[test]
    fn route_snapshots_ignore_order_but_not_metadata() {
        let first = normalize_routes(serde_json::json!([{"uri":"/a"},{"uri":"/b"}])).unwrap();
        let second = normalize_routes(serde_json::json!([{"uri":"/b"},{"uri":"/a"}])).unwrap();
        assert_eq!(first, second);
        assert_ne!(
            first,
            normalize_routes(serde_json::json!([{"uri":"/a","method":"POST"},{"uri":"/b"}]))
                .unwrap()
        );
    }

    #[test]
    fn journey_rejects_path_escape_duplicate_artifacts_and_invalid_argv() {
        let mut journey = Journey {
            launch: vec!["true".into()],
            doctor: vec!["true".into()],
            drive: vec!["true".into()],
            evidence: vec!["true".into()],
            cleanup: vec!["true".into()],
            artifacts: vec!["verify/evidence/billing/result.json".into()],
        };
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        assert!(journey.validate(root, "billing", true).is_ok());
        journey
            .artifacts
            .push("verify/evidence/billing/../outside".into());
        assert!(journey.validate(root, "billing", true).is_err());
        journey.artifacts.pop();
        journey.artifacts.push(journey.artifacts[0].clone());
        assert!(journey.validate(root, "billing", true).is_err());
        journey.artifacts.pop();
        journey.cleanup.clear();
        assert!(journey.validate(root, "billing", true).is_err());
    }
}
