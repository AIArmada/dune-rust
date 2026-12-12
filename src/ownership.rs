use crate::{
    policy::{Catalog, Metadata, Ownership, Package},
    scope::{Scope, boundary_modules, canonical_modules},
    sql, syntax,
};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use syn::{Expr, Item, LitStr, Meta, Path as SynPath, spanned::Spanned, visit::Visit};

#[derive(Clone, Debug, Serialize)]
pub struct Evidence {
    pub rule: &'static str,
    pub classification: &'static str,
    pub package: String,
    pub package_id: String,
    pub file: String,
    pub line: u64,
    pub column: u64,
    pub feature: Option<String>,
    pub resource: Option<String>,
    pub domain: Option<String>,
    pub owner: Option<Ownership>,
    pub message: String,
}

fn parts(path: &SynPath) -> Vec<String> {
    path.segments
        .iter()
        .map(|part| part.ident.to_string())
        .collect()
}

fn unwrap(expression: &Expr) -> &Expr {
    match expression {
        Expr::Await(value) => unwrap(&value.base),
        Expr::Try(value) => unwrap(&value.expr),
        Expr::Paren(value) => unwrap(&value.expr),
        Expr::Group(value) => unwrap(&value.expr),
        _ => expression,
    }
}

fn inline_async(expression: &Expr) -> Option<&syn::ExprAsync> {
    match expression {
        Expr::Async(future) => Some(future),
        Expr::Paren(value) => inline_async(&value.expr),
        Expr::Group(value) => inline_async(&value.expr),
        _ => None,
    }
}

fn chain<'a>(expression: &'a Expr, methods: &mut Vec<&'a syn::ExprMethodCall>) -> &'a Expr {
    let expression = unwrap(expression);
    if let Expr::MethodCall(method) = expression {
        methods.push(method);
        chain(&method.receiver, methods)
    } else {
        expression
    }
}

fn mutation(name: &str) -> bool {
    matches!(
        name,
        "insert"
            | "insert_get_id"
            | "insert_or_ignore"
            | "upsert"
            | "update"
            | "update_values"
            | "update_or_insert"
            | "delete"
            | "delete_quietly"
            | "destroy"
            | "increment"
            | "decrement"
            | "create"
            | "first_or_create"
            | "update_or_create"
            | "save"
            | "attach"
            | "detach"
            | "sync"
            | "toggle"
            | "insert_returning_id"
            | "insert_returning"
            | "insert_returning_all"
            | "insert_returning_as"
            | "insert_returning_all_as"
            | "update_returning"
            | "update_returning_all"
            | "update_returning_as"
            | "update_returning_all_as"
            | "delete_returning"
            | "delete_returning_all"
            | "delete_returning_as"
            | "delete_returning_all_as"
    )
}

fn modifier(name: &str) -> bool {
    matches!(
        name,
        "filter"
            | "select"
            | "add_select"
            | "order_by"
            | "oldest"
            | "latest"
            | "limit"
            | "offset"
            | "distinct"
            | "group_by"
    )
}

fn read(name: &str) -> bool {
    lookup(name)
        || matches!(
            name,
            "get"
                | "all"
                | "count"
                | "exists"
                | "pluck"
                | "value"
                | "sum"
                | "avg"
                | "min"
                | "max"
                | "paginate"
        )
}

fn lookup(name: &str) -> bool {
    matches!(
        name,
        "first" | "first_or_fail" | "find" | "find_or_fail" | "first_where"
    )
}

fn model_table(item: &syn::ItemStruct, scope: &Scope) -> Option<Option<String>> {
    let attr = item.attrs.iter().find(|attr| {
        scope
            .native(attr.path())
            .is_some_and(|path| path == ["laravel", "model", "model"])
    })?;
    let mut table = None;
    let mut opaque = false;
    if let Meta::List(_) = &attr.meta
        && attr
            .parse_nested_meta(|meta| {
                if meta.path.is_ident("table") {
                    if table.is_some() {
                        opaque = true;
                    }
                    let value: LitStr = meta.value()?.parse()?;
                    table = Some(value.value());
                } else {
                    opaque = true;
                    return Err(meta.error("unresolved model options"));
                }
                Ok(())
            })
            .is_err()
    {
        opaque = true;
    }
    Some(
        table
            .filter(|name| !opaque && crate::policy::valid_name(name))
            .map(|name| format!("table:{name}")),
    )
}

pub(crate) type Models = BTreeMap<Vec<String>, Option<String>>;

pub(crate) fn models(files: &[(String, syn::File)], aliases: &BTreeSet<String>) -> Models {
    let by_path: BTreeMap<_, _> = files
        .iter()
        .map(|(path, file)| (path.as_str(), file))
        .collect();
    let mut models = BTreeMap::new();
    for (module, path) in canonical_modules(files) {
        let Some(file) = by_path.get(path.as_str()) else {
            continue;
        };
        let scope = Scope::build(file, &path, aliases);
        for item in &file.items {
            if let Item::Struct(item) = item
                && let Some(table) = model_table(item, &scope)
            {
                let mut identity = module.clone();
                identity.push(item.ident.to_string());
                models.insert(identity, table);
            }
        }
    }
    models
}

struct Checker<'a> {
    package: &'a Package,
    metadata: &'a Metadata,
    workspace_modules: &'a BTreeMap<String, BTreeMap<Vec<String>, String>>,
    catalog: &'a Catalog,
    file: &'a str,
    feature: Option<String>,
    scope: Scope,
    workspace_models: &'a BTreeMap<String, Models>,
    modules: &'a BTreeMap<Vec<String>, String>,
    findings: Vec<Evidence>,
    locals: BTreeMap<String, Option<String>>,
    selected_connection: bool,
    position: proc_macro2::LineColumn,
}

