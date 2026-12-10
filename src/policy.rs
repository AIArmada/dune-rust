use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, Deserialize)]
pub struct Metadata {
    pub packages: Vec<Package>,
    pub workspace_members: BTreeSet<String>,
    pub workspace_root: PathBuf,
    pub build_directory: PathBuf,
    resolve: Option<Resolve>,
}

#[derive(Debug, Deserialize)]
pub struct Package {
    pub id: String,
    pub name: String,
    source: Option<String>,
    pub manifest_path: PathBuf,
    pub targets: Vec<Target>,
    metadata: Value,
}

#[derive(Debug, Deserialize)]
pub struct Target {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub test: bool,
    #[serde(default)]
    pub doctest: bool,
    pub kind: Vec<String>,
    pub src_path: PathBuf,
}

#[derive(Debug, Deserialize)]
struct Resolve {
    nodes: Vec<Node>,
}

#[derive(Debug, Deserialize)]
struct Node {
    id: String,
    deps: Vec<Edge>,
}

#[derive(Debug, Deserialize)]
struct Edge {
    pkg: String,
    #[serde(default)]
    name: String,
    dep_kinds: Vec<Kind>,
}

#[derive(Debug, Deserialize)]
struct Kind {
    kind: Option<String>,
}

impl Edge {
    fn production(&self) -> bool {
        self.dep_kinds.is_empty()
            || self
                .dep_kinds
                .iter()
                .any(|kind| kind.kind.as_deref() != Some("dev"))
    }
}

impl Metadata {
    pub fn load(manifest: &Path) -> Result<Self, String> {
        let output = Command::new("cargo")
            .args([
                "metadata",
                "--format-version",
                "1",
                "--all-features",
                "--locked",
                "--manifest-path",
            ])
            .arg(manifest)
            .current_dir(manifest.parent().ok_or("manifest has no parent")?)
            .output()
            .map_err(|error| format!("cargo metadata: {error}"))?;
        if !output.status.success() {
            return Err(crate::evidence::process_detail("cargo metadata", &output));
        }
        let metadata: Self = serde_json::from_slice(&output.stdout)
            .map_err(|error| format!("cargo metadata: {error}"))?;
        if metadata.resolve.is_none() {
            return Err("cargo metadata did not return a resolved graph".to_owned());
        }
        Ok(metadata)
    }

