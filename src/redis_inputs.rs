use crate::scope::{Scope, canonical_modules, module_path};
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};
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
        if let UseTree::Path(root) = &item.tree
            && root.ident == "laravel"
            && let UseTree::Path(prelude) = &*root.tree
            && prelude.ident == "prelude"
            && matches!(&*prelude.tree, UseTree::Glob(_))
        {
            return;
        }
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
    allow_try: bool,
}

impl<'ast> Visit<'ast> for HelperControl {
    fn visit_expr_return(&mut self, _: &'ast syn::ExprReturn) {
        self.opaque = true;
    }

    fn visit_expr_try(&mut self, expression: &'ast syn::ExprTry) {
        if self.allow_try {
            syn::visit::visit_expr_try(self, expression);
        } else {
            self.opaque = true;
        }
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

fn result_argument<'a>(expression: &'a Expr, variant: &str) -> Option<&'a Expr> {
    let Expr::Call(call) = expression else {
        return None;
    };
    let Expr::Path(path) = &*call.func else {
        return None;
    };
    if path.qself.is_some() || !path.path.is_ident(variant) || call.args.len() != 1 {
        return None;
    }
    call.args.first()
}

fn helper_expression(function: &syn::ItemFn) -> Option<(&Expr, bool)> {
    let (tail, guards) = function.block.stmts.split_last()?;
    let Stmt::Expr(tail, None) = tail else {
        return None;
    };
    let syn::ReturnType::Type(_, ty) = &function.sig.output else {
        return guards.is_empty().then_some((tail, false));
    };
    let is_result = matches!(&**ty, syn::Type::Path(path)
        if path.qself.is_none()
            && path.path.segments.len() == 2
            && path.path.segments[0].ident == "laravel"
            && path.path.segments[1].ident == "Result");
    if !is_result {
        return guards.is_empty().then_some((tail, false));
    }
    for statement in guards {
        let Stmt::Expr(Expr::If(guard), _) = statement else {
            return None;
        };
        if guard.else_branch.is_some() || !guard.attrs.is_empty() {
            return None;
        }
        let [Stmt::Expr(Expr::Return(ret), _)] = guard.then_branch.stmts.as_slice() else {
            return None;
        };
        let failure = result_argument(ret.expr.as_deref()?, "Err")?;
        let mut control = HelperControl::default();
        control.visit_expr(&guard.cond);
        control.visit_expr(failure);
        if control.opaque {
            return None;
        }
    }
    Some((tail, true))
}

struct Helper {
    result: bool,
    parameters: Vec<Option<String>>,
    body: Expr,
    names: Names,
}

#[derive(Default)]
struct Constants {
    scripts: BTreeMap<String, String>,
    helpers: BTreeMap<String, Helper>,
    scope: Scope,
    opaque: bool,
}

