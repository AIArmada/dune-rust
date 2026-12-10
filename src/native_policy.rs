use std::collections::BTreeSet;
use syn::{ItemMod, UseTree, visit::Visit};

struct Policy {
    action: bool,
    config: bool,
    host: bool,
    findings: BTreeSet<String>,
}

impl Policy {
    fn path(&mut self, parts: &[String]) {
        let parts: Vec<_> = parts.iter().map(String::as_str).collect();
        if self.action
            && matches!(
                parts.as_slice(),
                ["laravel", "resolve" | "container"] | ["laravel", "container", "resolve"]
            )
        {
            self.findings.insert(
                "actions must receive explicit collaborators instead of resolving the container"
                    .into(),
            );
        }
        if !self.config
            && matches!(
                parts.as_slice(),
                ["std", "env"]
                    | [
                        "std",
                        "env",
                        "var" | "var_os" | "vars" | "vars_os" | "set_var" | "remove_var"
                    ]
                    | ["std", "env", "*"]
            )
        {
            self.findings.insert(
                "read environment settings through native typed configuration sections".into(),
            );
        }
        if !self.host
            && matches!(
                parts.as_slice(),
                ["std" | "tokio", "process"] | ["std" | "tokio", "process", "Command" | "*", ..]
            )
        {
            self.findings
                .insert("OS process access belongs in a host or adapter module".into());
        }
    }

    fn import(&mut self, tree: &UseTree, prefix: &mut Vec<String>) {
        match tree {
            UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.import(&path.tree, prefix);
                prefix.pop();
            }
            UseTree::Group(group) => {
                for item in &group.items {
                    self.import(item, prefix);
                }
            }
            UseTree::Name(name) => {
                let mut path = prefix.clone();
                if name.ident != "self" {
                    path.push(name.ident.to_string());
                }
                self.path(&path);
            }
            UseTree::Rename(rename) => {
                let mut path = prefix.clone();
                if rename.ident != "self" {
                    path.push(rename.ident.to_string());
                }
                self.path(&path);
            }
            UseTree::Glob(_) => {
                let mut path = prefix.clone();
                path.push("*".into());
                self.path(&path);
            }
        }
    }
}

impl<'ast> Visit<'ast> for Policy {
    fn visit_path(&mut self, path: &'ast syn::Path) {
        self.path(
            &path
                .segments
                .iter()
                .map(|segment| segment.ident.to_string())
                .collect::<Vec<_>>(),
        );
        syn::visit::visit_path(self, path);
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.import(&item.tree, &mut Vec::new());
    }

    fn visit_item_mod(&mut self, item: &'ast ItemMod) {
        if item.attrs.iter().any(|attr| {
            attr.path().is_ident("cfg")
                && attr
                    .parse_args::<syn::Ident>()
                    .is_ok_and(|ident| ident == "test")
        }) {
            return;
        }
        syn::visit::visit_item_mod(self, item);
    }
}

pub fn check(file: &syn::File, relative: &str) -> BTreeSet<String> {
    if !relative.starts_with("src/") {
        return BTreeSet::new();
    }
    let parts: Vec<_> = relative.split('/').collect();
    let action = parts
        .iter()
        .any(|part| matches!(*part, "actions" | "actions.rs"));
    let config = parts
        .iter()
        .any(|part| matches!(*part, "config" | "config.rs"));
    let host = parts.get(1).is_some_and(|part| {
        matches!(
            *part,
            "host"
                | "drivers"
                | "adapters"
                | "services"
                | "host.rs"
                | "drivers.rs"
                | "adapters.rs"
                | "services.rs"
        )
    });
    let mut policy = Policy {
        action,
        config,
        host,
        findings: BTreeSet::new(),
    };
    policy.visit_file(file);
    policy.findings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_configuration_and_explicit_action_dependencies_are_canonical() {
        for code in [
            "async fn issue() { laravel::resolve::<Payment>().await; }",
            "use laravel::resolve as locate; async fn issue() { locate::<Payment>().await; }",
            "use std::env as environment; fn issue() { environment::var(\"SECRET\"); }",
            "fn issue() { std::env::var(\"SECRET\"); }",
            "use tokio::process::Command as Process; fn issue() {}",
        ] {
            let file = syn::parse_file(code).unwrap();
            assert!(
                !check(&file, "src/features/orders/actions.rs").is_empty(),
                "{code}"
            );
        }
        for (code, path) in [
            (
                "fn issue(payment: &Payment) { laravel::config(); }",
                "src/features/orders/actions.rs",
            ),
            (
                "async fn handler() { laravel::resolve::<Payment>().await; }",
                "src/http/handlers.rs",
            ),
            (
                "fn config() { std::env::var(\"SECRET\"); }",
                "src/config/services.rs",
            ),
            (
                "use tokio::process::Command; fn run() {}",
                "src/host/process.rs",
            ),
            (
                "#[cfg(test)] mod tests { fn t() { std::env::var(\"SECRET\"); } }",
                "src/features/orders/actions.rs",
            ),
        ] {
            let file = syn::parse_file(code).unwrap();
            assert!(check(&file, path).is_empty(), "{code}");
        }
    }
}