impl Checker<'_> {
    fn report(
        &mut self,
        rule: &'static str,
        classification: &'static str,
        message: String,
        resource: Option<String>,
        domain: Option<String>,
        owner: Option<Ownership>,
    ) {
        self.findings.push(Evidence {
            rule,
            classification,
            package: self.package.name.clone(),
            package_id: self.package.id.clone(),
            file: self.file.into(),
            line: self.position.line as u64,
            column: self.position.column as u64 + 1,
            feature: self.feature.clone(),
            resource,
            domain,
            owner,
            message,
        });
    }

    fn unknown(&mut self, message: impl Into<String>) {
        self.report(
            "ownership-unknown",
            "unknown",
            message.into(),
            None,
            None,
            None,
        );
    }

    fn connection_candidate(&mut self, resource: String) {
        self.report(
            "ownership-unknown",
            "unknown",
            format!("native database connection is unresolved for {resource}"),
            Some(resource),
            None,
            None,
        );
    }

    fn database_resource(&mut self, resource: String, explicit_connection: bool) {
        if explicit_connection {
            self.connection_candidate(resource);
        } else {
            self.resource(resource);
        }
    }

    fn detached_execution(&mut self, captures: bool, visit: impl FnOnce(&mut Self)) {
        let selected = std::mem::take(&mut self.selected_connection);
        let locals = std::mem::take(&mut self.locals);
        if captures {
            self.locals = locals.keys().map(|name| (name.clone(), None)).collect();
        }
        visit(self);
        self.locals = locals;
        self.selected_connection = selected;
    }

    fn resource(&mut self, resource: String) {
        if self.selected_connection && resource.starts_with("table:") {
            self.connection_candidate(resource);
            return;
        }
        let owners: Vec<_> = self
            .catalog
            .owners(self.package, &resource)
            .into_iter()
            .cloned()
            .collect();
        for domain in self.catalog.domains(self.package) {
            let owner = owners.iter().find(|owner| owner.domain == domain);
            match owner {
                Some(owner)
                    if owner.package_id == self.package.id
                        && self.feature.as_deref() == Some(owner.feature.as_str()) => {}
                Some(owner) => self.report(
                    "write-owner",
                    "violation",
                    format!(
                        "direct mutation of {resource} owned by {}::{} in {domain}",
                        owner.package, owner.feature
                    ),
                    Some(resource.clone()),
                    Some(domain),
                    Some(owner.clone()),
                ),
                None => self.report(
                    "ownership-unknown",
                    "unknown",
                    format!("undeclared logical resource {resource} in {domain}"),
                    Some(resource.clone()),
                    Some(domain),
                    None,
                ),
            }
        }
    }

    fn boundary(&mut self, path: &SynPath) {
        let resolved_local = self.scope.resolve(path);
        let external = self.scope.external(path);
        let target = external
            .as_ref()
            .and_then(|parts| parts.first())
            .and_then(|alias| self.metadata.dependency(self.package, alias));
        let (target, resolved, modules) = if let Some(target) = target {
            let Some(modules) = self.workspace_modules.get(&target.id) else {
                return;
            };
            (
                target,
                external
                    .unwrap_or_default()
                    .into_iter()
                    .skip(1)
                    .collect::<Vec<_>>(),
                modules,
            )
        } else if let Some(resolved) = resolved_local {
            (self.package, resolved, self.modules)
        } else {
            return;
        };
        let [root, feature, rest @ ..] = resolved.as_slice() else {
            return;
        };
        if root != "features"
            || rest.is_empty()
            || (target.id == self.package.id && self.feature.as_deref() == Some(feature.as_str()))
        {
            return;
        }
        let Some(features) = self.catalog.local_features(target) else {
            return;
        };
        if !features.contains(&feature.as_str()) {
            return;
        }
        let found = (3..=resolved.len())
            .rev()
            .find_map(|length| modules.get(&resolved[..length]));
        if let Some(file) = found {
            let prefix = format!("src/features/{feature}/");
            if let Some(relative) = file.strip_prefix(&prefix)
                && !self.catalog.exported(target, feature, relative)
            {
                self.report(
                    "module-boundary",
                    "violation",
                    format!(
                        "private dependency on {}::{}",
                        target.name,
                        resolved.join("::")
                    ),
                    None,
                    None,
                    None,
                );
            }
        } else if rest[0] != "api" {
            self.report(
                "boundary-unknown",
                "unknown",
                format!(
                    "unresolved cross-feature dependency {}",
                    resolved.join("::")
                ),
                None,
                None,
                None,
            );
        }
    }

    fn model(&self, path: &SynPath) -> Option<Option<String>> {
        if let Some(external) = self.scope.external(path)
            && let Some(target) = external
                .first()
                .and_then(|alias| self.metadata.dependency(self.package, alias))
        {
            return self
                .workspace_models
                .get(&target.id)?
                .get(&external[1..])
                .cloned();
        }
        let resolved = self.scope.resolve(path)?;
        self.workspace_models
            .get(&self.package.id)?
            .get(&resolved)
            .cloned()
    }

    fn lookup_resource(&self, expression: &Expr) -> Option<Option<String>> {
        let mut methods = Vec::new();
        let Expr::Call(call) = chain(expression, &mut methods) else {
            return None;
        };
        let Expr::Path(path) = unwrap(&call.func) else {
            return None;
        };
        let mut model = path.path.clone();
        let operation = model.segments.pop()?.into_value().ident.to_string();
        let table = self.model(&model)?;
        let names: Vec<_> = methods
            .iter()
            .rev()
            .map(|method| method.method.to_string())
            .collect();
        let direct = if operation == "query" {
            names.last().is_some_and(|name| lookup(name))
                && names[..names.len() - 1].iter().all(|name| modifier(name))
        } else {
            lookup(&operation) && names.is_empty()
        };
        Some(table.filter(|_| direct))
    }

    fn local_call(&mut self, path: &SynPath, methods: &[&syn::ExprMethodCall]) -> bool {
        let Some(name) = path.get_ident().map(ToString::to_string) else {
            return false;
        };
        let Some(table) = self.locals.get(&name).cloned() else {
            return false;
        };
        if !methods
            .iter()
            .any(|method| mutation(&method.method.to_string()))
        {
            if methods.iter().any(|method| {
                let name = method.method.to_string();
                !modifier(&name) && !read(&name)
            }) {
                self.unknown(format!(
                    "unresolved native model operation through local {name}"
                ));
                return true;
            }
            return false;
        }
        if methods.len() == 1
            && let Some(table) = table
        {
            self.resource(table);
        } else {
            self.unknown(format!(
                "native model mutation through unresolved local {name}"
            ));
        }
        true
    }

    fn model_call(&mut self, path: &SynPath, methods: &[&syn::ExprMethodCall]) -> bool {
        let mut model = path.clone();
        let Some(operation) = model
            .segments
            .pop()
            .map(|part| part.into_value().ident.to_string())
        else {
            return false;
        };
        let Some(table) = self.model(&model) else {
            return false;
        };
        let names: Vec<_> = methods
            .iter()
            .rev()
            .map(|method| method.method.to_string())
            .collect();
        let writes = mutation(&operation) || names.iter().any(|name| mutation(name));
        if !writes {
            if (operation != "query" && !read(&operation))
                || names.iter().any(|name| !modifier(name) && !read(name))
            {
                self.unknown(format!(
                    "unresolved native model operation {}",
                    parts(path).join("::")
                ));
            }
            return true;
        }
        let direct = if operation == "query" {
            let mut names = names.iter().map(String::as_str).peekable();
            while names.peek().is_some_and(|name| modifier(name)) {
                names.next();
            }
            if names.peek().is_some_and(|name| lookup(name)) {
                names.next();
            }
            names.next().is_some_and(mutation) && names.next().is_none()
        } else if lookup(&operation) {
            names.len() == 1 && mutation(&names[0])
        } else {
            mutation(&operation) && names.is_empty()
        };
        match table.filter(|_| direct) {
            Some(table) => self.resource(table),
            None => self.unknown(format!(
                "unresolved native model mutation {}",
                parts(path).join("::")
            )),
        }
        true
    }

    fn native_call(
        &mut self,
        path: &SynPath,
        args: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
        methods: &[&syn::ExprMethodCall],
    ) -> bool {
        let Some(native) = self.scope.native(path) else {
            return false;
        };
        let [_, domain, operation] = native.as_slice() else {
            return false;
        };
        let names: Vec<_> = methods
            .iter()
            .rev()
            .map(|method| method.method.to_string())
            .collect();
        let first = args
            .first()
            .and_then(syntax::string_literal)
            .map(LitStr::value);
        match (domain.as_str(), operation.as_str()) {
            ("db", "connection" | "default_connection")
                if names.len() == 2
                    && names[0] == "schema"
                    && matches!(
                        names[1].as_str(),
                        "create" | "alter" | "drop" | "drop_if_exists" | "rename"
                    ) =>
            {
                self.report("schema-placement", "violation", "direct native schema mutation in runtime source; use the native migration boundary".into(), None, None, None);
            }
            ("db", "connection" | "default_connection")
                if names.first().is_some_and(|name| name == "table")
                    && names.iter().any(|name| mutation(name)) =>
            {
                let table = methods
                    .last()
                    .and_then(|method| method.args.first())
                    .and_then(syntax::string_literal)
                    .map(LitStr::value)
                    .filter(|name| crate::policy::valid_name(name));
                let direct = names.last().is_some_and(|name| mutation(name))
                    && names[1..names.len() - 1].iter().all(|name| modifier(name));
                if let Some(table) = table.filter(|_| direct) {
                    let resource = format!("table:{table}");
                    self.database_resource(resource, operation == "connection");
                } else {
                    self.unknown("unresolved native connection table mutation");
                }
            }
            ("db", "connection" | "default_connection")
                if names.first().is_some_and(|name| name == "query") =>
            {
                let query = methods
                    .last()
                    .and_then(|method| method.args.first())
                    .and_then(syntax::string_literal)
                    .and_then(|sql| sql::parse(&sql.value()).ok());
                self.sql_query(query, methods, operation == "connection");
            }
            ("db", "table") if names.iter().any(|name| mutation(name)) => {
                let known = names.last().is_some_and(|name| mutation(name))
                    && names[..names.len() - 1].iter().all(|name| modifier(name));
                if let Some(table) = first.filter(|name| known && crate::policy::valid_name(name)) {
                    self.resource(format!("table:{table}"));
                } else {
                    self.unknown("unresolved native table mutation");
                }
            }
            ("db", "table") if names.iter().any(|name| !modifier(name) && !read(name)) => {
                self.unknown("unrecognized native table operation");
            }
            (
                "redis",
                "set" | "setex" | "set_nx" | "del" | "expire" | "incr" | "decr" | "hset" | "hdel"
                | "lpush" | "rpush" | "sadd" | "zadd" | "xadd",
            ) => {
                if let Some(key) = first {
                    if let Some((prefix, _)) = key.split_once(':') {
                        if crate::policy::valid_name(prefix) {
                            self.resource(format!("redis-prefix:{prefix}"));
                        } else {
                            self.unknown("unresolved native Redis namespace");
                        }
                    } else if crate::policy::valid_name(&key) {
                        self.resource(format!("redis-key:{key}"));
                    } else {
                        self.unknown("unresolved native Redis key");
                    }
                } else {
                    self.unknown("dynamic native Redis key");
                }
            }
            (
                "redis",
                "script" | "eval" | "connection" | "default_connection" | "pipeline" | "command",
            ) => self.unknown(
                "native Redis script, connection or pipeline requires behavioral evidence",
            ),
            (
                "redis",
                "get" | "exists" | "ttl" | "pttl" | "hget" | "hgetall" | "smembers" | "sismember"
                | "scard" | "zrange" | "zscore" | "zcard" | "lrange" | "llen" | "mget" | "ping",
            ) if names.is_empty() => {}
            ("redis", _) => self.unknown("unrecognized native Redis operation"),
            ("cache", "store") | ("storage", "disk")
                if names.iter().any(|name| {
                    matches!(
                        name.as_str(),
                        "put"
                            | "add"
                            | "delete"
                            | "forget"
                            | "append"
                            | "increment"
                            | "decrement"
                            | "flush"
                            | "write_stream"
                    )
                }) =>
            {
                if let Some(store) = first.filter(|name| crate::policy::valid_name(name)) {
                    self.resource(format!("store:{store}"));
                } else {
                    self.unknown("unresolved native store mutation");
                }
            }
            ("cache", "store") | ("storage", "disk")
                if names.iter().any(|name| {
                    !matches!(
                        name.as_str(),
                        "get"
                            | "has"
                            | "exists"
                            | "missing"
                            | "size"
                            | "last_modified"
                            | "url"
                            | "temporary_url"
                            | "files"
                            | "all_files"
                            | "directories"
                            | "all_directories"
                            | "read_stream"
                    )
                }) =>
            {
                self.unknown("unrecognized native store operation");
            }
            ("cache", "store") | ("storage", "disk") => {}
            (
                "cache" | "storage",
                "get" | "has" | "exists" | "missing" | "size" | "last_modified" | "url"
                | "temporary_url" | "files" | "all_files" | "directories" | "all_directories"
                | "read_stream",
            ) if names.is_empty() => {}
            ("cache" | "storage", _) => {
                self.unknown("native default store operation requires resource evidence");
            }
            ("db", "using_connection")
                if args.len() == 2 && args.last().and_then(inline_async).is_some() => {}
            (
                "db",
                "connection" | "default_connection" | "using_connection" | "statement"
                | "unprepared",
            ) => self
                .unknown("native database connection or dynamic SQL requires behavioral evidence"),
            _ => {}
        }
        true
    }

    fn sql_query(
        &mut self,
        query: Option<sql::Query>,
        methods: &[&syn::ExprMethodCall],
        explicit_connection: bool,
    ) {
        match query {
            Some(query) if query.operation == sql::Operation::Select => {}
            Some(query)
                if methods
                    .iter()
                    .any(|method| mutation(&method.method.to_string())) =>
            {
                self.database_resource(format!("table:{}", query.table), explicit_connection);
            }
            Some(query) if explicit_connection || self.selected_connection => {
                self.connection_candidate(format!("table:{}", query.table));
            }
            _ => self.unknown("unresolved native SQL target or execution form"),
        }
    }

    fn native_macro(&mut self, mac: &syn::Macro, methods: &[&syn::ExprMethodCall]) -> bool {
        let Some(native) = self.scope.native(&mac.path) else {
            return false;
        };
        match native
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice()
        {
            ["laravel", "db", "query"] => {
                let args = mac.parse_body_with(
                    syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated,
                );
                if let Ok(args) = args {
                    let parsed = match args.len() {
                        1 | 2 => args.last().and_then(syntax::string_literal),
                        _ => None,
                    }
                    .and_then(|sql| sql::parse(&sql.value()).ok());
                    self.sql_query(parsed, methods, args.len() == 2);
                    for arg in &args {
                        self.visit_expr(arg);
                    }
                } else {
                    self.unknown("unresolved native SQL target or execution form");
                }
                true
            }
            ["laravel", "model", "create"] => {
                if let Ok(Expr::Struct(model)) = mac.parse_body::<Expr>()
                    && model.rest.is_none()
                    && model
                        .fields
                        .iter()
                        .all(|field| !matches!(field.expr, Expr::Struct(_) | Expr::Array(_)))
                    && let Some(Some(table)) = self.model(&model.path)
                {
                    self.resource(table);
                } else {
                    self.unknown("unresolved native model creation or nested relationship");
                }
                if let Ok(expression) = mac.parse_body::<Expr>() {
                    self.visit_expr(&expression);
                }
                true
            }
            ["laravel", "model", "update"] => {
                let target = mac.parse_body_with(|input: syn::parse::ParseStream<'_>| {
                    let receiver = input.call(Expr::parse_without_eager_brace)?;
                    let content;
                    syn::braced!(content in input);
                    let fields =
                        content.parse_terminated(|input| input.parse::<Expr>(), syn::Token![,])?;
                    Ok((receiver, fields))
                });
                let table = target.as_ref().ok().and_then(|(receiver, _)| {
                    if let Expr::Path(path) = receiver {
                        return path
                            .path
                            .get_ident()
                            .and_then(|ident| self.locals.get(&ident.to_string()))
                            .cloned()
                            .flatten();
                    }
                    let mut methods = Vec::new();
                    let Expr::Call(call) = chain(receiver, &mut methods) else {
                        return None;
                    };
                    let Expr::Path(path) = unwrap(&call.func) else {
                        return None;
                    };
                    let mut model = path.path.clone();
                    let operation = model.segments.pop()?.into_value().ident.to_string();
                    if operation == "query"
                        && methods
                            .iter()
                            .all(|method| modifier(&method.method.to_string()))
                    {
                        self.model(&model).flatten()
                    } else {
                        None
                    }
                });
                if let Some(table) = table {
                    self.resource(table);
                } else {
                    self.unknown("native model update macro requires receiver/connection evidence");
                }
                if let Ok((receiver, fields)) = target {
                    self.visit_expr(&receiver);
                    for field in fields {
                        self.visit_expr(&field);
                    }
                }
                true
            }
            _ => false,
        }
    }

    fn use_tree(&mut self, tree: &syn::UseTree, prefix: &mut Vec<String>) {
        match tree {
            syn::UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.use_tree(&path.tree, prefix);
                prefix.pop();
            }
            syn::UseTree::Group(group) => {
                for item in &group.items {
                    self.use_tree(item, prefix);
                }
            }
            syn::UseTree::Name(name) => {
                let mut path = prefix.clone();
                if name.ident != "self" {
                    path.push(name.ident.to_string());
                }
                if let Ok(path) = syn::parse_str::<SynPath>(&path.join("::")) {
                    self.boundary(&path);
                }
            }
            syn::UseTree::Rename(name) => {
                let mut path = prefix.clone();
                if name.ident != "self" {
                    path.push(name.ident.to_string());
                }
                if let Ok(path) = syn::parse_str::<SynPath>(&path.join("::")) {
                    self.boundary(&path);
                }
            }
            syn::UseTree::Glob(_) => {
                if let Ok(path) = syn::parse_str::<SynPath>(&prefix.join("::")) {
                    self.boundary(&path);
                }
            }
        }
    }
}

