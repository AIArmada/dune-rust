use std::collections::{BTreeMap, BTreeSet};
use syn::{Item, visit::Visit};

#[derive(Clone, Default)]
pub struct Scope {
    module: Option<Vec<String>>,
    imports: BTreeMap<String, Option<Vec<String>>>,
    modules: BTreeSet<String>,
    shadowed: BTreeSet<String>,
    opaque: bool,
    native_aliases: BTreeSet<String>,
    receivers: BTreeSet<String>,
}

pub fn module_path(relative: &str) -> Option<Vec<String>> {
    let mut parts: Vec<_> = relative.strip_prefix("src/")?.split('/').collect();
    let file = parts.pop()?;
    let stem = file.strip_suffix(".rs")?;
    if !matches!(stem, "lib" | "main" | "mod") {
        parts.push(stem);
    }
    Some(parts.into_iter().map(str::to_owned).collect())
}

impl Scope {
    pub fn for_inline_module(&self, module: &syn::ItemMod) -> Self {
        let mut scope = Self {
            native_aliases: self.native_aliases.clone(),
            ..Self::default()
        };
        if let Some((_, items)) = &module.content {
            scope.collect_items(items);
        }
        scope
    }

    pub fn build(file: &syn::File, relative: &str, aliases: &BTreeSet<String>) -> Self {
        let Some(module) = module_path(relative) else {
            return Self {
                opaque: true,
                native_aliases: aliases.clone(),
                ..Self::default()
            };
        };
        let mut scope = Self {
            module: Some(module),
            native_aliases: aliases.clone(),
            ..Self::default()
        };
        scope.collect_items(&file.items);
        scope
    }

    fn collect_items(&mut self, items: &[Item]) {
        for item in items {
            match item {
                Item::Use(item) => {
                    if item.attrs.is_empty() {
                        self.import(&item.tree, &mut Vec::new());
                    } else {
                        self.ambiguous_import(&item.tree, &mut Vec::new());
                    }
                }
                Item::Mod(item) => {
                    self.modules.insert(item.ident.to_string());
                }
                _ => {}
            }
        }
    }

    fn record(&mut self, name: String, path: Vec<String>) {
        self.imports
            .entry(name)
            .and_modify(|entry| *entry = None)
            .or_insert(Some(path));
    }