impl Constants {
    fn build(file: &syn::File, relative: &str) -> Self {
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
                        && let Some((expression, result)) = helper_expression(function)
                    {
                        let mut local = Names::default();
                        local.visit_item_fn(function);
                        let mut control = HelperControl {
                            allow_try: result,
                            ..HelperControl::default()
                        };
                        control.visit_expr(expression);
                        if control.opaque
                            || result
                                && ["Ok", "Err", "laravel"].iter().any(|name| {
                                    local.bindings.contains_key(*name)
                                        || local.imports.contains(*name)
                                })
                        {
                            names.imports.insert(name);
                            continue;
                        }
                        if helpers
                            .insert(
                                name.clone(),
                                Helper {
                                    result,
                                    parameters: function
                                        .sig
                                        .inputs
                                        .iter()
                                        .map(|argument| {
                                            let syn::FnArg::Typed(argument) = argument else {
                                                return None;
                                            };
                                            let Pat::Ident(binding) = &*argument.pat else {
                                                return None;
                                            };
                                            let name = binding.ident.to_string();
                                            if binding.mutability.is_some()
                                                || binding.by_ref.is_some()
                                                || binding.subpat.is_some()
                                                || local.bindings.get(&name) != Some(&1)
                                                || local.imports.contains(&name)
                                                || !string_type(&argument.ty)
                                            {
                                                return None;
                                            }
                                            Some(name)
                                        })
                                        .collect(),
                                    body: expression.clone(),
                                    names: local,
                                },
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
        let result_shadowed = ["Ok", "Err", "laravel"]
            .iter()
            .any(|name| names.imports.contains(*name) || helpers.contains_key(*name));
        helpers.retain(|name, helper| {
            !names.opaque && !names.imports.contains(name) && !(helper.result && result_shadowed)
        });
        Self {
            scripts,
            helpers,
            scope: Scope::build(file, relative),
            opaque: names.opaque || names.imports.contains("format"),
        }
    }
}

fn string_type(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Reference(reference) if reference.mutability.is_none() => {
            string_type(&reference.elem)
        }
        syn::Type::Path(path) if path.qself.is_none() => {
            path.path.is_ident("str") || path.path.is_ident("String")
        }
        _ => false,
    }
}

#[derive(Default)]
pub struct Catalog {
    files: BTreeMap<String, Constants>,
    modules: BTreeMap<Vec<String>, String>,
    internal_modules: BTreeSet<Vec<String>>,
    functions: BTreeSet<Vec<String>>,
    parameters: ParameterProofs,
}

impl Catalog {
    pub fn build(files: &[(String, syn::File)], direct: fn(&Expr) -> Option<String>) -> Rc<Self> {
        let modules = canonical_modules(files);
        let mut internal_modules = BTreeSet::new();
        let mut functions = BTreeSet::new();
        for (relative, file) in files {
            let Some(module) = module_path(relative) else {
                continue;
            };
            if !modules.is_empty() && modules.get(&module) != Some(relative) {
                continue;
            }
            for item in &file.items {
                match item {
                    Item::Fn(function) => {
                        let mut path = module.clone();
                        path.push(function.sig.ident.to_string());
                        functions.insert(path);
                    }
                    Item::Mod(child) if !matches!(child.vis, syn::Visibility::Public(_)) => {
                        let mut path = module.clone();
                        path.push(child.ident.to_string());
                        if modules.contains_key(&path) {
                            internal_modules.insert(path);
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut catalog = Rc::new(Self {
            files: files
                .iter()
                .map(|(relative, file)| (relative.clone(), Constants::build(file, relative)))
                .collect(),
            modules,
            internal_modules,
            functions,
            parameters: BTreeMap::new(),
        });
        let candidates = candidates(files, &catalog);
        for _ in 0..=candidates.len().min(32) {
            let next = observe(files, &catalog, &candidates, direct);
            if next == catalog.parameters {
                return catalog;
            }
            Rc::get_mut(&mut catalog)
                .expect("temporary observers released")
                .parameters = next;
        }
        Rc::get_mut(&mut catalog)
            .expect("temporary observers released")
            .parameters
            .clear();
        catalog
    }

    pub fn local_module(&self, scope: &Scope, path: &syn::Path) -> bool {
        let Some(resolved) = scope.resolve(path) else {
            return false;
        };
        let Some((_, module)) = resolved.split_last() else {
            return false;
        };
        self.modules.contains_key(module)
    }

    fn helper<'a>(&'a self, relative: &str, path: &syn::Path) -> Option<(&'a str, &'a Helper)> {
        let (current, constants) = self.files.get_key_value(relative)?;
        if let Some(name) = path.get_ident()
            && let Some(helper) = constants.helpers.get(&name.to_string())
        {
            return Some((current, helper));
        }
        let current_module = module_path(relative)?;
        if self.modules.get(&current_module).map(String::as_str) != Some(relative) {
            return None;
        }
        let resolved = constants.scope.resolve(path)?;
        let (name, module) = resolved.split_last()?;
        let target = self.modules.get(module)?;
        let helper = self.files.get(target)?.helpers.get(name)?;
        Some((target, helper))
    }
}

type Resources = BTreeSet<String>;

type ParameterProofs = BTreeMap<(String, String), BTreeMap<String, Resources>>;

struct Candidate {
    file: String,
    name: String,
    parameters: Vec<Option<String>>,
}

fn candidates(
    files: &[(String, syn::File)],
    catalog: &Catalog,
) -> BTreeMap<Vec<String>, Candidate> {
    let mut result = BTreeMap::new();
    for (relative, file) in files {
        let Some(module) = module_path(relative) else {
            continue;
        };
        if !catalog.modules.is_empty() && catalog.modules.get(&module) != Some(relative) {
            continue;
        }
        for item in &file.items {
            let Item::Fn(function) = item else { continue };
            let internal = catalog
                .internal_modules
                .iter()
                .any(|parent| module.starts_with(parent));
            if (!internal && matches!(function.vis, syn::Visibility::Public(_)))
                || !function.attrs.is_empty()
                || function.sig.generics.params.iter().any(|parameter| {
                    matches!(parameter, syn::GenericParam::Type(ty)
                        if ty.ident == "String" || ty.ident == "str")
                })
                || function.sig.unsafety.is_some()
                || function.sig.abi.is_some()
            {
                continue;
            }
            let mut names = Names::default();
            names.visit_item_fn(function);
            let parameters: Vec<_> = function
                .sig
                .inputs
                .iter()
                .map(|argument| {
                    let syn::FnArg::Typed(argument) = argument else {
                        return None;
                    };
                    let Pat::Ident(binding) = &*argument.pat else {
                        return None;
                    };
                    let name = binding.ident.to_string();
                    if binding.mutability.is_some()
                        || binding.by_ref.is_some()
                        || binding.subpat.is_some()
                        || names.bindings.get(&name) != Some(&1)
                        || names.imports.contains(&name)
                        || !string_type(&argument.ty)
                    {
                        return None;
                    }
                    Some(name)
                })
                .collect();
            if parameters.iter().all(Option::is_none) {
                continue;
            }
            let name = function.sig.ident.to_string();
            let mut path = module.clone();
            path.push(name.clone());
            result.insert(
                path,
                Candidate {
                    file: relative.clone(),
                    name,
                    parameters,
                },
            );
        }
    }
    result
}

#[derive(Default)]
struct Observation {
    calls: usize,
    escaped: bool,
    keys: BTreeMap<String, Option<Resources>>,
}

struct Calls<'a> {
    scope: Scope,
    inputs: Inputs,
    candidates: &'a BTreeMap<Vec<String>, Candidate>,
    functions: &'a BTreeSet<Vec<String>>,
    observed: &'a mut BTreeMap<Vec<String>, Observation>,
}

impl Calls<'_> {
    fn possible(&self, path: &syn::Path) -> Vec<Vec<String>> {
        if let Some(resolved) = self.scope.resolve(path) {
            if self.candidates.contains_key(&resolved) {
                return vec![resolved];
            }
            if self.functions.contains(&resolved) {
                return Vec::new();
            }
        }
        let Some(name) = path.segments.last().map(|part| part.ident.to_string()) else {
            return Vec::new();
        };
        self.candidates
            .keys()
            .filter(|path| path.last() == Some(&name))
            .cloned()
            .collect()
    }

    fn escape_name(&mut self, name: &str) {
        for (path, candidate) in self.candidates {
            if candidate.name == name {
                self.observed.entry(path.clone()).or_default().escaped = true;
            }
        }
        if let Ok(path) = syn::parse_str::<syn::Path>(name) {
            for path in self.possible(&path) {
                self.observed.entry(path).or_default().escaped = true;
            }
        }
    }

    fn escape_renames(&mut self, tree: &UseTree) {
        match tree {
            UseTree::Path(path) => self.escape_renames(&path.tree),
            UseTree::Rename(rename) => self.escape_name(&rename.ident.to_string()),
            UseTree::Group(group) => {
                for item in &group.items {
                    self.escape_renames(item);
                }
            }
            UseTree::Name(_) | UseTree::Glob(_) => {}
        }
    }

    fn escape_export(&mut self, name: &str) {
        self.escape_name(name);
        let resolved = syn::parse_str::<syn::Path>(name)
            .ok()
            .and_then(|path| self.scope.resolve(&path));
        for path in self.candidates.keys() {
            if path.iter().any(|part| part == name)
                || resolved
                    .as_ref()
                    .is_some_and(|target| path.starts_with(target))
            {
                self.observed.entry(path.clone()).or_default().escaped = true;
            }
        }
    }

    fn escape_use(&mut self, tree: &UseTree, prefix: &mut Vec<String>) {
        match tree {
            UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.escape_use(&path.tree, prefix);
                prefix.pop();
            }
            UseTree::Name(name) => {
                let name = name.ident.to_string();
                if name == "self" {
                    if let Some(parent) = prefix.last() {
                        self.escape_export(parent);
                    }
                } else {
                    self.escape_export(&name);
                }
            }
            UseTree::Rename(rename) => {
                if rename.ident == "self" {
                    if let Some(parent) = prefix.last() {
                        self.escape_export(parent);
                    }
                } else {
                    self.escape_export(&rename.ident.to_string());
                }
            }
            UseTree::Group(group) => {
                for item in &group.items {
                    self.escape_use(item, prefix);
                }
            }
            UseTree::Glob(_) => {
                for path in self.candidates.keys() {
                    self.observed.entry(path.clone()).or_default().escaped = true;
                }
            }
        }
    }
}

impl<'ast> Visit<'ast> for Calls<'_> {
    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Expr::Path(path) = &*call.func {
            let targets = self.possible(&path.path);
            for target in targets {
                let candidate = &self.candidates[&target];
                let direct = self.scope.resolve(&path.path).as_ref() == Some(&target)
                    && path.path.segments.first().is_some_and(|part| {
                        let name = part.ident.to_string();
                        !self.inputs.names.bindings.contains_key(&name)
                            && !self.inputs.names.imports.contains(&name)
                    });
                let observation = self.observed.entry(target).or_default();
                if !direct || call.args.len() != candidate.parameters.len() {
                    observation.escaped = true;
                    continue;
                }
                observation.calls += 1;
                for (argument, parameter) in call.args.iter().zip(&candidate.parameters) {
                    let Some(parameter) = parameter else { continue };
                    let value = self.inputs.resource(argument);
                    observation
                        .keys
                        .entry(parameter.clone())
                        .and_modify(|previous| match (previous.as_mut(), value.as_ref()) {
                            (Some(previous), Some(value)) => previous.extend(value.iter().cloned()),
                            _ => *previous = None,
                        })
                        .or_insert(value);
                }
            }
            for argument in &call.args {
                self.visit_expr(argument);
            }
        } else {
            syn::visit::visit_expr_call(self, call);
        }
    }

    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        for target in self.possible(&path.path) {
            self.observed.entry(target).or_default().escaped = true;
        }
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        for name in mac
            .tokens
            .to_string()
            .split(|character: char| !character.is_alphanumeric() && character != '_')
        {
            if !name.is_empty() {
                self.escape_name(name);
            }
        }
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        if !matches!(item.vis, syn::Visibility::Inherited) {
            self.escape_use(&item.tree, &mut Vec::new());
        } else {
            self.escape_renames(&item.tree);
        }
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if item.attrs.iter().any(|attr| {
            attr.path().is_ident("cfg")
                && attr
                    .parse_args::<syn::Ident>()
                    .is_ok_and(|ident| ident == "test")
        }) {
            return;
        }
        if item.content.is_some() {
            let previous = std::mem::replace(&mut self.scope, Scope::unresolved());
            let inputs = std::mem::take(&mut self.inputs);
            syn::visit::visit_item_mod(self, item);
            self.scope = previous;
            self.inputs = inputs;
        }
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        let previous = self.inputs.snapshot();
        for statement in &block.stmts {
            self.visit_stmt(statement);
            self.inputs.activate(statement);
        }
        self.inputs.restore(previous);
    }
}

