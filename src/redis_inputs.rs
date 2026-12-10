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

#[derive(Clone, Default)]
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

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        self.imports.insert(item.sig.ident.to_string());
        syn::visit::visit_item_fn(self, item);
    }

    fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
        self.imports.insert(item.ident.to_string());
    }

    fn visit_item_static(&mut self, item: &'ast syn::ItemStatic) {
        self.imports.insert(item.ident.to_string());
    }

    fn visit_item_struct(&mut self, item: &'ast syn::ItemStruct) {
        self.imports.insert(item.ident.to_string());
    }

    fn visit_item_macro(&mut self, _: &'ast syn::ItemMacro) {
        self.opaque = true;
    }
}

#[derive(Default)]
struct HelperControl {
    opaque: bool,
}

impl<'ast> Visit<'ast> for HelperControl {
    fn visit_expr_return(&mut self, _: &'ast syn::ExprReturn) {
        self.opaque = true;
    }

    fn visit_expr_try(&mut self, _: &'ast syn::ExprTry) {
        self.opaque = true;
    }

    fn visit_macro(&mut self, value: &'ast syn::Macro) {
        use syn::{Token, punctuated::Punctuated};
        if !value.path.is_ident("format") {
            self.opaque = true;
            return;
        }
        match value.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) {
            Ok(args) => {
                for arg in &args {
                    self.visit_expr(arg);
                }
            }
            Err(_) => self.opaque = true,
        }
    }
}

#[derive(Clone, Default)]
pub struct Constants {
    scripts: BTreeMap<String, String>,
    helpers: BTreeMap<String, (usize, Expr, Names)>,
    opaque: bool,
}

impl Constants {
    pub fn build(file: &syn::File) -> Self {
        let mut names = Names::default();
        let mut scripts = BTreeMap::new();
        let mut helpers = BTreeMap::new();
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
                    } else {
                        names.imports.insert(value.ident.to_string());
                    }
                }
                Item::Fn(function) => {
                    let name = function.sig.ident.to_string();
                    if function.attrs.is_empty()
                        && function.sig.asyncness.is_none()
                        && function.sig.unsafety.is_none()
                        && function.sig.abi.is_none()
                        && function.sig.generics.params.is_empty()
                        && function.sig.variadic.is_none()
                        && let [Stmt::Expr(expression, None)] = function.block.stmts.as_slice()
                    {
                        let mut local = Names::default();
                        local.visit_item_fn(function);
                        let mut control = HelperControl::default();
                        control.visit_expr(expression);
                        if control.opaque {
                            names.imports.insert(name);
                            continue;
                        }
                        if helpers
                            .insert(
                                name.clone(),
                                (function.sig.inputs.len(), expression.clone(), local),
                            )
                            .is_some()
                        {
                            names.imports.insert(name);
                        }
                    } else {
                        names.imports.insert(name);
                    }
                }
                Item::Const(value) => {
                    names.imports.insert(value.ident.to_string());
                }
                Item::Static(value) => names.visit_item_static(value),
                Item::Struct(value) => names.visit_item_struct(value),
                Item::Use(value) => names.visit_item_use(value),
                Item::Macro(_) => names.opaque = true,
                _ => {}
            }
        }
        scripts.retain(|name, _| !names.opaque && !names.imports.contains(name));
        helpers.retain(|name, _| !names.opaque && !names.imports.contains(name));
        Self {
            scripts,
            helpers,
            opaque: names.opaque || names.imports.contains("format"),
        }
    }
}

type Resources = BTreeSet<String>;

fn singleton(resource: String) -> Resources {
    BTreeSet::from([resource])
}