impl<'ast> Visit<'ast> for Checker<'_> {
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        let previous = std::mem::replace(&mut self.position, item.span().start());
        self.use_tree(&item.tree, &mut Vec::new());
        self.position = previous;
    }
    fn visit_path(&mut self, path: &'ast SynPath) {
        let previous = std::mem::replace(&mut self.position, path.span().start());
        self.boundary(path);
        syn::visit::visit_path(self, path);
        self.position = previous;
    }
    fn visit_block(&mut self, block: &'ast syn::Block) {
        let previous = self.locals.clone();
        for statement in &block.stmts {
            let binding = if let syn::Stmt::Local(local) = statement
                && let syn::Pat::Ident(pattern) = &local.pat
                && pattern.subpat.is_none()
            {
                let name = pattern.ident.to_string();
                let table = local.init.as_ref().and_then(|init| {
                    self.lookup_resource(&init.expr).or_else(|| {
                        let Expr::Path(path) = unwrap(&init.expr) else {
                            return None;
                        };
                        let name = path.path.get_ident()?.to_string();
                        self.locals.contains_key(&name).then_some(None)
                    })
                });
                Some((name, table))
            } else {
                None
            };
            let expression = match statement {
                syn::Stmt::Expr(expression, _) => Some(expression),
                syn::Stmt::Local(local) => local.init.as_ref().map(|init| init.expr.as_ref()),
                _ => None,
            };
            let direct = if let Some(expression) = expression {
                let mut methods = Vec::new();
                match chain(expression, &mut methods) {
                    Expr::Path(_) => methods.len() == 1,
                    Expr::Macro(mac) => self
                        .scope
                        .native(&mac.mac.path)
                        .is_some_and(|path| path == ["laravel", "model", "update"]),
                    _ => false,
                }
            } else if let syn::Stmt::Macro(statement) = statement {
                self.scope
                    .native(&statement.mac.path)
                    .is_some_and(|path| path == ["laravel", "model", "update"])
            } else {
                false
            };
            if !direct {
                for table in self.locals.values_mut() {
                    *table = None;
                }
            }
            self.visit_stmt(statement);
            for table in self.locals.values_mut() {
                *table = None;
            }
            if let Some((name, table)) = binding {
                if let Some(table) = table {
                    self.locals.insert(name, table);
                } else if self.locals.contains_key(&name) {
                    self.locals.insert(name, None);
                }
            }
        }
        self.locals = previous;
    }

    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        if syntax::test_only(&function.attrs) {
            return;
        }
        let scope = self.scope.for_function(function);
        let previous = std::mem::replace(&mut self.scope, scope);
        self.detached_execution(false, |checker| {
            syn::visit::visit_item_fn(checker, function);
        });
        self.scope = previous;
    }
    fn visit_impl_item_fn(&mut self, function: &'ast syn::ImplItemFn) {
        if !syntax::test_only(&function.attrs) {
            self.detached_execution(false, |checker| {
                syn::visit::visit_impl_item_fn(checker, function);
            });
        }
    }
    fn visit_trait_item_fn(&mut self, function: &'ast syn::TraitItemFn) {
        if !syntax::test_only(&function.attrs) {
            self.detached_execution(false, |checker| {
                syn::visit::visit_trait_item_fn(checker, function);
            });
        }
    }
    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        self.detached_execution(true, |checker| {
            syn::visit::visit_expr_closure(checker, closure);
        });
    }
    fn visit_expr_async(&mut self, future: &'ast syn::ExprAsync) {
        self.detached_execution(true, |checker| {
            syn::visit::visit_expr_async(checker, future);
        });
    }
    fn visit_item_mod(&mut self, module: &'ast syn::ItemMod) {
        if syntax::test_only(&module.attrs) {
            return;
        }
        if module.content.is_some() {
            let scope = self.scope.for_inline_module(module);
            let previous = std::mem::replace(&mut self.scope, scope);
            self.detached_execution(false, |checker| {
                syn::visit::visit_item_mod(checker, module);
            });
            self.scope = previous;
        }
    }
    fn visit_expr(&mut self, expression: &'ast Expr) {
        let previous_position = std::mem::replace(&mut self.position, expression.span().start());
        if let Expr::Await(awaited) = expression
            && let Some(future) = inline_async(&awaited.base)
        {
            syn::visit::visit_expr_async(self, future);
            self.position = previous_position;
            return;
        }
        let mut methods = Vec::new();
        let root = chain(expression, &mut methods);
        let handled = match root {
            Expr::Call(call) => {
                if let Expr::Path(path) = unwrap(&call.func) {
                    self.boundary(&path.path);
                    if self.model_call(&path.path, &methods)
                        || self.native_call(&path.path, &call.args, &methods)
                    {
                        let selected = self
                            .scope
                            .native(&path.path)
                            .is_some_and(|path| path == ["laravel", "db", "using_connection"]);
                        for (index, arg) in call.args.iter().enumerate() {
                            if selected
                                && call.args.len() == 2
                                && index == 1
                                && let Some(future) = inline_async(arg)
                            {
                                let previous = self.selected_connection;
                                self.selected_connection = true;
                                syn::visit::visit_expr_async(self, future);
                                self.selected_connection = previous;
                            } else {
                                self.visit_expr(arg);
                            }
                        }
                        true
                    } else {
                        false
                    }
                } else {
                    false
                }
            }
            Expr::Macro(mac) => self.native_macro(&mac.mac, &methods),
            Expr::Path(path) => self.local_call(&path.path, &methods),
            _ => false,
        };
        if handled {
            for method in methods {
                for arg in &method.args {
                    self.visit_expr(arg);
                }
            }
        } else {
            syn::visit::visit_expr(self, expression);
        }
        self.position = previous_position;
    }
    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        let previous = std::mem::replace(&mut self.position, mac.span().start());
        self.native_macro(mac, &[]);
        self.position = previous;
    }
}