    pub fn members(&self) -> impl Iterator<Item = &Package> {
        self.packages
            .iter()
            .filter(|package| self.workspace_members.contains(&package.id))
    }
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum Role {
    Shared,
    Api,
    Feature,
    Adapter,
    Composition,
    Application,
    Package,
    Tooling,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    role: Role,
    feature: Option<String>,
    #[serde(default)]
    owns: Vec<String>,
    #[serde(default)]
    features: BTreeMap<String, Feature>,
    #[serde(default)]
    writers: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    dependencies: BTreeMap<String, DependencyClass>,
    #[serde(default)]
    build_script: bool,
    #[serde(default)]
    generated_sources: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Feature {
    owns: Vec<String>,
    #[serde(default)]
    writers: BTreeMap<String, Vec<String>>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum DependencyClass {
    Framework,
    Pure,
    Adapter,
    Macro,
    Build,
}

#[derive(Debug, Serialize)]
pub struct DependencyBoundary {
    package: String,
    dependency: String,
    alias: String,
    kinds: Vec<String>,
    class: Option<DependencyClass>,
    proc_macro: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Ownership {
    resource: String,
    pub(crate) feature: String,
    pub(crate) package: String,
    #[serde(skip)]
    pub(crate) package_id: String,
    writers: Vec<String>,
}

#[derive(Default)]
pub struct Catalog {
    manifests: BTreeMap<String, Manifest>,
    resources: BTreeMap<String, Ownership>,
}

pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.as_bytes()[0].is_ascii_lowercase()
        && name.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_'
        })
}

fn valid_resource(resource: &str) -> bool {
    resource.split_once(':').is_some_and(|(kind, name)| {
        matches!(kind, "table" | "store" | "redis-key" | "redis-prefix") && valid_name(name)
    })
}

fn validate_writer(
    package: &Package,
    feature: &str,
    local: bool,
    writer: &str,
) -> Result<(), String> {
    let (path, function) = writer
        .split_once('#')
        .ok_or("expected package-relative file.rs#function")?;
    if syn::parse_str::<syn::Ident>(function).is_err() {
        return Err("invalid writer function identifier".into());
    }
    let prefix = if local {
        format!("src/features/{feature}/")
    } else {
        "src/".into()
    };
    let tail = path
        .strip_prefix(&prefix)
        .ok_or("writer must belong to its own feature")?;
    if !tail.ends_with(".rs")
        || !(matches!(tail, "actions.rs" | "persistence.rs")
            || tail.starts_with("actions/")
            || tail.starts_with("persistence/"))
    {
        return Err("writer must be in actions or persistence".into());
    }
    let root = package
        .manifest_path
        .parent()
        .ok_or("missing package root")?;
    let full = crate::paths::within(root, Path::new(path))?;
    let file = syn::parse_file(&std::fs::read_to_string(full).map_err(|error| error.to_string())?)
        .map_err(|error| error.to_string())?;
    let count = file
        .items
        .iter()
        .filter(|item| matches!(item, syn::Item::Fn(item) if item.sig.ident == function))
        .count();
    if count != 1 {
        return Err("writer must identify exactly one top-level function".into());
    }
    Ok(())
}

fn permitted(from: &Manifest, to: &Manifest) -> bool {
    match from.role {
        Role::Shared => to.role == Role::Shared,
        Role::Api | Role::Feature | Role::Adapter => matches!(to.role, Role::Shared | Role::Api),
        Role::Composition => matches!(
            to.role,
            Role::Shared | Role::Api | Role::Feature | Role::Adapter
        ),
        Role::Application => matches!(
            to.role,
            Role::Shared | Role::Api | Role::Feature | Role::Adapter | Role::Package
        ),
        Role::Package => matches!(to.role, Role::Shared | Role::Api | Role::Package),
        Role::Tooling => matches!(to.role, Role::Shared | Role::Tooling),
    }
}

impl Catalog {
    pub fn build(metadata: &Metadata) -> (Self, Vec<String>) {
        let mut catalog = Self::default();
        let mut findings = Vec::new();
        let mut identities = BTreeSet::new();
        let mut members: Vec<_> = metadata.members().collect();
        members.sort_by(|left, right| left.id.cmp(&right.id));
        for package in members {
            let manifest: Manifest = match serde_json::from_value(package.metadata["dune"].clone())
            {
                Ok(manifest) => manifest,
                Err(error) => {
                    findings.push(format!("manifest: {}: {error}", package.name));
                    continue;
                }
            };
            let actual_build = package
                .targets
                .iter()
                .any(|target| target.kind.iter().any(|kind| kind == "custom-build"));
            if actual_build != manifest.build_script {
                findings.push(format!("dependency-class: {}: declare build_script = true exactly when Cargo has a build script", package.name));
            }
            let generated: BTreeSet<_> = manifest.generated_sources.iter().collect();
            if generated.len() != manifest.generated_sources.len()
                || !generated.is_empty() && !manifest.build_script
                || generated.iter().any(|name| {
                    let path = Path::new(name);
                    path.extension().is_none_or(|extension| extension != "rs")
                        || path
                            .components()
                            .any(|component| !matches!(component, std::path::Component::Normal(_)))
                })
            {
                findings.push(format!("source-safety: {}: generated_sources require unique contained .rs paths and a declared build script", package.name));
            }
            if manifest.schema != 1 {
                findings.push(format!("manifest: {}: unsupported schema", package.name));
            }
            let feature_role = matches!(manifest.role, Role::Api | Role::Feature);
            if feature_role != manifest.feature.is_some()
                || manifest
                    .feature
                    .as_deref()
                    .is_some_and(|name| !valid_name(name))
            {
                findings.push(format!("manifest: {}: api and feature require a valid feature identity; other roles must omit it", package.name));
            }
            if let Some(feature) = &manifest.feature
                && !identities.insert((format!("{:?}", manifest.role), feature.clone()))
            {
                findings.push(format!(
                    "manifest: {}: duplicate {:?} for {feature}",
                    package.name, manifest.role
                ));
            }
            if manifest.role != Role::Feature && !manifest.owns.is_empty() {
                findings.push(format!(
                    "resource-owner: {}: only feature crates may declare resources",
                    package.name
                ));
            }
            let modular = matches!(manifest.role, Role::Application | Role::Package);
            if !modular && !manifest.features.is_empty() {
                findings.push(format!(
                    "manifest: {}: features map is only for application or package roles",
                    package.name
                ));
            }
            if manifest.role == Role::Feature {
                if let Some(feature) = &manifest.feature {
                    catalog.declare_feature(
                        package,
                        feature,
                        &manifest.owns,
                        &manifest.writers,
                        false,
                        &mut findings,
                    );
                }
            } else if !manifest.writers.is_empty() {
                findings.push(format!(
                    "resource-owner: {}: crate-level writers require feature role",
                    package.name
                ));
            }
            for (feature, declaration) in &manifest.features {
                if !valid_name(feature) {
                    findings.push(format!(
                        "manifest: {}: invalid feature {feature}",
                        package.name
                    ));
                }
                catalog.declare_feature(
                    package,
                    feature,
                    &declaration.owns,
                    &declaration.writers,
                    true,
                    &mut findings,
                );
            }
            catalog.manifests.insert(package.id.clone(), manifest);
        }
        for package in metadata.members() {
            if let Some(manifest) = catalog.manifests.get(&package.id)
                && manifest.role == Role::Feature
                && !catalog.manifests.values().any(|candidate| {
                    candidate.role == Role::Api && candidate.feature == manifest.feature
                })
            {
                findings.push(format!(
                    "manifest: {}: feature requires a matching API crate",
                    package.name
                ));
            }
        }
        (catalog, findings)
    }