    fn ambiguous_import(&mut self, tree: &syn::UseTree, prefix: &mut Vec<String>) {
        match tree {
            syn::UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.ambiguous_import(&path.tree, prefix);
                prefix.pop();
            }
            syn::UseTree::Group(group) => {
                for item in &group.items {
                    self.ambiguous_import(item, prefix);
                }
            }
            syn::UseTree::Name(name) => {
                let name = name.ident.to_string();
                if name == "self" {
                    if let Some(name) = prefix.last() {
                        self.imports.insert(name.clone(), None);
                    }
                } else {
                    self.imports.insert(name, None);
                }
            }
            syn::UseTree::Rename(rename) => {
                if rename.ident == "self" {
                    if let Some(name) = prefix.last() {
                        self.imports.insert(name.clone(), None);
                    }
                } else {
                    self.imports.insert(rename.rename.to_string(), None);
                }
            }
            syn::UseTree::Glob(_) => self.opaque = true,
        }
    }

    fn import(&mut self, tree: &syn::UseTree, prefix: &mut Vec<String>) {
        match tree {
            syn::UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.import(&path.tree, prefix);
                prefix.pop();
            }
            syn::UseTree::Group(group) => {
                for item in &group.items {
                    self.import(item, prefix);
                }
            }
            syn::UseTree::Name(name) => {
                let mut path = prefix.clone();
                let name = name.ident.to_string();
                if name == "self" {
                    if let Some(alias) = path.last().cloned() {
                        self.record(alias, path);
                    }
                } else {
                    path.push(name.clone());
                    self.record(name, path);
                }
            }
            syn::UseTree::Rename(rename) => {
                let mut path = prefix.clone();
                if rename.ident != "self" {
                    path.push(rename.ident.to_string());
                }
                self.record(rename.rename.to_string(), path);
            }
            syn::UseTree::Glob(_)
                if prefix.len() == 2
                    && self.native_aliases.contains(&prefix[0])
                    && prefix[1] == "prelude" => {}
            syn::UseTree::Glob(_) => self.opaque = true,
        }
    }

    fn qualified(&self, parts: &[String]) -> Option<Vec<String>> {
        let (first, rest) = parts.split_first()?;
        match first.as_str() {
            "crate" => Some(rest.to_vec()),
            "self" => Some(
                self.module
                    .as_ref()?
                    .iter()
                    .cloned()
                    .chain(rest.iter().cloned())
                    .collect(),
            ),
            "super" => {
                let up = parts
                    .iter()
                    .take_while(|part| part.as_str() == "super")
                    .count();
                let module = self.module.as_ref()?;
                let parent = module.len().checked_sub(up)?;
                Some(
                    module[..parent]
                        .iter()
                        .cloned()
                        .chain(parts[up..].iter().cloned())
                        .collect(),
                )
            }
            _ => None,
        }
    }

    pub fn resolve(&self, path: &syn::Path) -> Option<Vec<String>> {
        if path.leading_colon.is_some() {
            return None;
        }
        let parts: Vec<_> = path
            .segments
            .iter()
            .map(|part| part.ident.to_string())
            .collect();
        if self.shadowed.contains(parts.first()?) {
            return None;
        }
        if let Some(qualified) = self.qualified(&parts) {
            return Some(qualified);
        }
        if self.opaque {
            return None;
        }
        let (first, rest) = parts.split_first()?;
        if let Some(import) = self.imports.get(first) {
            let import = import.as_ref()?;
            let mut resolved = self.qualified(import).or_else(|| {
                let module = self.module.as_ref()?;
                self.modules.contains(import.first()?).then(|| {
                    module
                        .iter()
                        .cloned()
                        .chain(import.iter().cloned())
                        .collect()
                })
            })?;
            resolved.extend(rest.iter().cloned());
            return Some(resolved);
        }
        if parts.len() > 1 && !self.modules.contains(first) {
            return None;
        }
        Some(self.module.as_ref()?.iter().cloned().chain(parts).collect())
    }

    pub fn external(&self, path: &syn::Path) -> Option<Vec<String>> {
        let parts: Vec<_> = path
            .segments
            .iter()
            .map(|part| part.ident.to_string())
            .collect();
        let (first, rest) = parts.split_first()?;
        if self.shadowed.contains(first)
            || self.modules.contains(first)
            || matches!(first.as_str(), "crate" | "super" | "self")
        {
            return None;
        }
        if let Some(import) = self.imports.get(first) {
            let import = import.as_ref()?;
            if self.opaque || matches!(import.first()?.as_str(), "crate" | "super" | "self") {
                return None;
            }
            return Some(import.iter().cloned().chain(rest.iter().cloned()).collect());
        }
        if self.opaque && path.leading_colon.is_none() {
            return None;
        }
        Some(parts)
    }

    pub fn external_use(&self, path: &syn::Path) -> Option<Vec<String>> {
        let parts: Vec<_> = path
            .segments
            .iter()
            .map(|part| part.ident.to_string())
            .collect();
        let (first, rest) = parts.split_first()?;
        if self.shadowed.contains(first)
            || self.modules.contains(first)
            || matches!(first.as_str(), "crate" | "super" | "self")
        {
            return None;
        }
        if let Some(import) = self.imports.get(first) {
            let import = import.as_ref()?;
            if matches!(import.first()?.as_str(), "crate" | "super" | "self") {
                return None;
            }
            return Some(import.iter().cloned().chain(rest.iter().cloned()).collect());
        }
        Some(parts)
    }

    pub fn native(&self, path: &syn::Path) -> Option<Vec<String>> {
        let parts: Vec<_> = path
            .segments
            .iter()
            .map(|part| part.ident.to_string())
            .collect();
        let (first, rest) = parts.split_first()?;
        if self.shadowed.contains(first) {
            return None;
        }
        if self.native_aliases.contains(first)
            && !self.imports.contains_key(first)
            && !self.modules.contains(first)
        {
            return Some(
                std::iter::once("laravel".into())
                    .chain(rest.iter().cloned())
                    .collect(),
            );
        }
        if self.opaque || path.leading_colon.is_some() {
            return None;
        }
        let imported = self.imports.get(first)?.as_ref()?;
        if !self.native_aliases.contains(imported.first()?) {
            return None;
        }
        Some(
            std::iter::once("laravel".into())
                .chain(imported.iter().skip(1).cloned())
                .chain(rest.iter().cloned())
                .collect(),
        )
    }

    fn native_receiver_type(&self, ty: &syn::Type) -> bool {
        match ty {
            syn::Type::Reference(reference) => self.native_receiver_type(&reference.elem),
            syn::Type::Group(group) => self.native_receiver_type(&group.elem),
            syn::Type::Paren(paren) => self.native_receiver_type(&paren.elem),
            syn::Type::Path(path) => self.native(&path.path).is_some_and(|path| {
                matches!(
                    path.iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .as_slice(),
                    ["laravel", "db", "Transaction"] | ["laravel", "db", "Connection"]
                )
            }),
            _ => false,
        }
    }

    pub fn shadow_type(&mut self, name: &str) {
        self.shadowed.insert(name.to_owned());
    }

    pub fn native_receiver(&self, name: &str) -> bool {
        self.receivers.contains(name)
    }

    pub fn for_signature(&self, signature: &syn::Signature) -> Self {
        let mut scope = self.clone();
        scope.receivers.clear();
        for parameter in &signature.generics.params {
            if let syn::GenericParam::Type(parameter) = parameter {
                scope.shadowed.insert(parameter.ident.to_string());
            }
        }
        for input in &signature.inputs {
            let syn::FnArg::Typed(typed) = input else {
                continue;
            };
            let syn::Pat::Ident(pattern) = &*typed.pat else {
                continue;
            };
            if scope.native_receiver_type(&typed.ty) {
                scope.receivers.insert(pattern.ident.to_string());
            }
        }
        scope
    }

    pub fn for_function(&self, function: &syn::ItemFn) -> Self {
        #[derive(Default)]
        struct LocalTypes {
            opaque: bool,
            generics: BTreeSet<String>,
        }
        impl<'ast> Visit<'ast> for LocalTypes {
            fn visit_item(&mut self, _: &'ast Item) {
                self.opaque = true;
            }

            fn visit_generic_param(&mut self, parameter: &'ast syn::GenericParam) {
                if let syn::GenericParam::Type(ty) = parameter {
                    self.generics.insert(ty.ident.to_string());
                }
            }
        }
        let mut local = LocalTypes::default();
        local.visit_item_fn(function);
        let mut scope = self.for_signature(&function.sig);
        scope.opaque |= local.opaque;
        scope.shadowed.extend(local.generics);
        scope
    }
}