fn observe(
    files: &[(String, syn::File)],
    catalog: &Rc<Catalog>,
    candidates: &BTreeMap<Vec<String>, Candidate>,
    direct: fn(&Expr) -> Option<String>,
) -> ParameterProofs {
    if candidates.is_empty() {
        return BTreeMap::new();
    }
    let mut observed = BTreeMap::new();
    for (relative, file) in files {
        let scope = Scope::build(file, relative);
        for item in &file.items {
            if let Item::Fn(function) = item {
                if function.attrs.iter().any(|attr| {
                    attr.path().is_ident("cfg")
                        && attr
                            .parse_args::<syn::Ident>()
                            .is_ok_and(|ident| ident == "test")
                }) {
                    continue;
                }
                let mut calls = Calls {
                    scope: scope.for_function(function),
                    inputs: Inputs::build(function, catalog, relative, direct),
                    candidates,
                    functions: &catalog.functions,
                    observed: &mut observed,
                };
                calls.visit_block(&function.block);
            } else {
                let mut calls = Calls {
                    scope: scope.clone(),
                    inputs: Inputs::default(),
                    candidates,
                    functions: &catalog.functions,
                    observed: &mut observed,
                };
                calls.visit_item(item);
            }
        }
    }
    let mut proofs = BTreeMap::new();
    for (path, observation) in observed {
        if observation.escaped || observation.calls == 0 {
            continue;
        }
        let candidate = &candidates[&path];
        let keys: BTreeMap<_, _> = observation
            .keys
            .into_iter()
            .filter_map(|(name, resources)| resources.map(|resources| (name, resources)))
            .collect();
        if !keys.is_empty() {
            proofs.insert((candidate.file.clone(), candidate.name.clone()), keys);
        }
    }
    proofs
}