pub fn check(
    metadata: &Metadata,
    package: &Package,
    catalog: &Catalog,
    files: &[(String, syn::File)],
    workspace_modules: &BTreeMap<String, BTreeMap<Vec<String>, String>>,
    workspace_models: &BTreeMap<String, Models>,
) -> Vec<Evidence> {
    let aliases = metadata.native_aliases(package);
    let modules = boundary_modules(files);
    let Some(root) = package.manifest_path.parent() else {
        return Vec::new();
    };
    let mut findings = Vec::new();
    for (relative, file) in files {
        let path = root.join(Path::new(relative));
        let mut checker = Checker {
            package,
            metadata,
            workspace_modules,
            catalog,
            file: relative,
            feature: catalog.caller_feature(package, &path),
            scope: Scope::build(file, relative, &aliases),
            workspace_models,
            modules: &modules,
            findings: Vec::new(),
            locals: BTreeMap::new(),
            selected_connection: false,
            position: proc_macro2::LineColumn { line: 1, column: 0 },
        };
        checker.visit_file(file);
        findings.extend(checker.findings);
    }
    findings
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn inspect(source: &str) -> Vec<Evidence> {
        let root = std::env::temp_dir();
        let metadata: Metadata = serde_json::from_value(json!({
            "workspace_root":root, "build_directory":root.join("target"),
            "workspace_members":["app"], "packages":[{"id":"app","name":"app","manifest_path":root.join("Cargo.toml"),"targets":[],"metadata":{"dune":{"schema":2,"role":"application","features":{"billing":{"owns":["table:invoices"]},"accounts":{"owns":["table:accounts","redis-prefix:accounts"]}}}}},{"id":"framework","name":"laravel-rust","source":"registry","manifest_path":root.join("framework/Cargo.toml"),"targets":[],"metadata":{}}],
            "resolve":{"nodes":[{"id":"app","deps":[{"pkg":"framework","name":"laravel","dep_kinds":[{"kind":null}]},{"pkg":"framework","name":"framework","dep_kinds":[{"kind":null}]}]},{"id":"framework","deps":[]}]}
        })).unwrap();
        let (catalog, findings) = Catalog::build(&metadata);
        assert!(findings.is_empty(), "{findings:?}");
        let files = [
            ("src/lib.rs", "mod features;"),
            ("src/features/mod.rs", "mod accounts; mod billing;"),
            ("src/features/accounts/mod.rs", "mod actions;"),
            (
                "src/features/accounts/actions.rs",
                "pub(crate) fn secret() {}",
            ),
            ("src/features/billing/mod.rs", "mod actions; mod models;"),
            (
                "src/features/billing/models.rs",
                r#"use laravel::model::model; #[model(table = "accounts")] struct Account {}"#,
            ),
            ("src/features/billing/actions.rs", source),
        ]
        .map(|(path, source)| (path.into(), syn::parse_file(source).unwrap()));
        let package = metadata.members().next().unwrap();
        let workspace_models = BTreeMap::from([(
            package.id.clone(),
            models(&files, &metadata.native_aliases(package)),
        )]);
        check(
            &metadata,
            package,
            &catalog,
            &files,
            &BTreeMap::new(),
            &workspace_models,
        )
    }

    #[test]
    fn native_test_boundaries_do_not_exempt_runtime_helpers() {
        let findings = inspect(
            r#"#[cfg(test)]
            mod test_support {
                async fn exercise() {
                    laravel::db::table("accounts").delete().await;
                }
            }
            #[cfg(all(test, unix))]
            async fn test_helper() {
                laravel::db::table("accounts").delete().await;
            }
            #[cfg(any(test, unix))]
            async fn mixed_helper() {
                laravel::db::table("accounts").delete().await;
            }
            mod tests {
                async fn runtime_helper() {
                    laravel::db::table("accounts").delete().await;
                }
            }
            "#,
        );
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(findings.iter().all(|row| row.rule == "write-owner"
            && row.classification == "violation"
            && row.resource.as_deref() == Some("table:accounts")));
    }

    #[test]
    fn cross_crate_models_follow_cargo_dependency_aliases() {
        let root = std::env::temp_dir();
        let metadata: Metadata = serde_json::from_value(json!({
            "workspace_root":root, "build_directory":root.join("target"),
            "workspace_members":["app","billing"],
            "packages":[
                {"id":"app","name":"app","manifest_path":root.join("app/Cargo.toml"),"targets":[],"metadata":{"dune":{"schema":2,"role":"application","owns":[]}}},
                {"id":"billing","name":"billing","manifest_path":root.join("billing/Cargo.toml"),"targets":[],"metadata":{"dune":{"schema":2,"role":"package","owns":["table:invoices"]}}},
                {"id":"framework","name":"laravel-rust","source":"registry","manifest_path":root.join("framework/Cargo.toml"),"targets":[],"metadata":{}}
            ],
            "resolve":{"nodes":[
                {"id":"app","deps":[{"pkg":"billing","name":"shared","dep_kinds":[{"kind":null}]}]},
                {"id":"billing","deps":[{"pkg":"framework","name":"framework","dep_kinds":[{"kind":null}]}]},
                {"id":"framework","deps":[]}
            ]}
        })).unwrap();
        let (catalog, findings) = Catalog::build(&metadata);
        assert!(findings.is_empty(), "{findings:?}");
        let app = metadata
            .members()
            .find(|package| package.id == "app")
            .unwrap();
        let billing = metadata
            .members()
            .find(|package| package.id == "billing")
            .unwrap();
        let billing_files = [(
            "src/lib.rs".into(),
            syn::parse_file(r#"use framework::prelude::*; use framework::model::model; #[model(table = "invoices")] pub struct Invoice {}"#).unwrap(),
        )];
        let files = [(
            "src/lib.rs".into(),
            syn::parse_file("use shared::Invoice; async fn process() { Invoice::find_or_fail(1).await?.delete().await?; shared::Invoice::query().delete().await?; }").unwrap(),
        )];
        let workspace_models = BTreeMap::from([(
            billing.id.clone(),
            models(&billing_files, &metadata.native_aliases(billing)),
        )]);
        let findings = check(
            &metadata,
            app,
            &catalog,
            &files,
            &BTreeMap::new(),
            &workspace_models,
        );
        assert_eq!(
            findings
                .iter()
                .filter(|row| row.rule == "write-owner"
                    && row.resource.as_deref() == Some("table:invoices"))
                .count(),
            2,
            "{findings:?}"
        );
    }

    #[test]
    fn direct_foreign_mutations_and_private_imports_are_violations() {
        let findings = inspect(
            r#"use framework::db; use crate::features::accounts::actions::secret; async fn process() { db::table("accounts").delete().await; db::table("invoices").delete().await; laravel::redis::set("accounts:1","x").await; }"#,
        );
        assert!(
            findings
                .iter()
                .any(|row| row.rule == "module-boundary" && row.classification == "violation")
        );
        assert!(
            findings
                .iter()
                .any(|row| row.resource.as_deref() == Some("table:accounts")
                    && row.classification == "violation")
        );
        assert!(findings.iter().any(|row| row.resource.as_deref()
            == Some("redis-prefix:accounts")
            && row.classification == "violation"));
        assert!(
            !findings
                .iter()
                .any(|row| row.resource.as_deref() == Some("table:invoices"))
        );
    }

    #[test]
    fn direct_model_lookup_writes_are_not_lost_in_local_bindings() {
        let findings = inspect(
            "use super::models::Account; async fn process() { let account = Account::find_or_fail(1).await.unwrap(); account.delete().await; }",
        );
        assert!(findings.iter().any(|row| row.classification == "unknown"));
        let findings = inspect(
            "use super::models::Account; async fn process() { let account = Account::find_or_fail(1).await?; account.delete().await?; }",
        );
        assert!(findings.iter().any(|row| row.classification == "violation"
            && row.resource.as_deref() == Some("table:accounts")));
    }

    #[test]
    fn direct_local_mutation_forms_preserve_foreign_ownership() {
        for mutation in [
            "update!(account { cents }).await?;",
            "account.update(changes).await?;",
            "account.increment(\"balance\", 1).await?;",
            "let _ = account.delete().await?;",
        ] {
            let findings = inspect(&format!(
                "use super::models::Account; use laravel::model::update; async fn process() {{ let account = Account::find_or_fail(1).await?; {mutation} }}"
            ));
            assert!(
                findings.iter().any(|row| row.rule == "write-owner"
                    && row.resource.as_deref() == Some("table:accounts")),
                "{mutation}: {findings:?}"
            );
        }
    }

    #[test]
    fn detached_sql_and_opaque_native_calls_are_not_silent() {
        let findings = inspect(
            r#"use laravel::db; async fn process() { let q = db::query!("DELETE FROM accounts WHERE id = {id}"); q.delete().await?; db::table("accounts").frobnicate().await?; laravel::redis::set(helper(), "value").await?; }"#,
        );
        assert!(
            findings
                .iter()
                .filter(|row| row.rule == "ownership-unknown")
                .count()
                >= 3
        );
        assert!(findings.iter().all(|row| row.classification == "unknown"));
    }

    #[test]
    fn indirect_local_and_opaque_store_operations_require_evidence() {
        let findings = inspect(
            r#"use super::models::Account; async fn process() {
                let account = Account::find_or_fail(1).await?;
                let copy = account;
                copy.delete().await?;
                laravel::redis::srem("accounts:set", "value").await?;
                laravel::redis::zrem("accounts:set", "value").await?;
                laravel::redis::incrby("accounts:count", 2).await?;
                laravel::cache::store("reports").custom_mutation().await?;
                laravel::storage::disk("reports").custom_mutation().await?;
                laravel::cache::custom_mutation().await?;
                laravel::redis::get("accounts:1").await?;
                laravel::cache::store("reports").get("key").await?;
            }"#,
        );
        assert_eq!(findings.len(), 7, "{findings:?}");
        assert!(findings.iter().all(|row| row.classification == "unknown"));
    }

    #[test]
    fn direct_runtime_schema_placement_is_distinct_from_native_queries() {
        let findings = inspect(
            r#"async fn process() { laravel::db::default_connection()?.schema().create("accounts", |table| { table.id(); }).await?; }"#,
        );
        assert!(
            findings
                .iter()
                .any(|row| row.rule == "schema-placement" && row.classification == "violation")
        );
    }

    #[test]
    fn selected_connections_retain_candidates_without_default_domain_proof() {
        let findings = inspect(
            r#"use laravel::db; use super::models::Account;
            async fn process() {
                db::connection("other")?.table("accounts").delete().await?;
                db::connection(name)?.table("invoices").delete().await?;
                db::query!(tx, "DELETE FROM accounts WHERE id = {id}").delete().await?;
                db::connection("other")?.query("DELETE FROM accounts WHERE id = 1").delete().await?;
                db::using_connection("other", async {
                    db::table("accounts").delete().await?;
                    Account::query().delete().await?;
                }).await;
                db::default_connection()?.table("accounts").delete().await?;
                db::default_connection()?.query("DELETE FROM accounts WHERE id = 1").delete().await?;
                db::table("accounts").delete().await?;
                db::using_connection("other", {
                    db::table("accounts").delete().await?;
                    async {}
                }).await;
                db::using_connection("other", (async {
                    db::table("accounts").delete().await?;
                    async {}
                }).await).await;
            }"#,
        );
        let candidates: Vec<_> = findings
            .iter()
            .filter(|row| row.resource.is_some() && row.classification == "unknown")
            .collect();
        assert_eq!(candidates.len(), 6, "{findings:?}");
        assert!(
            candidates
                .iter()
                .all(|row| row.domain.is_none() && row.owner.is_none())
        );
        assert_eq!(
            findings
                .iter()
                .filter(|row| row.rule == "write-owner")
                .count(),
            5,
            "{findings:?}"
        );
        let positions: BTreeSet<_> = candidates
            .iter()
            .map(|row| (row.line, row.column))
            .collect();
        assert_eq!(positions.len(), candidates.len());
        let nested = inspect(
            r#"async fn process() {
                laravel::db::using_connection("other", async {
                    async fn later() {
                        laravel::db::table("accounts").delete().await?;
                    }
                }).await;
            }"#,
        );
        assert!(
            nested.iter().any(|row| row.rule == "write-owner"
                && row.resource.as_deref() == Some("table:accounts"))
        );
    }

    #[test]
    fn selected_scope_does_not_leak_to_deferred_execution() {
        let findings = inspect(
            r#"async fn process() {
                laravel::db::using_connection("other", async {
                    struct Later;
                    impl Later {
                        async fn run() {
                            laravel::db::table("accounts").delete().await;
                        }
                    }
                    trait Deferred {
                        async fn run() {
                            laravel::db::table("accounts").delete().await;
                        }
                    }
                    mod nested {
                        use framework::db as nested_db;
                        async fn run() {
                            laravel::db::table("accounts").delete().await;
                            nested_db::table("accounts").delete().await;
                        }
                    }
                    let deferred = || async {
                        laravel::db::table("accounts").delete().await;
                    };
                    let detached_future = async {
                        laravel::db::table("accounts").delete().await;
                    };
                    (async {
                        laravel::db::table("accounts").delete().await;
                    }).await;
                    laravel::db::table("accounts").delete().await;
                }).await;
            }"#,
        );
        assert_eq!(findings.len(), 8, "{findings:?}");
        assert_eq!(
            findings
                .iter()
                .filter(|row| row.rule == "write-owner")
                .count(),
            6,
            "{findings:?}"
        );
        assert!(
            findings[6..]
                .iter()
                .all(|row| row.classification == "unknown")
        );
    }

    #[test]
    fn recognized_scopes_do_not_duplicate_evidence() {
        let findings = inspect(
            r#"async fn process() {
                laravel::db::using_connection("other", async {
                    laravel::db::table("accounts").get().await;
                }).await;
                laravel::db::using_connection("other", async {
                    laravel::db::table("accounts").delete().await;
                }).await;
                laravel::db::using_connection("other", opaque_future()).await;
            }"#,
        );
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert_eq!(findings[0].resource.as_deref(), Some("table:accounts"));
        assert!(findings[1].resource.is_none());
        assert!(findings.iter().all(|row| row.classification == "unknown"));
    }

    #[test]
    fn sql_macro_preserves_argument_evidence_and_trailing_commas() {
        let findings = inspect(
            r#"async fn process() {
                laravel::db::query!("DELETE FROM accounts",).delete().await;
                laravel::db::query!(tx, "DELETE FROM accounts",).delete().await;
                laravel::db::query!({
                    laravel::db::table("accounts").delete().await;
                    tx
                }, dynamic_sql,).delete().await;
            }"#,
        );
        assert_eq!(findings.len(), 4, "{findings:?}");
        assert_eq!(findings[0].classification, "violation");
        assert_eq!(findings[1].resource.as_deref(), Some("table:accounts"));
        assert_eq!(findings[1].classification, "unknown");
        assert!(findings[2].resource.is_none());
        assert_eq!(findings[3].classification, "violation");
    }

    #[test]
    fn dynamic_native_operations_remain_unknown() {
        let findings = inspect(
            r#"use laravel::db; use crate::features::accounts::missing::item; async fn process() { db::table(name).delete().await; db::table("unclaimed").delete().await; laravel::redis::set(key,"x").await; laravel::resolve::<Payment>().await; }"#,
        );
        assert!(findings.iter().any(|row| row.rule == "boundary-unknown"));
        assert!(findings.iter().any(|row| row.rule == "ownership-unknown"
            && row.resource.as_deref() == Some("table:unclaimed")));
        assert!(findings.iter().all(|row| row.classification == "unknown"));
    }
}