    fn declare_feature(
        &mut self,
        package: &Package,
        feature: &str,
        owns: &[String],
        writers: &BTreeMap<String, Vec<String>>,
        local: bool,
        findings: &mut Vec<String>,
    ) {
        for resource in writers.keys() {
            if !owns.contains(resource) {
                findings.push(format!(
                    "resource-owner: {}::{feature}: writer declared for unowned {resource}",
                    package.name
                ));
            }
        }
        for resource in owns {
            if !valid_resource(resource) {
                findings.push(format!(
                    "resource-owner: {}: invalid resource {resource}",
                    package.name
                ));
                continue;
            }
            if let Some(previous) = self.resources.get(resource) {
                findings.push(format!(
                    "resource-owner: {resource}: {}::{} and {}::{feature}",
                    previous.package, previous.feature, package.name
                ));
                continue;
            }
            let mut authorized = BTreeSet::new();
            for writer in writers.get(resource).into_iter().flatten() {
                if let Err(error) = validate_writer(package, feature, local, writer) {
                    findings.push(format!("resource-owner: {resource}: {writer}: {error}"));
                    continue;
                }
                if !authorized.insert(writer.clone()) {
                    findings.push(format!(
                        "resource-owner: {resource}: duplicate writer {writer}"
                    ));
                    continue;
                }
            }
            self.resources.insert(
                resource.to_owned(),
                Ownership {
                    resource: resource.to_owned(),
                    feature: feature.to_owned(),
                    package: package.name.clone(),
                    package_id: package.id.clone(),
                    writers: authorized.into_iter().collect(),
                },
            );
        }
    }

    pub fn runtime_governed(&self, package: &Package) -> bool {
        self.manifests
            .get(&package.id)
            .is_some_and(|manifest| manifest.role != Role::Tooling)
    }

    pub fn owns_resource(&self, package: &Package, resource: &str) -> bool {
        self.resources
            .get(resource)
            .is_some_and(|owner| owner.package_id == package.id)
    }

    pub fn writer_allowed(&self, package: &Package, resource: &str, writer: Option<&str>) -> bool {
        writer.is_some_and(|writer| {
            self.resources.get(resource).is_some_and(|owner| {
                owner.package_id == package.id
                    && owner.writers.iter().any(|allowed| allowed == writer)
            })
        })
    }

    pub fn transaction_allowed(&self, package: &Package, writer: Option<&str>) -> bool {
        writer.is_some_and(|writer| {
            let path = writer.split('#').next().unwrap_or_default();
            (path.ends_with("/actions.rs") || path.contains("/actions/"))
                && self.resources.values().any(|owner| {
                    owner.package_id == package.id
                        && owner.writers.iter().any(|allowed| allowed == writer)
                })
        })
    }