pub fn canonical_modules(files: &[(String, syn::File)]) -> BTreeMap<Vec<String>, String> {
    let by_path: BTreeMap<_, _> = files
        .iter()
        .map(|(path, file)| (path.as_str(), file))
        .collect();
    let mut modules = BTreeMap::new();
    let root = if by_path.contains_key("src/lib.rs") {
        "src/lib.rs"
    } else if by_path.contains_key("src/main.rs") {
        "src/main.rs"
    } else {
        return modules;
    };
    let mut pending = vec![(Vec::<String>::new(), root.to_owned())];
    while let Some((module, path)) = pending.pop() {
        let Some(file) = by_path.get(path.as_str()) else {
            continue;
        };
        modules.insert(module.clone(), path);
        let mut children = BTreeMap::<String, Option<&syn::ItemMod>>::new();
        for item in &file.items {
            let Item::Mod(item) = item else { continue };
            children
                .entry(item.ident.to_string())
                .and_modify(|entry| *entry = None)
                .or_insert(Some(item));
        }
        for (name, item) in children {
            let Some(item) = item else { continue };
            if item.content.is_some()
                || item.attrs.iter().any(|attr| {
                    attr.path().is_ident("path")
                        || attr.path().is_ident("cfg")
                        || attr.path().is_ident("cfg_attr")
                })
            {
                continue;
            }
            let mut child = module.clone();
            child.push(name);
            let stem = format!("src/{}", child.join("/"));
            let candidates = [format!("{stem}.rs"), format!("{stem}/mod.rs")];
            let mut found = candidates
                .into_iter()
                .filter(|candidate| by_path.contains_key(candidate.as_str()));
            if let Some(path) = found.next()
                && found.next().is_none()
            {
                pending.push((child, path));
            }
        }
    }
    modules
}