fn singleton(resource: String) -> Resources {
    BTreeSet::from([resource])
}

fn result_resources(
    expression: &Expr,
    resolve: &impl Fn(&Expr) -> Option<Resources>,
) -> Option<Resources> {
    if let Some(success) = result_argument(expression, "Ok") {
        return resolve(success);
    }
    if result_argument(expression, "Err").is_some() {
        return Some(Resources::new());
    }
    match expression {
        Expr::Match(value) => {
            let mut resources = Resources::new();
            for arm in &value.arms {
                resources.extend(result_resources(&arm.body, resolve)?);
            }
            Some(resources)
        }
        Expr::If(value) => {
            let [Stmt::Expr(tail, None)] = value.then_branch.stmts.as_slice() else {
                return None;
            };
            let mut resources = result_resources(tail, resolve)?;
            resources.extend(result_resources(&value.else_branch.as_ref()?.1, resolve)?);
            Some(resources)
        }
        Expr::Block(value) if value.attrs.is_empty() && value.label.is_none() => {
            let [Stmt::Expr(tail, None)] = value.block.stmts.as_slice() else {
                return None;
            };
            result_resources(tail, resolve)
        }
        Expr::Paren(value) => result_resources(&value.expr, resolve),
        _ => None,
    }
}

fn resolve(
    expression: &Expr,
    catalog: &Catalog,
    relative: &str,
    names: &Names,
    keys: &BTreeMap<String, Resources>,
    direct: fn(&Expr) -> Option<String>,
    depth: usize,
) -> Option<Resources> {
    if depth == 0 {
        return None;
    }
    let constants = catalog.files.get(relative)?;
    let next = |expression: &Expr| {
        resolve(
            expression,
            catalog,
            relative,
            names,
            keys,
            direct,
            depth - 1,
        )
    };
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
            let name = path.path.segments.first()?.ident.to_string();
            if names.bindings.contains_key(&name) || names.imports.contains(&name) {
                return None;
            }
            let (target, helper) = catalog.helper(relative, &path.path)?;
            if helper.parameters.len() != call.args.len() || helper.names.opaque {
                return None;
            }
            let mut bindings = BTreeMap::new();
            for (parameter, argument) in helper.parameters.iter().zip(&call.args) {
                if let Some(parameter) = parameter
                    && let Some(resources) = next(argument)
                {
                    bindings.insert(parameter.clone(), resources);
                }
            }
            let resolve_body = |expression: &Expr| {
                resolve(
                    expression,
                    catalog,
                    target,
                    &helper.names,
                    &bindings,
                    direct,
                    depth - 1,
                )
            };
            if helper.result {
                let resources = result_resources(&helper.body, &resolve_body)?;
                return (!resources.is_empty()).then_some(resources);
            }
            return resolve_body(&helper.body);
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
    catalog: Option<Rc<Catalog>>,
    relative: String,
    names: Names,
    keys: BTreeMap<String, Resources>,
    direct: Option<fn(&Expr) -> Option<String>>,
}