    pub fn generated_sources(&self, package: &Package) -> &[String] {
        self.manifests
            .get(&package.id)
            .map_or(&[], |manifest| manifest.generated_sources.as_slice())
    }

    pub fn is_api(&self, package: &Package) -> bool {
        self.manifests
            .get(&package.id)
            .is_some_and(|manifest| manifest.role == Role::Api)
    }

    pub fn dependency_boundaries(
        &self,
        metadata: &Metadata,
    ) -> (Vec<DependencyBoundary>, Vec<String>) {
        let mut rows = Vec::new();
        let mut findings = Vec::new();
        let Some(resolve) = &metadata.resolve else {
            return (
                rows,
                vec!["dependency-class: missing Cargo resolution".into()],
            );
        };
        let nodes: BTreeMap<_, _> = resolve
            .nodes
            .iter()
            .map(|node| (node.id.as_str(), node))
            .collect();
        let packages: BTreeMap<_, _> = metadata
            .packages
            .iter()
            .map(|package| (package.id.as_str(), package))
            .collect();
        for package in metadata.members() {
            let Some(manifest) = self.manifests.get(&package.id) else {
                continue;
            };
            let Some(node) = nodes.get(package.id.as_str()) else {
                continue;
            };
            let mut direct = BTreeSet::new();
            for edge in node
                .deps
                .iter()
                .filter(|edge| edge.production() && !metadata.workspace_members.contains(&edge.pkg))
            {
                let Some(dependency) = packages.get(edge.pkg.as_str()) else {
                    continue;
                };
                if dependency.source.is_none() {
                    continue;
                }
                direct.insert(dependency.name.as_str());
                let class = manifest.dependencies.get(&dependency.name).copied();
                let proc_macro = dependency
                    .targets
                    .iter()
                    .any(|target| target.kind.iter().any(|kind| kind == "proc-macro"));
                let kinds: BTreeSet<_> = edge
                    .dep_kinds
                    .iter()
                    .map(|kind| kind.kind.as_deref().unwrap_or("normal").to_owned())
                    .filter(|kind| kind != "dev")
                    .collect();
                let alias = if edge.name.is_empty() {
                    dependency.name.replace('-', "_")
                } else {
                    edge.name.clone()
                };
                let raw_durable_driver = matches!(
                    dependency.name.as_str(),
                    "sqlx"
                        | "sqlx-core"
                        | "sqlx-postgres"
                        | "sqlx-mysql"
                        | "sqlx-sqlite"
                        | "tokio-postgres"
                        | "postgres"
                        | "deadpool-postgres"
                        | "diesel"
                        | "sea-orm"
                        | "rusqlite"
                        | "mysql"
                        | "mysql_async"
                        | "redis"
                        | "deadpool-redis"
                        | "fred"
                );
                let invalid = match class {
                    _ if raw_durable_driver && manifest.role != Role::Tooling => Some(
                        "direct raw durable driver has no supported ownership proof; use native Laravel APIs",
                    ),
                    None => Some("missing explicit classification"),
                    Some(DependencyClass::Framework) if dependency.name != "laravel-rust" => {
                        Some("framework classification is reserved for laravel-rust")
                    }
                    Some(DependencyClass::Framework)
                        if matches!(manifest.role, Role::Api | Role::Shared) =>
                    {
                        Some("pure API/shared crates cannot depend on Laravel runtime")
                    }
                    Some(DependencyClass::Framework) if alias != "laravel" => {
                        Some("Laravel dependency must use canonical laravel crate name")
                    }
                    Some(kind)
                        if dependency.name == "laravel-rust"
                            && kind != DependencyClass::Framework =>
                    {
                        Some("laravel-rust must be classified as framework")
                    }
                    Some(kind) if proc_macro && kind != DependencyClass::Macro => {
                        Some("direct procedural macro must be classified as macro")
                    }
                    Some(DependencyClass::Macro) if !proc_macro => {
                        Some("macro classification requires a procedural macro target")
                    }
                    Some(DependencyClass::Build)
                        if kinds.iter().any(|kind| kind != "build") || kinds.is_empty() =>
                    {
                        Some("build-only dependency cannot be on a normal production edge")
                    }
                    Some(DependencyClass::Adapter)
                        if !matches!(
                            manifest.role,
                            Role::Adapter | Role::Application | Role::Package | Role::Tooling
                        ) =>
                    {
                        Some(
                            "external SDK dependency belongs in an adapter or application/package host boundary",
                        )
                    }
                    _ => None,
                };
                if let Some(reason) = invalid {
                    findings.push(format!(
                        "dependency-class: {} -> {}: {reason}",
                        package.name, dependency.name
                    ));
                }
                rows.push(DependencyBoundary {
                    package: package.name.clone(),
                    dependency: dependency.name.clone(),
                    alias,
                    kinds: kinds.into_iter().collect(),
                    class,
                    proc_macro,
                });
            }
            for name in manifest.dependencies.keys() {
                if !direct.contains(name.as_str()) {
                    findings.push(format!(
                        "dependency-class: {}: stale or non-production classification {name}",
                        package.name
                    ));
                }
            }
        }
        rows.sort_by(|a, b| {
            (&a.package, &a.dependency, &a.alias).cmp(&(&b.package, &b.dependency, &b.alias))
        });
        (rows, findings)
    }