pub fn boundary_modules(files: &[(String, syn::File)]) -> BTreeMap<Vec<String>, String> {
    let mut modules = canonical_modules(files);
    let by_path: BTreeMap<_, _> = files
        .iter()
        .map(|(path, file)| (path.as_str(), file))
        .collect();
    let roots: Vec<_> = modules
        .iter()
        .filter(|(module, _)| module.len() == 2 && module[0] == "features")
        .map(|(module, path)| (module.clone(), path.clone()))
        .collect();
    for (module, path) in roots {
        let Some(file) = by_path.get(path.as_str()) else {
            continue;
        };
        for item in &file.items {
            let (name, attrs) = match item {
                Item::Fn(item) => (&item.sig.ident, &item.attrs),
                Item::Struct(item) => (&item.ident, &item.attrs),
                Item::Enum(item) => (&item.ident, &item.attrs),
                Item::Trait(item) => (&item.ident, &item.attrs),
                Item::Type(item) => (&item.ident, &item.attrs),
                Item::Const(item) => (&item.ident, &item.attrs),
                Item::Static(item) => (&item.ident, &item.attrs),
                _ => continue,
            };
            if attrs
                .iter()
                .any(|attr| attr.path().is_ident("cfg") || attr.path().is_ident("cfg_attr"))
            {
                continue;
            }
            let mut identity = module.clone();
            identity.push(name.to_string());
            modules.entry(identity).or_insert_with(|| path.clone());
        }
    }
    modules
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_target_preserves_explicit_native_aliases() {
        let file = syn::parse_file("").unwrap();
        let aliases = BTreeSet::from(["framework".to_owned()]);
        let scope = Scope::build(&file, "app/main.rs", &aliases);
        let path = syn::parse_str("framework::db::table").unwrap();
        assert_eq!(scope.native(&path).unwrap(), ["laravel", "db", "table"]);
    }

    #[test]
    fn conditional_aliases_remain_ambiguous_for_native_evidence() {
        let file = syn::parse_file(
            "#[cfg(feature = \"native\")] use laravel as framework;\n#[cfg(feature = \"custom\")] use custom as framework;",
        )
        .unwrap();
        let scope = Scope::build(&file, "src/lib.rs", &BTreeSet::from(["laravel".into()]));
        assert!(
            scope
                .native(&syn::parse_str("framework::db::table").unwrap())
                .is_none()
        );
        for source in [
            "#[cfg(feature = \"custom\")] use custom as laravel;",
            "#[cfg(feature = \"custom\")] use custom::laravel::{self};",
        ] {
            let file = syn::parse_file(source).unwrap();
            let scope = Scope::build(&file, "src/lib.rs", &BTreeSet::from(["laravel".into()]));
            assert!(
                scope
                    .native(&syn::parse_str("laravel::db::table").unwrap())
                    .is_none(),
                "{source}"
            );
        }
    }

    #[test]
    fn feature_root_items_are_resolved_without_guessing_missing_modules() {
        let files = [
            ("src/lib.rs", "mod features;"),
            ("src/features/mod.rs", "mod catalog;"),
            ("src/features/catalog/mod.rs", "pub fn games() {}"),
        ]
        .map(|(path, source)| (path.into(), syn::parse_file(source).unwrap()));
        let modules = boundary_modules(&files);
        assert_eq!(
            modules
                .get(&vec!["features".into(), "catalog".into(), "games".into()])
                .map(String::as_str),
            Some("src/features/catalog/mod.rs")
        );
        assert!(!modules.contains_key(&vec![
            "features".into(),
            "catalog".into(),
            "missing".into()
        ]));
    }
}