impl Inputs {
    pub fn build(
        function: &syn::ItemFn,
        catalog: &Rc<Catalog>,
        relative: &str,
        direct: fn(&Expr) -> Option<String>,
    ) -> Self {
        let mut names = Names::default();
        names.visit_item_fn(function);
        let Some(constants) = catalog.files.get(relative) else {
            return Self::default();
        };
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
        #[derive(Default)]
        struct Locals(BTreeSet<String>);
        impl<'ast> Visit<'ast> for Locals {
            fn visit_local(&mut self, local: &'ast syn::Local) {
                if let Pat::Ident(binding) = &local.pat
                    && binding.mutability.is_none()
                    && binding.by_ref.is_none()
                    && binding.subpat.is_none()
                    && local.attrs.is_empty()
                {
                    self.0.insert(binding.ident.to_string());
                }
                syn::visit::visit_local(self, local);
            }
            fn visit_item_fn(&mut self, _: &'ast syn::ItemFn) {}
        }
        let mut locals = Locals::default();
        locals.visit_block(&function.block);
        let candidates = locals
            .0
            .into_iter()
            .filter(|name| names.bindings.get(name) == Some(&1) && !names.imports.contains(name))
            .collect();
        let keys = catalog
            .parameters
            .get(&(relative.to_owned(), function.sig.ident.to_string()))
            .cloned()
            .unwrap_or_default();
        Self {
            scripts,
            candidates,
            catalog: Some(catalog.clone()),
            relative: relative.to_owned(),
            names,
            keys,
            direct: Some(direct),
        }
    }

    pub fn snapshot(&self) -> BTreeMap<String, Resources> {
        self.keys.clone()
    }

    pub fn restore(&mut self, previous: BTreeMap<String, Resources>) {
        self.keys = previous;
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
            self.catalog.as_deref()?,
            &self.relative,
            &self.names,
            &self.keys,
            self.direct?,
            16,
        )
    }
}