    pub fn local_features(&self, package: &Package) -> Option<Vec<&str>> {
        let manifest = self.manifests.get(&package.id)?;
        if matches!(manifest.role, Role::Application | Role::Package) {
            Some(manifest.features.keys().map(String::as_str).collect())
        } else {
            None
        }
    }

    #[cfg(feature = "postgres")]
    pub fn table_names(&self) -> Vec<String> {
        self.resources
            .keys()
            .filter_map(|resource| resource.strip_prefix("table:").map(str::to_owned))
            .collect()
    }

    pub(crate) fn caller_feature(&self, package: &Package, file: &Path) -> Option<String> {
        let manifest = self.manifests.get(&package.id)?;
        if manifest.role == Role::Feature {
            return manifest.feature.clone();
        }
        let local = crate::paths::relative_to(package.manifest_path.parent()?, file).ok()?;
        let rest = local.strip_prefix("src/features").ok()?;
        let feature = rest.components().next()?.as_os_str().to_str()?;
        manifest
            .features
            .contains_key(feature)
            .then(|| feature.to_owned())
    }

    pub fn inventory(&self, resource: Option<&str>) -> Vec<&Ownership> {
        self.resources
            .values()
            .filter(|row| resource.is_none_or(|name| row.resource == name))
            .collect()
    }

