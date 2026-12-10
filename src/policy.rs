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
    #[serde(default)]
    metadata: Value,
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

    pub fn dependency(&self, package: &Package, alias: &str) -> Option<&Package> {
        let node = self
            .resolve
            .as_ref()?
            .nodes
            .iter()
            .find(|node| node.id == package.id)?;
        let mut edges = node
            .deps
            .iter()
            .filter(|edge| edge.production() && edge.name == alias);
        let edge = edges.next()?;
        if edges.next().is_some() {
            return None;
        }
        self.packages.iter().find(|target| target.id == edge.pkg)
    }

    pub fn native_aliases(&self, package: &Package) -> BTreeSet<String> {
        self.resolve
            .as_ref()
            .and_then(|resolve| resolve.nodes.iter().find(|node| node.id == package.id))
            .into_iter()
            .flat_map(|node| &node.deps)
            .filter(|edge| {
                edge.production()
                    && self
                        .packages
                        .iter()
                        .any(|target| target.id == edge.pkg && target.name == "laravel-rust")
            })
            .map(|edge| edge.name.clone())
            .collect()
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
    Application,
    Package,
    Tooling,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    schema: u32,
    role: Role,
    #[serde(default)]
    owns: Vec<String>,
    #[serde(default)]
    features: BTreeMap<String, Feature>,
    #[serde(default)]
    generated_sources: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Feature {
    #[serde(default)]
    owns: Vec<String>,
    #[serde(default)]
    exports: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Workspace {
    #[serde(default)]
    domains: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Serialize)]
pub struct DependencyBoundary {
    package: String,
    dependency: String,
    alias: String,
    production: bool,
    local: bool,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Ownership {
    pub resource: String,
    pub feature: String,
    pub package: String,
    pub domain: String,
    pub manifest: String,
    #[serde(skip)]
    pub package_id: String,
}

#[derive(Default)]
pub struct Catalog {
    manifests: BTreeMap<String, Manifest>,
    resources: BTreeMap<(String, String), Ownership>,
    domains: BTreeMap<String, BTreeSet<String>>,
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

fn coordinate(metadata: &Metadata, package: &Package) -> Option<String> {
    let path = crate::paths::relative_to(&metadata.workspace_root, package.manifest_path.parent()?)
        .ok()?;
    Some(if path.as_os_str().is_empty() {
        ".".into()
    } else {
        path.to_string_lossy().replace('\\', "/")
    })
}

impl Catalog {
    pub fn build(metadata: &Metadata) -> (Self, Vec<String>) {
        let mut catalog = Self::default();
        let mut findings = Vec::new();
        let mut coordinates = BTreeMap::new();
        for package in metadata.members() {
            let Some(directory) = coordinate(metadata, package) else {
                findings.push(format!(
                    "manifest: {}: package outside workspace",
                    package.name
                ));
                continue;
            };
            if coordinates.insert(directory, package.id.clone()).is_some() {
                findings.push(format!(
                    "manifest: {}: duplicate workspace coordinate",
                    package.name
                ));
            }
            let manifest: Manifest = match serde_json::from_value(package.metadata["dune"].clone())
            {
                Ok(manifest) => manifest,
                Err(error) => {
                    findings.push(format!("manifest: {}: {error}", package.name));
                    continue;
                }
            };
            if manifest.schema != 2 {
                findings.push(format!("manifest: {}: expected schema 2", package.name));
            }
            if manifest.role == Role::Tooling
                && (!manifest.features.is_empty() || !manifest.owns.is_empty())
            {
                findings.push(format!(
                    "manifest: {}: tooling cannot own runtime resources",
                    package.name
                ));
            }
            if !manifest.features.is_empty() && !manifest.owns.is_empty() {
                findings.push(format!(
                    "manifest: {}: focused and modular resource declarations overlap",
                    package.name
                ));
            }
            let generated: BTreeSet<_> = manifest.generated_sources.iter().collect();
            let build = package
                .targets
                .iter()
                .any(|target| target.kind.iter().any(|kind| kind == "custom-build"));
            if generated.len() != manifest.generated_sources.len()
                || !generated.is_empty() && !build
                || generated.iter().any(|name| {
                    let path = Path::new(name);
                    path.extension().is_none_or(|extension| extension != "rs")
                        || path
                            .components()
                            .any(|component| !matches!(component, std::path::Component::Normal(_)))
                })
            {
                findings.push(format!("source-safety: {}: generated_sources require unique contained .rs paths and an actual Cargo build target", package.name));
            }
            for (name, feature) in &manifest.features {
                if !valid_name(name) || syn::parse_str::<syn::Ident>(name).is_err() {
                    findings.push(format!(
                        "manifest: {}: invalid feature {name}",
                        package.name
                    ));
                    continue;
                }
                let mut seen = BTreeSet::new();
                for export in &feature.exports {
                    let relative = Path::new(export);
                    let valid = relative.extension().is_some_and(|ext| ext == "rs")
                        && relative
                            .components()
                            .all(|component| matches!(component, std::path::Component::Normal(_)))
                        && seen.insert(export);
                    let exists = package
                        .manifest_path
                        .parent()
                        .and_then(|root| {
                            crate::paths::within(
                                root,
                                &Path::new("src/features").join(name).join(relative),
                            )
                            .ok()
                        })
                        .is_some_and(|path| path.is_file());
                    if !valid || !exists {
                        findings.push(format!(
                            "manifest: {}: invalid or missing export {name}/{export}",
                            package.name
                        ));
                    }
                }
            }
            catalog.manifests.insert(package.id.clone(), manifest);
        }
        let workspace: Workspace = if metadata.metadata["dune"].is_null() {
            Workspace::default()
        } else {
            match serde_json::from_value(metadata.metadata["dune"].clone()) {
                Ok(workspace) => workspace,
                Err(error) => {
                    findings.push(format!("manifest: workspace: {error}"));
                    Workspace::default()
                }
            }
        };
        if workspace.domains.is_empty() {
            for package in metadata.members() {
                catalog
                    .domains
                    .entry(package.id.clone())
                    .or_default()
                    .insert("workspace".into());
            }
        } else {
            for (domain, members) in workspace.domains {
                if !valid_name(&domain) || members.is_empty() {
                    findings.push(format!("manifest: invalid deployment domain {domain}"));
                }
                let mut seen = BTreeSet::new();
                for member in members {
                    if !seen.insert(member.clone()) {
                        findings.push(format!("manifest: duplicate member {member} in {domain}"));
                    }
                    if let Some(id) = coordinates.get(&member) {
                        catalog
                            .domains
                            .entry(id.clone())
                            .or_default()
                            .insert(domain.clone());
                    } else {
                        findings.push(format!(
                            "manifest: unknown domain member {member} in {domain}"
                        ));
                    }
                }
            }
        }
        for package in metadata.members() {
            let Some(manifest) = catalog.manifests.get(&package.id) else {
                continue;
            };
            if manifest.role == Role::Tooling {
                continue;
            }
            let Some(domains) = catalog.domains.get(&package.id) else {
                findings.push(format!(
                    "manifest: {}: missing deployment domain",
                    package.name
                ));
                continue;
            };
            let declarations: Vec<_> = if manifest.features.is_empty() {
                vec![(package.name.as_str(), &manifest.owns)]
            } else {
                manifest
                    .features
                    .iter()
                    .map(|(name, feature)| (name.as_str(), &feature.owns))
                    .collect()
            };
            for (feature, owns) in declarations {
                for resource in owns {
                    if !valid_resource(resource) {
                        findings.push(format!(
                            "resource-owner: {}: invalid resource {resource}",
                            package.name
                        ));
                        continue;
                    }
                    for domain in domains {
                        let key = (domain.clone(), resource.clone());
                        let owner = Ownership {
                            resource: resource.clone(),
                            domain: domain.clone(),
                            feature: feature.into(),
                            package: package.name.clone(),
                            package_id: package.id.clone(),
                            manifest: format!(
                                "{}/Cargo.toml",
                                coordinate(metadata, package).unwrap_or_default()
                            )
                            .trim_start_matches("./")
                            .into(),
                        };
                        if let Some(previous) = catalog.resources.get(&key) {
                            findings.push(format!(
                                "resource-owner: {domain}: {resource}: {}::{} and {}::{feature}",
                                previous.package, previous.feature, package.name
                            ));
                        } else {
                            catalog.resources.insert(key, owner);
                        }
                    }
                }
            }
        }
        (catalog, findings)
    }

    pub fn runtime_governed(&self, package: &Package) -> bool {
        self.manifests
            .get(&package.id)
            .is_some_and(|manifest| manifest.role != Role::Tooling)
    }

    pub fn generated_sources(&self, package: &Package) -> &[String] {
        self.manifests
            .get(&package.id)
            .map_or(&[], |manifest| manifest.generated_sources.as_slice())
    }

    pub fn local_features(&self, package: &Package) -> Option<Vec<&str>> {
        let manifest = self.manifests.get(&package.id)?;
        Some(manifest.features.keys().map(String::as_str).collect())
    }

    pub fn exported(&self, package: &Package, feature: &str, path: &str) -> bool {
        path == "api.rs"
            || path.starts_with("api/")
            || self
                .manifests
                .get(&package.id)
                .and_then(|manifest| manifest.features.get(feature))
                .is_some_and(|declaration| declaration.exports.iter().any(|export| export == path))
    }

    pub(crate) fn caller_feature(&self, package: &Package, file: &Path) -> Option<String> {
        let manifest = self.manifests.get(&package.id)?;
        if manifest.role == Role::Tooling {
            return None;
        }
        if manifest.features.is_empty() {
            return Some(package.name.clone());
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

    pub fn owners(&self, package: &Package, resource: &str) -> Vec<&Ownership> {
        self.inventory(Some(resource))
            .into_iter()
            .filter(|owner| {
                self.domains
                    .get(&package.id)
                    .is_some_and(|domains| domains.contains(&owner.domain))
            })
            .collect()
    }

    pub fn domains(&self, package: &Package) -> BTreeSet<String> {
        self.domains.get(&package.id).cloned().unwrap_or_default()
    }

    pub fn inventory_report(&self, metadata: &Metadata, resource: Option<&str>) -> Value {
        let members: Vec<_> = metadata.members().map(|package| serde_json::json!({
            "package":package.name, "path":coordinate(metadata,package), "domains":self.domains(package),
            "features":self.local_features(package), "targets":package.targets.iter().map(|target| &target.name).collect::<Vec<_>>()
        })).collect();
        let owners = self.inventory(resource);
        serde_json::json!({"schema":2,"members":members,"resource":resource,"owners":owners,"status":if resource.is_some() && owners.is_empty() {"undeclared"} else {"declared"}})
    }

    pub fn context(&self, metadata: &Metadata, relative: &str) -> Result<Value, String> {
        let path = crate::paths::within(
            &metadata.workspace_root,
            Path::new(if relative == "." { "" } else { relative }),
        )?;
        if !path.exists() {
            return Err("context path does not exist".into());
        }
        let package = metadata
            .members()
            .filter(|package| {
                package
                    .manifest_path
                    .parent()
                    .is_some_and(|root| crate::paths::relative_to(root, &path).is_ok())
            })
            .max_by_key(|package| package.manifest_path.components().count())
            .ok_or("no workspace member for path")?;
        let feature = self
            .caller_feature(package, &path)
            .ok_or("path does not identify a declared feature or focused package")?;
        let manifest = self
            .manifests
            .get(&package.id)
            .ok_or("missing member metadata")?;
        let exports = manifest.features.get(&feature).map(|value| &value.exports);
        let resources: Vec<_> = self
            .inventory(None)
            .into_iter()
            .filter(|owner| owner.package_id == package.id && owner.feature == feature)
            .collect();
        let dependencies: Vec<_> = self
            .dependency_boundaries(metadata)
            .into_iter()
            .filter(|edge| edge.package == package.name)
            .collect();
        Ok(
            serde_json::json!({"schema":2,"package":package.name,"member":coordinate(metadata,package),"feature":feature,"domains":self.domains(package),"resources":resources,"explicit_exports":exports,"dependencies":dependencies,"public_convention":"api.rs or api/ for modular features; normal crate exports for focused packages"}),
        )
    }

    pub fn dependency_boundaries(&self, metadata: &Metadata) -> Vec<DependencyBoundary> {
        let Some(resolve) = &metadata.resolve else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        for package in metadata.members() {
            if let Some(node) = resolve.nodes.iter().find(|node| node.id == package.id) {
                for edge in &node.deps {
                    if let Some(target) = metadata
                        .packages
                        .iter()
                        .find(|target| target.id == edge.pkg)
                    {
                        rows.push(DependencyBoundary {
                            package: package.name.clone(),
                            dependency: target.name.clone(),
                            alias: edge.name.clone(),
                            production: edge.production(),
                            local: metadata.workspace_members.contains(&target.id),
                        });
                    }
                }
            }
        }
        rows.sort_by(|a, b| {
            (&a.package, &a.dependency, &a.alias).cmp(&(&b.package, &b.dependency, &b.alias))
        });
        rows
    }

    pub fn edges(&self, metadata: &Metadata) -> Vec<String> {
        let mut findings = Vec::new();
        let Some(resolve) = &metadata.resolve else {
            return vec!["manifest: missing resolved dependency graph".into()];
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
            if from.role == Role::Tooling {
                continue;
            }
            let mut seen = BTreeSet::new();
            let mut pending = vec![package.id.as_str()];
            while let Some(id) = pending.pop() {
                if !seen.insert(id) {
                    continue;
                }
                if id != package.id {
                    if self
                        .manifests
                        .get(id)
                        .is_some_and(|manifest| manifest.role != Role::Tooling)
                        && self
                            .domains
                            .get(&package.id)
                            .zip(self.domains.get(id))
                            .is_some_and(|(from, to)| !from.is_subset(to))
                    {
                        findings.push(format!("deployment-domain: {} reaches {id} outside a declared deployment domain", package.name));
                    }
                    if self
                        .manifests
                        .get(id)
                        .is_some_and(|manifest| manifest.role == Role::Tooling)
                        || packages
                            .get(id)
                            .is_some_and(|target| target.name == "aiarmada-dune")
                    {
                        findings.push(format!("development-only: {} reaches {id}", package.name));
                    }
                    if from.role == Role::Package
                        && self
                            .manifests
                            .get(id)
                            .is_some_and(|manifest| manifest.role == Role::Application)
                    {
                        findings.push(format!("package-host: {} reaches {id}", package.name));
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
                        "manifest: {}: missing graph node {id}",
                        package.name
                    ));
                }
            }
        }
        findings
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn workspace(domains: Value) -> Metadata {
        let root = std::env::temp_dir();
        serde_json::from_value(json!({
            "workspace_root":root, "build_directory":root.join("target"),
            "workspace_members":["a","b"], "metadata":{"dune":domains},
            "packages":[
                {"id":"a","name":"a","manifest_path":root.join("a/Cargo.toml"),"targets":[],"metadata":{"dune":{"schema":2,"role":"application","owns":["table:invoices"]}}},
                {"id":"b","name":"b","manifest_path":root.join("b/Cargo.toml"),"targets":[],"metadata":{"dune":{"schema":2,"role":"application","owns":["table:invoices"]}}}
            ],
            "resolve":{"nodes":[{"id":"a","deps":[]},{"id":"b","deps":[]}]}
        })).unwrap()
    }

    #[test]
    fn duplicate_ownership_is_deployment_scoped() {
        let (_, findings) = Catalog::build(&workspace(json!({})));
        assert!(
            findings
                .iter()
                .any(|finding| finding.starts_with("resource-owner:"))
        );
        let metadata = workspace(json!({"domains":{"first":["a"],"second":["b"]}}));
        let (catalog, findings) = Catalog::build(&metadata);
        assert!(findings.is_empty(), "{findings:?}");
        assert_eq!(catalog.inventory(Some("table:invoices")).len(), 2);
        assert_eq!(
            catalog
                .owners(metadata.members().next().unwrap(), "table:invoices")
                .len(),
            1
        );
        let (_, findings) =
            Catalog::build(&workspace(json!({"domains":{"first":["a","missing"]}})));
        assert!(!findings.is_empty());
    }

    #[test]
    fn a_production_dependency_must_share_each_deployment_domain() {
        let mut metadata = workspace(json!({"domains":{"first":["a"],"second":["b"]}}));
        metadata.packages[1].metadata["dune"]["role"] = json!("package");
        metadata.packages[1].metadata["dune"]["owns"] = json!([]);
        metadata.resolve.as_mut().unwrap().nodes[0].deps.push(Edge {
            pkg: "b".into(),
            name: "shared".into(),
            dep_kinds: vec![],
        });
        let (catalog, _) = Catalog::build(&metadata);
        assert!(
            catalog
                .edges(&metadata)
                .iter()
                .any(|finding| finding.starts_with("deployment-domain:"))
        );
        metadata.metadata["dune"]["domains"]["first"] = json!(["a", "b"]);
        let (catalog, findings) = Catalog::build(&metadata);
        assert!(findings.is_empty());
        assert!(catalog.edges(&metadata).is_empty());
        assert_eq!(catalog.domains(&metadata.packages[1]).len(), 2);
        assert_eq!(
            metadata
                .dependency(&metadata.packages[0], "shared")
                .unwrap()
                .id,
            "b"
        );
    }

    #[test]
    fn obsolete_metadata_is_rejected_without_compatibility_parser() {
        let mut metadata = workspace(json!({}));
        metadata.packages[0].metadata["dune"]["writers"] = json!(["old"]);
        let (_, findings) = Catalog::build(&metadata);
        assert!(
            findings
                .iter()
                .any(|finding| finding.contains("unknown field"))
        );
    }

    #[test]
    fn production_graph_rejects_tooling_and_package_to_host_not_native_packages() {
        let mut metadata = workspace(json!({"domains":{"first":["a","b"]}}));
        metadata.packages[1].metadata["dune"]["owns"] = json!([]);
        metadata.packages[0].metadata["dune"]["role"] = json!("package");
        metadata.resolve.as_mut().unwrap().nodes[0].deps.push(Edge {
            pkg: "b".into(),
            name: "b".into(),
            dep_kinds: vec![],
        });
        let (catalog, findings) = Catalog::build(&metadata);
        assert!(findings.is_empty());
        assert!(
            catalog
                .edges(&metadata)
                .iter()
                .any(|finding| finding.starts_with("package-host:"))
        );
        metadata.packages[1].metadata["dune"]["role"] = json!("package");
        let (catalog, _) = Catalog::build(&metadata);
        assert!(catalog.edges(&metadata).is_empty());
        metadata.packages[1].metadata["dune"]["role"] = json!("tooling");
        metadata.packages[1].metadata["dune"]["owns"] = json!([]);
        let (catalog, _) = Catalog::build(&metadata);
        assert!(
            catalog
                .edges(&metadata)
                .iter()
                .any(|finding| finding.starts_with("development-only:"))
        );
    }
}