fn resolve(
    expression: &Expr,
    constants: &Constants,
    names: &Names,
    keys: &BTreeMap<String, Resources>,
    direct: fn(&Expr) -> Option<String>,
    depth: usize,
) -> Option<Resources> {
    if depth == 0 {
        return None;
    }
    let next = |expression: &Expr| resolve(expression, constants, names, keys, direct, depth - 1);
    match expression {
        Expr::Paren(value) => return next(&value.expr),
        Expr::Group(value) => return next(&value.expr),
        Expr::Reference(value) if value.mutability.is_none() => return next(&value.expr),
        Expr::Try(value) => return next(&value.expr),
        Expr::Match(value) => {
            let mut resources = BTreeSet::new();
            for arm in &value.arms {
                resources.extend(next(&arm.body)?);
            }
            return (!resources.is_empty()).then_some(resources);
        }
        Expr::Block(value) if value.attrs.is_empty() && value.label.is_none() => {
            if let [Stmt::Expr(expression, None)] = value.block.stmts.as_slice() {
                return next(expression);
            }
            return None;
        }
        Expr::If(value) => {
            let [Stmt::Expr(expression, None)] = value.then_branch.stmts.as_slice() else {
                return None;
            };
            let mut resources = next(expression)?;
            resources.extend(next(&value.else_branch.as_ref()?.1)?);
            return Some(resources);
        }
        Expr::Path(path) => {
            let name = path.path.get_ident()?.to_string();
            return keys.get(&name).cloned().or_else(|| {
                if names.bindings.contains_key(&name) || names.imports.contains(&name) {
                    return None;
                }
                let value = constants.scripts.get(&name)?;
                direct(&syn::parse_quote!(#value)).map(singleton)
            });
        }
        Expr::Call(call) if !names.opaque && !constants.opaque => {
            let Expr::Path(path) = &*call.func else {
                return None;
            };
            let name = path.path.get_ident()?.to_string();
            if names.bindings.contains_key(&name) || names.imports.contains(&name) {
                return None;
            }
            let (arity, body, local) = constants.helpers.get(&name)?;
            if *arity != call.args.len() || local.opaque {
                return None;
            }
            return resolve(body, constants, local, &BTreeMap::new(), direct, depth - 1);
        }
        Expr::Macro(value) => {
            if names.opaque || constants.opaque || names.imports.contains("format") {
                return None;
            }
            if let Some(resource) = direct(expression) {
                return Some(singleton(resource));
            }
            if !value.mac.path.is_ident("format") {
                return None;
            }
            use syn::{Token, punctuated::Punctuated};
            let arguments = value
                .mac
                .parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
                .ok()?;
            let template = literal(arguments.first()?)?;
            if !template
                .strip_prefix("{}:")
                .is_some_and(|suffix| !suffix.is_empty())
            {
                return None;
            }
            let mut resources = BTreeSet::new();
            for namespace in next(arguments.iter().nth(1)?)? {
                let prefix = namespace.strip_prefix("redis-key:")?;
                resources.insert(format!("redis-prefix:{prefix}"));
            }
            return (!resources.is_empty()).then_some(resources);
        }
        _ => {}
    }
    direct(expression).map(singleton)
}

#[derive(Default)]
pub struct Inputs {
    scripts: BTreeMap<String, String>,
    candidates: BTreeSet<String>,
    constants: Option<std::rc::Rc<Constants>>,
    names: Names,
    keys: BTreeMap<String, Resources>,
    direct: Option<fn(&Expr) -> Option<String>>,
}

impl Inputs {
    pub fn build(
        function: &syn::ItemFn,
        constants: &std::rc::Rc<Constants>,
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
        let mut candidates = BTreeSet::new();
        for statement in &function.block.stmts {
            let Stmt::Local(local) = statement else {
                continue;
            };
            let Pat::Ident(binding) = &local.pat else {
                continue;
            };
            let name = binding.ident.to_string();
            if binding.mutability.is_none()
                && binding.by_ref.is_none()
                && binding.subpat.is_none()
                && local.attrs.is_empty()
                && names.bindings.get(&name) == Some(&1)
                && !names.imports.contains(&name)
            {
                candidates.insert(name);
            }
        }
        Self {
            scripts,
            candidates,
            constants: Some(constants.clone()),
            names,
            keys: BTreeMap::new(),
            direct: Some(direct),
        }
    }

    pub fn activate(&mut self, statement: &Stmt) {
        if let Stmt::Local(local) = statement
            && let Pat::Ident(binding) = &local.pat
            && self.candidates.remove(&binding.ident.to_string())
            && let Some(init) = &local.init
            && init.diverge.is_none()
            && let Some(resources) = self.resource(&init.expr)
        {
            self.keys.insert(binding.ident.to_string(), resources);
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

    pub fn resource(&self, expression: &Expr) -> Option<Resources> {
        resolve(
            expression,
            self.constants.as_deref()?,
            &self.names,
            &self.keys,
            self.direct?,
            16,
        )
    }
}