    pub fn edges(&self, metadata: &Metadata) -> Vec<String> {
        let mut findings = Vec::new();
        let Some(resolve) = &metadata.resolve else {
            return vec!["manifest: missing resolved dependency graph".to_owned()];
        };
        let nodes: BTreeMap<_, _> = resolve
            .nodes
            .iter()
            .map(|node| (node.id.as_str(), node))
            .collect();
        let packages: BTreeMap<_, _> = metadata
            .packages
            .iter()
            .map(|package| (package.id.as_str(), package))
            .collect();
        for package in metadata.members() {
            let Some(from) = self.manifests.get(&package.id) else {
                continue;
            };
            let Some(node) = nodes.get(package.id.as_str()) else {
                findings.push(format!("manifest: {}: missing graph node", package.name));
                continue;
            };
            for edge in node.deps.iter().filter(|edge| edge.production()) {
                if let Some(to) = self.manifests.get(&edge.pkg)
                    && !permitted(from, to)
                {
                    findings.push(format!(
                        "layer-direction: {} -> {}",
                        package.name,
                        packages
                            .get(edge.pkg.as_str())
                            .map_or(edge.pkg.as_str(), |target| target.name.as_str())
                    ));
                }
            }
            if from.role == Role::Tooling {
                continue;
            }
            let mut visited = BTreeSet::new();
            let mut pending = vec![package.id.as_str()];
            while let Some(id) = pending.pop() {
                if !visited.insert(id) {
                    continue;
                }
                if id != package.id
                    && (self
                        .manifests
                        .get(id)
                        .is_some_and(|manifest| manifest.role == Role::Tooling)
                        || packages
                            .get(id)
                            .is_some_and(|target| target.name == "aiarmada-dune"))
                {
                    findings.push(format!("development-only: {} reaches {id}", package.name));
                }
                if !metadata.workspace_members.contains(id)
                    && packages
                        .get(id)
                        .is_some_and(|target| target.source.is_none())
                {
                    findings.push(format!(
                        "dependency-boundary: {} reaches unmanaged local crate {id}",
                        package.name
                    ));
                }
                if let Some(node) = nodes.get(id) {
                    pending.extend(
                        node.deps
                            .iter()
                            .filter(|edge| edge.production())
                            .map(|edge| edge.pkg.as_str()),
                    );
                } else {
                    findings.push(format!(
                        "manifest: {}: unresolved dependency {id}",
                        package.name
                    ));
                }
            }
        }
        findings.extend(self.dependency_boundaries(metadata).1);
        findings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn metadata() -> Metadata {
        serde_json::from_value(json!({
            "workspace_root": "/workspace",
            "build_directory": "/workspace/target",
            "workspace_members": ["api", "billing", "orders", "orders-api"],
            "packages": [
                {"id":"api","name":"billing-api","manifest_path":"/workspace/api/Cargo.toml","targets":[],"metadata":{"dune":{"schema":1,"role":"api","feature":"billing"}}},
                {"id":"billing","name":"billing","manifest_path":"/workspace/billing/Cargo.toml","targets":[],"metadata":{"dune":{"schema":1,"role":"feature","feature":"billing","owns":["table:invoices"]}}},
                {"id":"orders","name":"orders","manifest_path":"/workspace/orders/Cargo.toml","targets":[],"metadata":{"dune":{"schema":1,"role":"feature","feature":"orders","owns":["table:orders"]}}},
                {"id":"orders-api","name":"orders-api","manifest_path":"/workspace/orders-api/Cargo.toml","targets":[],"metadata":{"dune":{"schema":1,"role":"api","feature":"orders"}}}
            ],
            "resolve":{"nodes":[
                {"id":"api","deps":[]},
                {"id":"billing","deps":[{"pkg":"api","dep_kinds":[{"kind":null}]}]},
                {"id":"orders","deps":[{"pkg":"api","dep_kinds":[{"kind":null}]}]},
                {"id":"orders-api","deps":[]}
            ]}
        })).unwrap()
    }

    #[test]
    fn accepts_public_contract_and_resolves_owner() {
        let metadata = metadata();
        let (catalog, findings) = Catalog::build(&metadata);
        assert!(findings.is_empty());
        assert!(catalog.edges(&metadata).is_empty());
        assert_eq!(
            catalog.inventory(Some("table:invoices"))[0].package,
            "billing"
        );
        assert!(catalog.inventory(Some("table:missing")).is_empty());
    }

    #[test]
    fn native_application_and_package_own_resources_without_feature_crates() {
        let mut metadata = metadata();
        metadata.packages[1].metadata["dune"] = json!({
            "schema": 1, "role": "application",
            "features": {"billing": {"owns": ["table:invoices"]}}
        });
        metadata.packages[2].metadata["dune"] = json!({
            "schema": 1, "role": "package",
            "features": {"orders": {"owns": ["table:orders"]}}
        });
        let (catalog, findings) = Catalog::build(&metadata);
        assert!(findings.is_empty());
        assert!(catalog.edges(&metadata).is_empty());
        assert_eq!(
            catalog.inventory(Some("table:invoices"))[0].feature,
            "billing"
        );
        metadata.packages[2].metadata["dune"]["features"]["orders"]["owns"] =
            json!(["table:invoices"]);
        let (_, findings) = Catalog::build(&metadata);
        assert!(
            findings
                .iter()
                .any(|finding| finding.starts_with("resource-owner: table:invoices"))
        );
    }

    #[test]
    fn invalid_writer_is_never_authorized() {
        let mut metadata = metadata();
        let writer = "src/foreign.rs#write";
        metadata.packages[1].metadata["dune"]["writers"] = json!({"table:invoices": [writer]});
        let (catalog, findings) = Catalog::build(&metadata);
        assert!(!findings.is_empty());
        assert!(!catalog.writer_allowed(&metadata.packages[1], "table:invoices", Some(writer)));
        assert!(
            catalog.inventory(Some("table:invoices"))[0]
                .writers
                .is_empty()
        );
    }

    #[test]
    fn rejects_duplicate_resource() {
        let mut metadata = metadata();
        metadata.packages[2].metadata["dune"]["owns"] = json!(["table:invoices"]);
        let (_, findings) = Catalog::build(&metadata);
        assert!(
            findings
                .iter()
                .any(|finding| finding.starts_with("resource-owner: table:invoices"))
        );
    }

    #[test]
    fn rejects_private_feature_edge_even_through_dependency_alias() {
        let mut metadata = metadata();
        metadata.resolve.as_mut().unwrap().nodes[2].deps[0].pkg = "billing".into();
        let (catalog, _) = Catalog::build(&metadata);
        assert_eq!(
            catalog.edges(&metadata),
            ["layer-direction: orders -> billing"]
        );
    }

    #[test]
    fn rejects_excluded_local_crate_on_production_path() {
        let mut metadata = metadata();
        metadata.packages.push(serde_json::from_value(json!({
            "id":"outside","name":"outside","manifest_path":"/outside/Cargo.toml","targets":[],"metadata":null
        })).unwrap());
        let resolve = metadata.resolve.as_mut().unwrap();
        resolve.nodes.push(Node {
            id: "outside".into(),
            deps: vec![],
        });
        resolve.nodes[0].deps.push(Edge {
            pkg: "outside".into(),
            name: "outside".into(),
            dep_kinds: vec![Kind { kind: None }],
        });
        let (catalog, _) = Catalog::build(&metadata);
        assert!(
            catalog
                .edges(&metadata)
                .iter()
                .any(|finding| finding.starts_with("dependency-boundary: orders"))
        );
        metadata.packages.last_mut().unwrap().source =
            Some("registry+https://example.invalid/index".into());
        assert!(
            catalog
                .edges(&metadata)
                .iter()
                .any(|finding| finding.starts_with("dependency-class:"))
        );
        metadata.packages[0].metadata["dune"]["dependencies"] = json!({"outside":"pure"});
        let (catalog, _) = Catalog::build(&metadata);
        assert!(catalog.edges(&metadata).is_empty());
    }

    #[test]
    fn rejects_direct_raw_driver_even_when_declared_as_pure_or_renamed() {
        let mut metadata = metadata();
        metadata.packages.push(
            serde_json::from_value(json!({
                "id":"raw","name":"sqlx","source":"registry+https://example.invalid/index",
                "manifest_path":"/registry/sqlx/Cargo.toml","targets":[],"metadata":null
            }))
            .unwrap(),
        );
        let resolve = metadata.resolve.as_mut().unwrap();
        resolve.nodes.push(Node {
            id: "raw".into(),
            deps: vec![],
        });
        resolve.nodes[1].deps.push(Edge {
            pkg: "raw".into(),
            name: "storage_driver".into(),
            dep_kinds: vec![Kind { kind: None }],
        });
        metadata.packages[1].metadata["dune"]["dependencies"] = json!({"sqlx":"pure"});
        let (catalog, _) = Catalog::build(&metadata);
        assert!(catalog.edges(&metadata).iter().any(|finding| {
            finding.starts_with("dependency-class:") && finding.contains("raw durable driver")
        }));
        metadata.resolve.as_mut().unwrap().nodes[1].deps.pop();
        metadata.packages[1].metadata["dune"]["dependencies"] = json!({});
        assert!(Catalog::build(&metadata).0.edges(&metadata).is_empty());
    }

    #[test]
    fn rejects_transitive_tooling_but_allows_dev_edge() {
        let mut metadata = metadata();
        metadata.packages.push(serde_json::from_value(json!({
            "id":"tool","name":"aiarmada-dune","manifest_path":"/tool/Cargo.toml","targets":[],"metadata":null
        })).unwrap());
        let resolve = metadata.resolve.as_mut().unwrap();
        resolve.nodes.push(Node {
            id: "tool".into(),
            deps: vec![],
        });
        resolve.nodes[0].deps.push(Edge {
            pkg: "tool".into(),
            name: "tool".into(),
            dep_kinds: vec![Kind { kind: None }],
        });
        let (catalog, _) = Catalog::build(&metadata);
        assert!(
            catalog
                .edges(&metadata)
                .iter()
                .any(|finding| finding.starts_with("development-only: orders"))
        );
        metadata.resolve.as_mut().unwrap().nodes[0].deps[0].dep_kinds[0].kind = Some("dev".into());
        assert!(catalog.edges(&metadata).is_empty());
    }
}
