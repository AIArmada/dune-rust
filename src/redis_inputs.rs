use std::collections::{BTreeMap, BTreeSet};
use syn::{Expr, Item, Lit, Pat, Stmt, UseTree, visit::Visit};

fn literal(expression: &Expr) -> Option<String> {
    match expression {
        Expr::Lit(value) => match &value.lit {
            Lit::Str(value) => Some(value.value()),
            _ => None,
        },
        Expr::Paren(value) => literal(&value.expr),
        _ => None,
    }
}

#[derive(Default)]
struct Names {
    bindings: BTreeMap<String, usize>,
    imports: BTreeSet<String>,
    opaque: bool,
}

impl Names {
    fn imported(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(path) => self.imported(&path.tree),
            UseTree::Name(name) => {
                self.imports.insert(name.ident.to_string());
            }
            UseTree::Rename(rename) => {
                self.imports.insert(rename.rename.to_string());
            }
            UseTree::Group(group) => {
                for tree in &group.items {
                    self.imported(tree);
                }
            }
            UseTree::Glob(_) => self.opaque = true,
        }
    }
}

impl<'ast> Visit<'ast> for Names {
    fn visit_pat_ident(&mut self, binding: &'ast syn::PatIdent) {
        *self.bindings.entry(binding.ident.to_string()).or_default() += 1;
        syn::visit::visit_pat_ident(self, binding);
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.imported(&item.tree);
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        self.imports.insert(item.ident.to_string());
    }

    fn visit_item_static(&mut self, item: &'ast syn::ItemStatic) {
        self.imports.insert(item.ident.to_string());
    }

    fn visit_item_macro(&mut self, _: &'ast syn::ItemMacro) {
        self.opaque = true;
    }
}

#[derive(Default)]
pub struct Constants {
    scripts: BTreeMap<String, String>,
    opaque: bool,
}

impl Constants {
    pub fn build(file: &syn::File) -> Self {
        let mut names = Names::default();
        let mut scripts = BTreeMap::new();
        for item in &file.items {
            match item {
                Item::Const(value) if value.attrs.is_empty() => {
                    if let syn::Type::Reference(reference) = &*value.ty
                        && reference.mutability.is_none()
                        && matches!(&*reference.elem, syn::Type::Path(path) if path.path.is_ident("str"))
                        && let Some(script) = literal(&value.expr)
                    {
                        let name = value.ident.to_string();
                        if scripts.insert(name.clone(), script).is_some() {
                            names.imports.insert(name);
                        }
                    }
                }
                Item::Use(value) => names.visit_item_use(value),
                Item::Macro(_) => names.opaque = true,
                _ => {}
            }
        }
        scripts.retain(|name, _| !names.opaque && !names.imports.contains(name));
        Self {
            scripts,
            opaque: names.opaque || names.imports.contains("format"),
        }
    }
}

#[derive(Default)]
pub struct Inputs {
    scripts: BTreeMap<String, String>,
    candidates: BTreeMap<String, String>,
    format_allowed: bool,
    keys: BTreeMap<String, String>,
}

impl Inputs {
    pub fn build(
        function: &syn::ItemFn,
        constants: &Constants,
        direct: fn(&Expr) -> Option<String>,
    ) -> Self {
        let mut names = Names::default();
        names.visit_item_fn(function);
        let scripts = constants
            .scripts
            .iter()
            .filter(|(name, _)| {
                !names.opaque
                    && !names.bindings.contains_key(*name)
                    && !names.imports.contains(*name)
            })
            .map(|(name, script)| (name.clone(), script.clone()))
            .collect();
        let mut candidates = BTreeMap::new();
        let format_allowed =
            !names.opaque && !constants.opaque && !names.imports.contains("format");
        if format_allowed {
            for statement in &function.block.stmts {
                let Stmt::Local(local) = statement else {
                    continue;
                };
                let Pat::Ident(binding) = &local.pat else {
                    continue;
                };
                let name = binding.ident.to_string();
                if binding.mutability.is_some()
                    || binding.by_ref.is_some()
                    || binding.subpat.is_some()
                    || !local.attrs.is_empty()
                    || names.bindings.get(&name) != Some(&1)
                    || names.imports.contains(&name)
                {
                    continue;
                }
                if let Some(init) = &local.init
                    && init.diverge.is_none()
                    && let Some(resource) = direct(&init.expr)
                {
                    candidates.insert(name, resource);
                }
            }
        }
        Self {
            scripts,
            candidates,
            format_allowed,
            keys: BTreeMap::new(),
        }
    }

    pub fn format_allowed(&self) -> bool {
        self.format_allowed
    }

    pub fn activate(&mut self, statement: &Stmt) {
        if let Stmt::Local(local) = statement
            && let Pat::Ident(binding) = &local.pat
            && let Some(resource) = self.candidates.remove(&binding.ident.to_string())
        {
            self.keys.insert(binding.ident.to_string(), resource);
        }
    }

    pub fn script(&self, expression: &Expr) -> Option<String> {
        literal(expression).or_else(|| {
            let Expr::Path(path) = expression else {
                return None;
            };
            self.scripts
                .get(&path.path.get_ident()?.to_string())
                .cloned()
        })
    }

    pub fn resource(&self, expression: &Expr) -> Option<String> {
        let expression = match expression {
            Expr::Reference(value) if value.mutability.is_none() => &*value.expr,
            other => other,
        };
        let Expr::Path(path) = expression else {
            return None;
        };
        self.keys.get(&path.path.get_ident()?.to_string()).cloned()
    }
}
