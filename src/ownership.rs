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
    pub reason: Option<&'static str>,
    pub model_candidate: Option<String>,
    pub message: String,
}

fn pattern_names(pattern: &syn::Pat, names: &mut Vec<String>) {
    match pattern {
        syn::Pat::Ident(pattern) => {
            names.push(pattern.ident.to_string());
            if let Some((_, pattern)) = &pattern.subpat {
                pattern_names(pattern, names);
            }
        }
        syn::Pat::Tuple(pattern) => {
            for element in &pattern.elems {
                pattern_names(element, names);
            }
        }
        syn::Pat::TupleStruct(pattern) => {
            for element in &pattern.elems {
                pattern_names(element, names);
            }
        }
        syn::Pat::Struct(pattern) => {
            for field in &pattern.fields {
                pattern_names(&field.pat, names);
            }
        }
        syn::Pat::Slice(pattern) => {
            for element in &pattern.elems {
                pattern_names(element, names);
            }
        }
        syn::Pat::Reference(pattern) => pattern_names(&pattern.pat, names),
        syn::Pat::Type(pattern) => pattern_names(&pattern.pat, names),
        syn::Pat::Or(pattern) => {
            for case in &pattern.cases {
                pattern_names(case, names);
            }
        }
        syn::Pat::Paren(pattern) => pattern_names(&pattern.pat, names),
        _ => {}
    }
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

fn sql_read_terminal(name: &str) -> bool {
    matches!(
        name,
        "select"
            | "select_one"
            | "select_as"
            | "select_one_as"
            | "scalar"
            | "select_result_sets"
            | "each"
            | "each_as"
            | "cursor"
            | "cursor_as"
    )
}

fn sql_preparation(name: &str) -> bool {
    matches!(
        name,
        "bind" | "bind_visible" | "retry_on_lost_connection" | "use_write_connection"
    )
}

fn local_execution(methods: &[&syn::ExprMethodCall]) -> bool {
    let mut executed = false;
    for method in methods {
        let name = method.method.to_string();
        if sql_preparation(&name) {
            continue;
        }
        if mutation(&name) || sql_read_terminal(&name) || sql_write_terminal(&name) {
            if executed {
                return false;
            }
            executed = true;
        } else {
            return false;
        }
    }
    executed
        || methods
            .iter()
            .all(|method| sql_preparation(&method.method.to_string()))
}

fn query_resource(query: &sql::Query) -> Option<String> {
    (!query.table.is_empty()).then(|| format!("table:{}", query.table))
}

fn sql_write_terminal(name: &str) -> bool {
    matches!(
        name,
        "statement"
            | "unprepared"
            | "insert"
            | "insert_returning"
            | "insert_returning_all"
            | "insert_returning_as"
            | "insert_returning_all_as"
            | "insert_returning_id"
            | "update"
            | "update_returning"
            | "update_returning_all"
            | "update_returning_as"
            | "update_returning_all_as"
            | "delete"
            | "delete_returning"
            | "delete_returning_all"
            | "delete_returning_as"
            | "delete_returning_all_as"
    )
}

#[derive(Clone, Debug)]
pub(crate) struct ModelInfo {
    pub(crate) identity: String,
    pub(crate) table: Option<String>,
    pub(crate) connection: Option<String>,
    pub(crate) retargetable: bool,
    pub(crate) escaped: bool,
}

impl ModelInfo {
    fn candidate(&self) -> String {
        self.identity.clone()
    }

    fn selected_connection(&self) -> bool {
        self.connection.is_some()
    }

    fn unresolved(&self) -> Self {
        Self {
            identity: self.identity.clone(),
            table: None,
            connection: None,
            retargetable: self.retargetable,
            escaped: true,
        }
    }
}

fn model_options(item: &syn::ItemStruct, scope: &Scope) -> Option<ModelInfo> {
    let attr = item.attrs.iter().find(|attr| {
        scope
            .native(attr.path())
            .is_some_and(|path| path == ["laravel", "model", "model"])
    })?;
    let mut table = None;
    let mut connection = None;
    let mut opaque = false;
    let mut retargetable = false;
    if let Meta::List(list) = &attr.meta {
        match list
            .parse_args_with(syn::punctuated::Punctuated::<Meta, syn::Token![,]>::parse_terminated)
        {
            Ok(options) => {
                for option in options {
                    let key = option
                        .path()
                        .get_ident()
                        .map(ToString::to_string)
                        .unwrap_or_default();
                    let literal = match &option {
                        Meta::NameValue(value) => match &value.value {
                            Expr::Lit(value) => match &value.lit {
                                syn::Lit::Str(value) => Some(value.value()),
                                _ => None,
                            },
                            _ => None,
                        },
                        _ => None,
                    };
                    match key.as_str() {
                        "table" => match literal {
                            Some(value) if table.is_none() => table = Some(value),
                            _ => opaque = true,
                        },
                        "connection" => match literal {
                            Some(value) if connection.is_none() => connection = Some(value),
                            _ => opaque = true,
                        },
                        "route_key" | "morph" if literal.is_some() => {}
                        "hooks" if matches!(option, Meta::Path(_)) => retargetable = true,
                        "searchable" => retargetable = true,
                        _ => opaque = true,
                    }
                }
            }
            Err(_) => opaque = true,
        }
    } else if !matches!(&attr.meta, Meta::Path(_)) {
        opaque = true;
    }
    Some(ModelInfo {
        identity: String::new(),
        table: table
            .filter(|name| !opaque && crate::policy::valid_name(name))
            .map(|name| format!("table:{name}")),
        connection: connection.filter(|_| !opaque),
        retargetable: retargetable || opaque,
        escaped: false,
    })
}

pub(crate) type Models = BTreeMap<Vec<String>, ModelInfo>;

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
                && let Some(mut model) = model_options(item, &scope)
            {
                let mut identity = module.clone();
                identity.push(item.ident.to_string());
                model.identity = identity.join("::");
                models.insert(identity, model);
            }
        }
    }
    models
}

#[derive(Clone, Debug)]
struct QueryInfo {
    query: Option<sql::Query>,
    explicit_connection: bool,
    exact_receiver: bool,
    escaped: bool,
}

#[derive(Default)]
struct Details {
    resource: Option<String>,
    domain: Option<String>,
    owner: Option<Ownership>,
    reason: Option<&'static str>,
    model_candidate: Option<String>,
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
    locals: BTreeMap<String, Option<ModelInfo>>,
    queries: BTreeMap<String, QueryInfo>,
    shadowed_receivers: BTreeSet<String>,
    deferred_query: bool,
    escaping: bool,
    selected_connection: bool,
    position: proc_macro2::LineColumn,
}

impl Checker<'_> {
    fn report(
        &mut self,
        rule: &'static str,
        classification: &'static str,
        message: String,
        details: Details,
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
            resource: details.resource,
            domain: details.domain,
            owner: details.owner,
            reason: details.reason,
            model_candidate: details.model_candidate,
            message,
        });
    }

    fn unknown_reason(&mut self, message: impl Into<String>, reason: &'static str) {
        self.report(
            "ownership-unknown",
            "unknown",
            message.into(),
            Details {
                reason: Some(reason),
                ..Details::default()
            },
        );
    }

    fn unknown_candidate(
        &mut self,
        message: impl Into<String>,
        reason: &'static str,
        resource: Option<String>,
        model_candidate: Option<String>,
    ) {
        self.report(
            "ownership-unknown",
            "unknown",
            message.into(),
            Details {
                resource,
                reason: Some(reason),
                model_candidate,
                ..Details::default()
            },
        );
    }

    fn connection_candidate(&mut self, resource: String, model_candidate: Option<String>) {
        self.unknown_candidate(
            format!("native database connection is unresolved for {resource}"),
            "unresolved_connection",
            Some(resource),
            model_candidate,
        );
    }

    fn database_resource(
        &mut self,
        resource: String,
        explicit_connection: bool,
        model_candidate: Option<String>,
    ) {
        if explicit_connection {
            self.connection_candidate(resource, model_candidate);
        } else {
            self.resource(resource, model_candidate);
        }
    }

    fn invalidate_bindings(&mut self, names: &[String]) {
        for name in names {
            self.locals.remove(name);
            self.queries.remove(name);
            if self.scope.native_receiver(name) {
                self.shadowed_receivers.insert(name.clone());
            }
        }
    }

    fn detached_execution(&mut self, captures: bool, visit: impl FnOnce(&mut Self)) {
        let selected = std::mem::take(&mut self.selected_connection);
        let locals = std::mem::take(&mut self.locals);
        let queries = std::mem::take(&mut self.queries);
        if captures {
            self.locals = locals
                .iter()
                .map(|(name, model)| (name.clone(), model.as_ref().map(|model| model.unresolved())))
                .collect();
            self.queries = queries
                .iter()
                .map(|(name, query)| {
                    let mut query = query.clone();
                    query.escaped = true;
                    (name.clone(), query)
                })
                .collect();
        }
        visit(self);
        self.locals = locals;
        self.queries = queries;
        self.selected_connection = selected;
    }

    fn resource(&mut self, resource: String, model_candidate: Option<String>) {
        if self.selected_connection && resource.starts_with("table:") {
            self.connection_candidate(resource, model_candidate);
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
                    Details {
                        resource: Some(resource.clone()),
                        domain: Some(domain),
                        owner: Some(owner.clone()),
                        reason: Some("confirmed_foreign_write"),
                        model_candidate: model_candidate.clone(),
                    },
                ),
                None => self.report(
                    "ownership-unknown",
                    "unknown",
                    format!("undeclared logical resource {resource} in {domain}"),
                    Details {
                        resource: Some(resource.clone()),
                        domain: Some(domain),
                        reason: Some("undeclared_resource"),
                        model_candidate: model_candidate.clone(),
                        ..Details::default()
                    },
                ),
            }
        }
    }

    fn boundary(&mut self, path: &SynPath) {
        let external = self.scope.external(path);
        self.boundary_with(path, external);
    }

    fn boundary_use(&mut self, path: &SynPath) {
        let external = self.scope.external_use(path);
        self.boundary_with(path, external);
    }

    fn boundary_with(&mut self, path: &SynPath, external: Option<Vec<String>>) {
        let resolved_local = self.scope.resolve(path);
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
                    Details::default(),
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
                Details::default(),
            );
        }
    }

    fn model(&self, path: &SynPath) -> Option<ModelInfo> {
        if let Some(external) = self.scope.external(path)
            && let Some(target) = external
                .first()
                .and_then(|alias| self.metadata.dependency(self.package, alias))
        {
            let mut model = self
                .workspace_models
                .get(&target.id)?
                .get(&external[1..])?
                .clone();
            model.identity = format!("{}::{}", target.name, model.identity);
            return Some(model);
        }
        let resolved = self.scope.resolve(path)?;
        let mut model = self
            .workspace_models
            .get(&self.package.id)?
            .get(&resolved)?
            .clone();
        model.identity = format!("{}::{}", self.package.name, model.identity);
        Some(model)
    }

    fn lookup_resource(&self, expression: &Expr) -> Option<ModelInfo> {
        let mut methods = Vec::new();
        let Expr::Call(call) = chain(expression, &mut methods) else {
            return None;
        };
        let Expr::Path(path) = unwrap(&call.func) else {
            return None;
        };
        let mut model = path.path.clone();
        let operation = model.segments.pop()?.into_value().ident.to_string();
        let model = self.model(&model)?;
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
        Some(if direct { model } else { model.unresolved() })
    }

    fn exact_receiver(&self, expression: &Expr) -> bool {
        match unwrap(expression) {
            Expr::Reference(reference) => self.exact_receiver(&reference.expr),
            Expr::Path(path) => path.path.get_ident().is_some_and(|name| {
                let name = name.to_string();
                self.scope.native_receiver(&name) && !self.shadowed_receivers.contains(&name)
            }),
            _ => false,
        }
    }

    fn query_provenance(&self, expression: &Expr) -> Option<QueryInfo> {
        let mut methods = Vec::new();
        let prepared = |methods: &[&syn::ExprMethodCall]| {
            methods
                .iter()
                .all(|method| sql_preparation(&method.method.to_string()))
        };
        match chain(expression, &mut methods) {
            Expr::Macro(mac) if self.scope.native(&mac.mac.path)? == ["laravel", "db", "query"] => {
                if !prepared(&methods) {
                    return None;
                }
                let args = mac
                    .mac
                    .parse_body_with(
                        syn::punctuated::Punctuated::<Expr, syn::Token![,]>::parse_terminated,
                    )
                    .ok()?;
                if !matches!(args.len(), 1 | 2) {
                    return None;
                }
                Some(QueryInfo {
                    query: args
                        .last()
                        .and_then(syntax::string_literal)
                        .and_then(|sql| sql::parse(&sql.value()).ok()),
                    explicit_connection: args.len() == 2,
                    exact_receiver: args.len() == 1
                        || args
                            .first()
                            .is_some_and(|receiver| self.exact_receiver(receiver)),
                    escaped: false,
                })
            }
            Expr::Call(call) => {
                let Expr::Path(path) = unwrap(&call.func) else {
                    return None;
                };
                let native = self.scope.native(&path.path)?;
                let explicit_connection = matches!(
                    native
                        .iter()
                        .map(String::as_str)
                        .collect::<Vec<_>>()
                        .as_slice(),
                    ["laravel", "db", "connection"]
                );
                if !explicit_connection
                    && !matches!(
                        native
                            .iter()
                            .map(String::as_str)
                            .collect::<Vec<_>>()
                            .as_slice(),
                        ["laravel", "db", "default_connection"]
                    )
                {
                    return None;
                }
                let query = methods.last()?;
                if query.method != "query" || !prepared(&methods[..methods.len().saturating_sub(1)])
                {
                    return None;
                }
                Some(QueryInfo {
                    query: query
                        .args
                        .first()
                        .and_then(syntax::string_literal)
                        .and_then(|sql| sql::parse(&sql.value()).ok()),
                    explicit_connection,
                    exact_receiver: true,
                    escaped: false,
                })
            }
            _ => None,
        }
    }

    fn local_call(&mut self, path: &SynPath, methods: &[&syn::ExprMethodCall]) -> bool {
        let Some(name) = path.get_ident().map(ToString::to_string) else {
            return false;
        };
        if let Some(query) = self.queries.get(&name).cloned() {
            if methods.is_empty() {
                if !self.deferred_query {
                    self.unknown_candidate(
                        format!(
                            "native SQL query value through local {name} requires execution evidence"
                        ),
                        "unconfirmed_target",
                        query.query.as_ref().and_then(query_resource),
                        None,
                    );
                }
                return true;
            }
            if query.escaped {
                self.unknown_candidate(
                    format!(
                        "detached native SQL query through local {name} requires execution evidence"
                    ),
                    "unconfirmed_target",
                    query.query.as_ref().and_then(query_resource),
                    None,
                );
            } else {
                self.sql_query(
                    query.query,
                    methods,
                    query.explicit_connection,
                    query.exact_receiver,
                    None,
                );
            }
            return true;
        }
        let Some(model) = self.locals.get(&name).cloned() else {
            return false;
        };
        let candidate = model.as_ref().map(ModelInfo::candidate);
        let resource = model.as_ref().and_then(|model| model.table.clone());
        if !methods
            .iter()
            .any(|method| mutation(&method.method.to_string()))
        {
            if methods.iter().any(|method| {
                let name = method.method.to_string();
                !modifier(&name) && !read(&name)
            }) {
                self.unknown_candidate(
                    format!("unresolved native model operation through local {name}"),
                    "unsupported_operation",
                    resource,
                    candidate,
                );
                return true;
            }
            return false;
        }
        if methods.len() == 1
            && let Some(model) = model
        {
            match model.table {
                _ if model.escaped || model.retargetable => self.unknown_candidate(
                    format!("native model mutation through unresolved local {name}"),
                    "unconfirmed_target",
                    resource,
                    candidate,
                ),
                Some(table) if model.selected_connection() => self.unknown_candidate(
                    format!("native database connection is unresolved for {table}"),
                    "unresolved_connection",
                    Some(table),
                    candidate,
                ),
                Some(table) => self.resource(table, candidate),
                None => self.unknown_candidate(
                    format!("native model table is unresolved through local {name}"),
                    "unresolved_model_table",
                    None,
                    candidate,
                ),
            }
        } else {
            self.unknown_candidate(
                format!("native model mutation through unresolved local {name}"),
                "unconfirmed_target",
                resource,
                candidate,
            );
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
        let Some(model) = self.model(&model) else {
            return false;
        };
        let candidate = Some(model.candidate());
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
                self.unknown_candidate(
                    format!(
                        "unresolved native model operation {}",
                        parts(path).join("::")
                    ),
                    "unsupported_operation",
                    model.table.clone(),
                    candidate,
                );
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
        let label = parts(path).join("::");
        match model.table.clone() {
            None => self.unknown_candidate(
                format!("native model table is unresolved for {label}"),
                "unresolved_model_table",
                None,
                candidate,
            ),
            Some(table) if direct && model.selected_connection() => self.unknown_candidate(
                format!("native database connection is unresolved for {table}"),
                "unresolved_connection",
                Some(table),
                candidate,
            ),
            Some(table) if direct && model.retargetable => self.unknown_candidate(
                format!("native model dispatch is unresolved for {label}"),
                "unconfirmed_target",
                Some(table),
                candidate,
            ),
            Some(table) if direct => self.resource(table, candidate),
            Some(table) => self.unknown_candidate(
                format!("unconfirmed native model mutation {label}"),
                "unconfirmed_target",
                Some(table),
                candidate,
            ),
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
                self.report(
                    "schema-placement",
                    "violation",
                    "direct native schema mutation in runtime source; use the native migration boundary"
                        .into(),
                    Details::default(),
                );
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
                    self.database_resource(resource, operation == "connection", None);
                } else {
                    self.unknown_reason(
                        "unresolved native connection table mutation",
                        "unresolved_resource",
                    );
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
                let filtered = methods.split_last().map_or(&[][..], |(_, methods)| methods);
                self.sql_query(query, filtered, operation == "connection", true, None);
            }
            ("db", "table") if names.iter().any(|name| mutation(name)) => {
                let known = names.last().is_some_and(|name| mutation(name))
                    && names[..names.len() - 1].iter().all(|name| modifier(name));
                if let Some(table) = first.filter(|name| known && crate::policy::valid_name(name)) {
                    self.resource(format!("table:{table}"), None);
                } else {
                    self.unknown_reason("unresolved native table mutation", "unresolved_resource");
                }
            }
            ("db", "table") if names.iter().any(|name| !modifier(name) && !read(name)) => {
                self.unknown_reason(
                    "unrecognized native table operation",
                    "unsupported_operation",
                );
            }
            (
                "redis",
                "set" | "setex" | "set_nx" | "del" | "expire" | "incr" | "decr" | "hset" | "hdel"
                | "lpush" | "rpush" | "sadd" | "zadd" | "xadd",
            ) => {
                if let Some(key) = first {
                    if let Some((prefix, _)) = key.split_once(':') {
                        if crate::policy::valid_name(prefix) {
                            self.resource(format!("redis-prefix:{prefix}"), None);
                        } else {
                            self.unknown_reason(
                                "unresolved native Redis namespace",
                                "unresolved_resource",
                            );
                        }
                    } else if crate::policy::valid_name(&key) {
                        self.resource(format!("redis-key:{key}"), None);
                    } else {
                        self.unknown_reason("unresolved native Redis key", "unresolved_resource");
                    }
                } else {
                    self.unknown_reason("dynamic native Redis key", "unresolved_resource");
                }
            }
            (
                "redis",
                "script" | "eval" | "connection" | "default_connection" | "pipeline" | "command",
            ) => self.unknown_reason(
                "native Redis script, connection or pipeline requires behavioral evidence",
                "unsupported_operation",
            ),
            (
                "redis",
                "get" | "exists" | "ttl" | "pttl" | "hget" | "hgetall" | "smembers" | "sismember"
                | "scard" | "zrange" | "zscore" | "zcard" | "lrange" | "llen" | "mget" | "ping",
            ) if names.is_empty() => {}
            ("redis", _) => self.unknown_reason(
                "unrecognized native Redis operation",
                "unsupported_operation",
            ),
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
                    self.resource(format!("store:{store}"), None);
                } else {
                    self.unknown_reason("unresolved native store mutation", "unresolved_resource");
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
                self.unknown_reason(
                    "unrecognized native store operation",
                    "unsupported_operation",
                );
            }
            ("cache", "store") | ("storage", "disk") => {}
            (
                "cache" | "storage",
                "get" | "has" | "exists" | "missing" | "size" | "last_modified" | "url"
                | "temporary_url" | "files" | "all_files" | "directories" | "all_directories"
                | "read_stream",
            ) if names.is_empty() => {}
            ("cache" | "storage", _) => {
                self.unknown_reason(
                    "native default store operation requires resource evidence",
                    "unsupported_operation",
                );
            }
            ("db", "using_connection")
                if args.len() == 2 && args.last().and_then(inline_async).is_some() => {}
            (
                "db",
                "connection" | "default_connection" | "using_connection" | "statement"
                | "unprepared",
            ) => self.unknown_reason(
                "native database connection or dynamic SQL requires behavioral evidence",
                "unsupported_operation",
            ),
            _ => {}
        }
        true
    }

    fn sql_query(
        &mut self,
        query: Option<sql::Query>,
        methods: &[&syn::ExprMethodCall],
        explicit_connection: bool,
        exact_receiver: bool,
        model_candidate: Option<String>,
    ) {
        let names: Vec<_> = methods
            .iter()
            .rev()
            .map(|method| method.method.to_string())
            .collect();
        let resource = query.as_ref().and_then(query_resource);
        if names.is_empty() || names.iter().all(|name| sql_preparation(name)) {
            if !self.deferred_query && self.escaping {
                self.unknown_candidate(
                    "prepared native SQL query escapes without execution evidence",
                    "unconfirmed_target",
                    resource,
                    model_candidate,
                );
            }
            return;
        }
        let Some((terminal, prepared)) = names.split_last() else {
            return;
        };
        let prepared = prepared.iter().all(|name| sql_preparation(name));
        if !exact_receiver {
            self.unknown_candidate(
                "native SQL execution requires an exact native Connection or Transaction receiver",
                "unresolved_connection",
                resource,
                model_candidate,
            );
            return;
        }
        let Some(query) = query else {
            self.unknown_reason(
                "unresolved native SQL target or execution form",
                "unsupported_operation",
            );
            return;
        };
        if query.operation == sql::Operation::TransactionControl {
            if prepared && terminal == "statement" {
                return;
            }
            self.unknown_reason(
                "transaction control SQL requires exact read-only statement execution",
                "unsupported_operation",
            );
            return;
        }
        if query.operation == sql::Operation::Select {
            if query.locking {
                self.unknown_candidate(
                    "locking native SQL read requires behavioral lock and connection evidence",
                    "unsupported_operation",
                    resource.clone(),
                    model_candidate,
                );
                return;
            }
            if prepared && sql_read_terminal(terminal) {
                return;
            }
            self.unknown_candidate(
                "native SQL read shape requires an exact native read terminal",
                "unsupported_operation",
                resource.clone(),
                model_candidate,
            );
            return;
        }
        let Some(resource) = resource else {
            self.unknown_reason(
                "native SQL mutation has no literal table target",
                "unresolved_resource",
            );
            return;
        };
        if !prepared || !(sql_read_terminal(terminal) || sql_write_terminal(terminal)) {
            self.unknown_candidate(
                "native SQL mutation requires an exact native execution terminal",
                "unsupported_operation",
                Some(resource),
                model_candidate,
            );
            return;
        }
        self.database_resource(
            resource,
            explicit_connection || self.selected_connection,
            model_candidate,
        );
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
                    let exact = args.len() < 2
                        || args
                            .first()
                            .is_some_and(|receiver| self.exact_receiver(receiver));
                    self.sql_query(parsed, methods, args.len() == 2, exact, None);
                    let deferred = self.deferred_query;
                    self.deferred_query = true;
                    for arg in &args {
                        self.visit_expr(arg);
                    }
                    self.deferred_query = deferred;
                } else {
                    self.unknown_reason(
                        "unresolved native SQL target or execution form",
                        "unsupported_operation",
                    );
                }
                true
            }
            ["laravel", "model", "create"] => {
                if let Ok(Expr::Struct(model)) = mac.parse_body::<Expr>() {
                    let direct = model.rest.is_none()
                        && model
                            .fields
                            .iter()
                            .all(|field| !matches!(field.expr, Expr::Struct(_) | Expr::Array(_)));
                    if let Some(model) = self.model(&model.path) {
                        let candidate = Some(model.candidate());
                        match model.table.clone() {
                            Some(table)
                                if direct
                                    && !model.selected_connection()
                                    && !model.retargetable =>
                            {
                                self.resource(table, candidate);
                            }
                            Some(table) if direct && model.selected_connection() => self
                                .unknown_candidate(
                                    format!("native database connection is unresolved for {table}"),
                                    "unresolved_connection",
                                    Some(table),
                                    candidate,
                                ),
                            Some(table) => self.unknown_candidate(
                                "native model creation requires a direct literal construction",
                                "unconfirmed_target",
                                Some(table),
                                candidate,
                            ),
                            None => self.unknown_candidate(
                                "native model table is unresolved for creation",
                                "unresolved_model_table",
                                None,
                                candidate,
                            ),
                        }
                    } else {
                        self.unknown_reason(
                            "unresolved native model creation or nested relationship",
                            "unresolved_resource",
                        );
                    }
                } else {
                    self.unknown_reason(
                        "unresolved native model creation or nested relationship",
                        "unresolved_resource",
                    );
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
                let model = target.as_ref().ok().and_then(|(receiver, _)| {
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
                        self.model(&model)
                    } else {
                        None
                    }
                });
                if let Some(model) = model {
                    let candidate = Some(model.candidate());
                    match model.table.clone() {
                        _ if model.escaped || model.retargetable => self.unknown_candidate(
                            "native model update macro requires confirmed receiver provenance",
                            "unconfirmed_target",
                            model.table.clone(),
                            candidate,
                        ),
                        Some(table) if model.selected_connection() => self.unknown_candidate(
                            format!("native database connection is unresolved for {table}"),
                            "unresolved_connection",
                            Some(table),
                            candidate,
                        ),
                        Some(table) => self.resource(table, candidate),
                        None => self.unknown_candidate(
                            "native model table is unresolved for update",
                            "unresolved_model_table",
                            None,
                            candidate,
                        ),
                    }
                } else {
                    self.unknown_reason(
                        "native model update macro requires receiver/connection evidence",
                        "unconfirmed_target",
                    );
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
                    self.boundary_use(&path);
                }
            }
            syn::UseTree::Rename(name) => {
                let mut path = prefix.clone();
                if name.ident != "self" {
                    path.push(name.ident.to_string());
                }
                if let Ok(path) = syn::parse_str::<SynPath>(&path.join("::")) {
                    self.boundary_use(&path);
                }
            }
            syn::UseTree::Glob(_) => {
                if let Ok(path) = syn::parse_str::<SynPath>(&prefix.join("::")) {
                    self.boundary_use(&path);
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
        let previous_locals = self.locals.clone();
        let previous_queries = self.queries.clone();
        let previous_shadowed = self.shadowed_receivers.clone();
        for (index, statement) in block.stmts.iter().enumerate() {
            let mut bound_names = Vec::new();
            if let syn::Stmt::Local(local) = statement {
                pattern_names(&local.pat, &mut bound_names);
            }
            let (model_binding, query_binding) = if let syn::Stmt::Local(local) = statement
                && let syn::Pat::Ident(pattern) = &local.pat
                && pattern.subpat.is_none()
            {
                let name = pattern.ident.to_string();
                let query = local.init.as_ref().and_then(|init| {
                    if let Some(query) = self.query_provenance(&init.expr) {
                        return Some(query);
                    }
                    let Expr::Path(path) = unwrap(&init.expr) else {
                        return None;
                    };
                    let source = path.path.get_ident()?.to_string();
                    self.queries.get(&source).cloned().map(|mut query| {
                        query.escaped = true;
                        query
                    })
                });
                let model = if query.is_some() {
                    None
                } else {
                    local.init.as_ref().and_then(|init| {
                        self.lookup_resource(&init.expr).map(Some).or_else(|| {
                            let Expr::Path(path) = unwrap(&init.expr) else {
                                return None;
                            };
                            let source = path.path.get_ident()?.to_string();
                            self.locals
                                .get(&source)
                                .cloned()
                                .flatten()
                                .map(|model| Some(model.unresolved()))
                        })
                    })
                };
                (
                    model.map(|model| (name.clone(), model)),
                    query.map(|query| (name, query)),
                )
            } else {
                (None, None)
            };
            let expression = match statement {
                syn::Stmt::Expr(expression, _) => Some(expression),
                syn::Stmt::Local(local) => local.init.as_ref().map(|init| init.expr.as_ref()),
                _ => None,
            };
            let direct = if let Some(expression) = expression {
                let mut methods = Vec::new();
                match chain(expression, &mut methods) {
                    Expr::Path(_) => local_execution(&methods),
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
                for model in self.locals.values_mut() {
                    *model = model.as_ref().map(|model| model.unresolved());
                }
                for query in self.queries.values_mut() {
                    query.escaped = true;
                }
            }
            let deferred = self.deferred_query;
            self.deferred_query |= query_binding.is_some();
            let escaping = self.escaping;
            if index + 1 == block.stmts.len() && matches!(statement, syn::Stmt::Expr(_, None)) {
                self.escaping = true;
            }
            self.visit_stmt(statement);
            self.escaping = escaping;
            self.deferred_query = deferred;
            for model in self.locals.values_mut() {
                *model = model.as_ref().map(|model| model.unresolved());
            }
            for query in self.queries.values_mut() {
                query.escaped = true;
            }
            self.invalidate_bindings(&bound_names);
            if let Some((name, query)) = query_binding {
                self.locals.remove(&name);
                self.queries.insert(name, query);
            }
            if let Some((name, model)) = model_binding {
                self.queries.remove(&name);
                if let Some(model) = model {
                    self.locals.insert(name, Some(model));
                } else if self.locals.contains_key(&name) {
                    self.locals.insert(name, None);
                }
            }
        }
        self.locals = previous_locals;
        self.queries = previous_queries;
        self.shadowed_receivers = previous_shadowed;
    }

    fn visit_item_fn(&mut self, function: &'ast syn::ItemFn) {
        if syntax::test_only(&function.attrs) {
            return;
        }
        let scope = self.scope.for_function(function);
        let previous = std::mem::replace(&mut self.scope, scope);
        let shadowed = std::mem::take(&mut self.shadowed_receivers);
        self.detached_execution(false, |checker| {
            syn::visit::visit_item_fn(checker, function);
        });
        self.shadowed_receivers = shadowed;
        self.scope = previous;
    }
    fn visit_impl_item_fn(&mut self, function: &'ast syn::ImplItemFn) {
        if !syntax::test_only(&function.attrs) {
            let scope = self.scope.for_signature(&function.sig);
            let previous = std::mem::replace(&mut self.scope, scope);
            let shadowed = std::mem::take(&mut self.shadowed_receivers);
            self.detached_execution(false, |checker| {
                syn::visit::visit_impl_item_fn(checker, function);
            });
            self.shadowed_receivers = shadowed;
            self.scope = previous;
        }
    }
    fn visit_trait_item_fn(&mut self, function: &'ast syn::TraitItemFn) {
        if !syntax::test_only(&function.attrs) {
            let scope = self.scope.for_signature(&function.sig);
            let previous = std::mem::replace(&mut self.scope, scope);
            let shadowed = std::mem::take(&mut self.shadowed_receivers);
            self.detached_execution(false, |checker| {
                syn::visit::visit_trait_item_fn(checker, function);
            });
            self.shadowed_receivers = shadowed;
            self.scope = previous;
        }
    }
    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        let mut names = Vec::new();
        for input in &closure.inputs {
            pattern_names(input, &mut names);
        }
        let shadowed = self.shadowed_receivers.clone();
        self.invalidate_bindings(&names);
        self.detached_execution(true, |checker| {
            syn::visit::visit_expr_closure(checker, closure);
        });
        self.shadowed_receivers = shadowed;
    }
    fn visit_expr_match(&mut self, expression: &'ast syn::ExprMatch) {
        for arm in &expression.arms {
            let mut names = Vec::new();
            pattern_names(&arm.pat, &mut names);
            self.invalidate_bindings(&names);
        }
        syn::visit::visit_expr_match(self, expression);
    }
    fn visit_expr_for_loop(&mut self, expression: &'ast syn::ExprForLoop) {
        let mut names = Vec::new();
        pattern_names(&expression.pat, &mut names);
        self.invalidate_bindings(&names);
        syn::visit::visit_expr_for_loop(self, expression);
    }
    fn visit_expr_if(&mut self, expression: &'ast syn::ExprIf) {
        if let Expr::Let(binding) = &*expression.cond {
            let mut names = Vec::new();
            pattern_names(&binding.pat, &mut names);
            self.invalidate_bindings(&names);
        }
        syn::visit::visit_expr_if(self, expression);
    }
    fn visit_expr_while(&mut self, expression: &'ast syn::ExprWhile) {
        if let Expr::Let(binding) = &*expression.cond {
            let mut names = Vec::new();
            pattern_names(&binding.pat, &mut names);
            self.invalidate_bindings(&names);
        }
        syn::visit::visit_expr_while(self, expression);
    }
    fn visit_expr_async(&mut self, future: &'ast syn::ExprAsync) {
        self.detached_execution(true, |checker| {
            syn::visit::visit_expr_async(checker, future);
        });
    }
    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        let shadowed = self.shadowed_receivers.clone();
        let mut scope = self.scope.clone();
        for parameter in &item.generics.params {
            if let syn::GenericParam::Type(parameter) = parameter {
                let name = parameter.ident.to_string();
                scope.shadow_type(&name);
                self.shadowed_receivers.insert(name);
            }
        }
        let previous = std::mem::replace(&mut self.scope, scope);
        syn::visit::visit_item_impl(self, item);
        self.scope = previous;
        self.shadowed_receivers = shadowed;
    }
    fn visit_item_trait(&mut self, item: &'ast syn::ItemTrait) {
        let shadowed = self.shadowed_receivers.clone();
        let mut scope = self.scope.clone();
        for parameter in &item.generics.params {
            if let syn::GenericParam::Type(parameter) = parameter {
                let name = parameter.ident.to_string();
                scope.shadow_type(&name);
                self.shadowed_receivers.insert(name);
            }
        }
        let previous = std::mem::replace(&mut self.scope, scope);
        syn::visit::visit_item_trait(self, item);
        self.scope = previous;
        self.shadowed_receivers = shadowed;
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
    fn visit_expr_return(&mut self, expression: &'ast syn::ExprReturn) {
        let escaping = std::mem::replace(&mut self.escaping, true);
        syn::visit::visit_expr_return(self, expression);
        self.escaping = escaping;
    }
    fn visit_expr_assign(&mut self, expression: &'ast syn::ExprAssign) {
        syn::visit::visit_expr(self, &expression.left);
        let escaping = std::mem::replace(&mut self.escaping, true);
        syn::visit::visit_expr(self, &expression.right);
        self.escaping = escaping;
    }
    fn visit_expr_call(&mut self, expression: &'ast syn::ExprCall) {
        syn::visit::visit_expr(self, &expression.func);
        let escaping = std::mem::replace(&mut self.escaping, true);
        for argument in &expression.args {
            self.visit_expr(argument);
        }
        self.escaping = escaping;
    }
    fn visit_expr_method_call(&mut self, expression: &'ast syn::ExprMethodCall) {
        syn::visit::visit_expr(self, &expression.receiver);
        let escaping = std::mem::replace(&mut self.escaping, true);
        for argument in &expression.args {
            self.visit_expr(argument);
        }
        self.escaping = escaping;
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
            queries: BTreeMap::new(),
            shadowed_receivers: BTreeSet::new(),
            deferred_query: false,
            escaping: false,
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
        inspect_at("src/features/billing/actions.rs", source)
    }

    fn inspect_at(path: &str, source: &str) -> Vec<Evidence> {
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
                r#"use laravel::model::model;
                #[model(table = "accounts")] pub(super) struct Account {}
                #[model(table = "invoices")] pub(super) struct Invoice {}
                #[model(table = "accounts", connection = "other")] pub(super) struct RemoteAccount {}
                #[model] pub(super) struct DefaultAccount {}"#,
            ),
            (path, source),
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
        assert_eq!(
            findings
                .iter()
                .filter(|row| row.rule == "ownership-unknown")
                .count(),
            2,
            "{findings:?}"
        );
        assert!(findings.iter().any(|row| row.rule == "write-owner"
            && row.resource.as_deref() == Some("table:accounts")
            && row.reason == Some("confirmed_foreign_write")));
    }

    #[test]
    fn sql_read_exemption_requires_exact_native_execution_grammar() {
        let findings = inspect(
            r#"use laravel::db; async fn process(id: i64) -> laravel::Result<()> {
                db::query!("SELECT id FROM accounts").select().await?;
                db::query!("SELECT id FROM accounts").select_one().await?;
                db::query!("SELECT id FROM accounts").bind(id).select().await?;
                db::query!("SELECT id FROM accounts FOR UPDATE").select().await?;
                db::query!("SET TRANSACTION READ ONLY").statement().await?;
                db::query!("SET TRANSACTION ISOLATION LEVEL SERIALIZABLE READ ONLY;").statement().await?;
                db::query!("SELECT id FROM accounts").statement().await?;
                db::query!("SELECT id FROM accounts").delete().await?;
                db::query!("SELECT id FROM accounts").frobnicate().await?;
                db::query!("SET TRANSACTION READ WRITE").statement().await?;
                db::query!("SELECT id FROM accounts; DELETE FROM invoices").select().await?;
                Ok(())
            }"#,
        );
        assert_eq!(findings.len(), 6, "{findings:?}");
        assert!(findings.iter().all(|row| row.rule == "ownership-unknown"
            && row.classification == "unknown"
            && row.reason == Some("unsupported_operation")));
        assert!(findings.iter().any(|row| {
            row.resource.as_deref() == Some("table:accounts")
                && row.message.contains("locking native SQL read")
        }));
    }

    #[test]
    fn sql_mutations_are_not_lost_through_read_shaped_terminals() {
        let findings = inspect(
            r#"use laravel::db; async fn process(id: i64) -> laravel::Result<()> {
                db::query!("DELETE FROM accounts WHERE id = {id}").select().await?;
                db::query!("INSERT INTO accounts (id) VALUES ({id})").select_one().await?;
                db::query!("UPDATE accounts SET id = {id}").scalar().await?;
                db::query!("DELETE FROM accounts").cursor();
                db::query!(tx, "DELETE FROM accounts WHERE id = {id}").select().await?;
                Ok(())
            }"#,
        );
        let violations = findings
            .iter()
            .filter(|row| row.rule == "write-owner")
            .collect::<Vec<_>>();
        assert_eq!(violations.len(), 4, "{findings:?}");
        assert!(violations.iter().all(|row| {
            row.resource.as_deref() == Some("table:accounts")
                && row.reason == Some("confirmed_foreign_write")
        }));
        assert!(findings.iter().any(|row| {
            row.rule == "ownership-unknown"
                && row.resource.as_deref() == Some("table:accounts")
                && row.reason == Some("unresolved_connection")
        }));
    }

    #[test]
    fn detached_query_receivers_preserve_exact_terminal_evidence() {
        let findings = inspect(
            r#"use laravel::db; async fn process() -> laravel::Result<()> {
                let read = db::query!("SELECT id FROM accounts");
                read.select().await?;
                let write = db::query!("DELETE FROM accounts");
                write.delete().await?;
                let moved = write;
                moved.update().await?;
                let dynamic = db::query!(dynamic_sql);
                dynamic.delete().await?;
                let captured = db::query!("DELETE FROM accounts");
                let deferred = || async { captured.delete().await };
                Ok(())
            }"#,
        );
        assert_eq!(
            findings
                .iter()
                .filter(|row| row.rule == "write-owner"
                    && row.resource.as_deref() == Some("table:accounts"))
                .count(),
            1,
            "{findings:?}"
        );
        assert!(findings.iter().any(|row| {
            row.rule == "ownership-unknown"
                && row.classification == "unknown"
                && row.reason == Some("unconfirmed_target")
        }));
    }

    #[test]
    fn model_provenance_reports_closed_reasons_without_inventing_tables() {
        let findings = inspect(
            r#"use super::models::{Account, DefaultAccount, Invoice, RemoteAccount};
            async fn process() -> laravel::Result<()> {
                Invoice::query().delete().await?;
                RemoteAccount::query().delete().await?;
                DefaultAccount::query().delete().await?;
                let account = Account::find_or_fail(1).await?;
                let escaped = account;
                escaped.delete().await?;
                laravel::model::create!(DefaultAccount {}).await?;
                Ok(())
            }"#,
        );
        assert!(
            findings
                .iter()
                .all(|row| { row.rule != "ownership-unknown" || row.reason.is_some() })
        );
        assert!(findings.iter().any(|row| row.rule == "ownership-unknown"
            && row.reason == Some("unresolved_connection")
            && row.resource.as_deref() == Some("table:accounts")
            && row.model_candidate.as_deref()
                == Some("app::features::billing::models::RemoteAccount")));
        assert!(findings.iter().any(|row| row.rule == "ownership-unknown"
            && row.reason == Some("unresolved_model_table")
            && row.model_candidate.as_deref()
                == Some("app::features::billing::models::DefaultAccount")));
        assert!(findings.iter().any(|row| row.rule == "ownership-unknown"
            && row.reason == Some("unconfirmed_target")
            && row.model_candidate.as_deref() == Some("app::features::billing::models::Account")));
        assert!(
            !findings.iter().any(|row| row.rule == "write-owner"
                && row.resource.as_deref() == Some("table:invoices"))
        );
    }

    #[test]
    fn detached_query_explicit_receivers_never_fall_back_to_default_ownership() {
        let findings = inspect(
            r#"use laravel::db; use laravel::db::Transaction;
            async fn process(tx: &mut Transaction<'_>, custom: Connectish) -> laravel::Result<()> {
                let selected = db::query!(tx, "DELETE FROM accounts");
                selected.select().await?;
                let custom = db::query!(custom, "DELETE FROM accounts");
                custom.select().await?;
                db::query!(custom, "SELECT id FROM accounts").select().await?;
                Ok(())
            }"#,
        );
        assert!(
            !findings.iter().any(|row| row.rule == "write-owner"),
            "{findings:?}"
        );
        let unresolved = findings
            .iter()
            .filter(|row| row.rule == "ownership-unknown")
            .collect::<Vec<_>>();
        assert!(unresolved.len() >= 3, "{findings:?}");
        assert!(
            unresolved.iter().all(|row| {
                row.classification == "unknown"
                    && row.reason == Some("unresolved_connection")
                    && row.resource.as_deref() == Some("table:accounts")
            }),
            "{findings:?}"
        );
    }

    #[test]
    fn query_named_extension_methods_do_not_become_read_exemptions() {
        let findings = inspect(
            r#"use laravel::db;
            async fn process() -> laravel::Result<()> {
                let query = db::query!("SELECT id FROM accounts");
                query.query("SELECT id FROM accounts").select().await?;
                db::query!("DELETE FROM accounts").query("SELECT 1").select().await?;
                Ok(())
            }"#,
        );
        assert!(
            !findings.iter().any(|row| row.rule == "write-owner"),
            "{findings:?}"
        );
        assert!(
            findings.iter().all(|row| {
                row.rule == "ownership-unknown"
                    && matches!(
                        row.reason,
                        Some("unsupported_operation") | Some("unconfirmed_target")
                    )
            }),
            "{findings:?}"
        );
        assert_eq!(findings.len(), 2, "{findings:?}");
    }

    #[test]
    fn shadowed_local_bindings_remove_stale_candidates() {
        let findings = inspect(
            r#"use laravel::db;
            async fn process() -> laravel::Result<()> {
                let query = db::query!("DELETE FROM accounts");
                let (query, other) = (5, 6);
                query.delete().await?;
                let _ = other;
                let model = super::models::Account::find_or_fail(1).await?;
                let model = 7;
                model.delete().await?;
                Ok(())
            }"#,
        );
        assert_eq!(findings.len(), 0, "{findings:?}");
    }

    #[test]
    fn shadowed_native_receivers_never_prove_exact_dispatch() {
        let findings = inspect(
            r#"use laravel::db; use laravel::db::Transaction;
            async fn process(tx: &mut Transaction<'_>) -> laravel::Result<()> {
                let tx = custom_connection();
                db::query!(tx, "SELECT id FROM accounts").select().await?;
                let task = || {
                    let tx = custom_connection();
                    db::query!(tx, "DELETE FROM accounts").select().await
                };
                task().await?;
                Ok(())
            }"#,
        );
        assert!(
            !findings.iter().any(|row| row.rule == "write-owner"),
            "{findings:?}"
        );
        assert!(
            findings.iter().all(|row| row.rule == "ownership-unknown"
                && row.reason == Some("unresolved_connection")
                && row.resource.as_deref() == Some("table:accounts")),
            "{findings:?}"
        );
        assert_eq!(findings.len(), 2, "{findings:?}");
    }

    #[test]
    fn immediate_preparation_before_execution_preserves_exact_mutation() {
        let findings = inspect(
            r#"use laravel::db;
            async fn delete_prepared(id: i64) -> laravel::Result<()> {
                let query = db::query!("DELETE FROM accounts");
                query.bind(id).delete().await?;
                Ok(())
            }
            async fn read_prepared(id: i64) -> laravel::Result<()> {
                let query = db::query!("SELECT id FROM accounts");
                query.bind(id).select().await?;
                Ok(())
            }"#,
        );
        assert_eq!(findings.len(), 1, "{findings:?}");
        assert!(
            findings.iter().all(|row| {
                row.rule == "write-owner"
                    && row.resource.as_deref() == Some("table:accounts")
                    && row.reason == Some("confirmed_foreign_write")
            }),
            "{findings:?}"
        );
    }

    #[test]
    fn nonfirst_query_selectors_do_not_prove_native_connection_dispatch() {
        let findings = inspect(
            r#"use laravel::db;
            async fn process() -> laravel::Result<()> {
                db::default_connection()?.bind(custom).query("DELETE FROM accounts").delete().await?;
                db::default_connection()?.use_write_connection().query("DELETE FROM accounts").delete().await?;
                Ok(())
            }"#,
        );
        assert!(
            !findings.iter().any(|row| row.rule == "write-owner"),
            "{findings:?}"
        );
        assert!(
            findings.iter().all(|row| {
                row.rule == "ownership-unknown"
                    && row.reason == Some("unsupported_operation")
                    && row.resource.is_none()
            }),
            "{findings:?}"
        );
        assert_eq!(findings.len(), 2, "{findings:?}");
    }

    #[test]
    fn empty_preparation_chains_escape_with_candidate_evidence() {
        let findings = inspect(
            r#"use laravel::db;
            fn consume<T>(_: T) {}
            fn direct() -> laravel::Result<laravel::db::Query<'static>> {
                Ok(db::default_connection()?.query("DELETE FROM accounts"))
            }
            async fn process() -> laravel::Result<()> {
                consume(db::default_connection()?.query("DELETE FROM accounts"));
                db::default_connection()?.query("DELETE FROM accounts");
                Ok(())
            }"#,
        );
        assert_eq!(findings.len(), 2, "{findings:?}");
        assert!(
            findings.iter().all(|row| {
                row.rule == "ownership-unknown"
                    && row.reason == Some("unconfirmed_target")
                    && row.resource.as_deref() == Some("table:accounts")
            }),
            "{findings:?}"
        );
    }

    #[test]
    fn prepared_queries_escaping_through_return_or_arguments_stay_unknown() {
        let findings = inspect(
            r#"use laravel::db;
            fn consume<T>(_: T) {}
            fn prepared(id: i64) -> laravel::db::Query<'static> {
                db::query!("DELETE FROM accounts").bind(id)
            }
            fn prepared_connection(id: i64) -> laravel::Result<laravel::db::Query<'static>> {
                Ok(db::default_connection()?.query("DELETE FROM accounts").bind(id))
            }
            async fn process(id: i64) -> laravel::Result<()> {
                consume(db::query!("DELETE FROM accounts").bind(id));
                db::query!("DELETE FROM accounts").bind(id);
                Ok(())
            }"#,
        );
        assert_eq!(findings.len(), 3, "{findings:?}");
        assert!(
            findings.iter().all(|row| {
                row.rule == "ownership-unknown"
                    && row.reason == Some("unconfirmed_target")
                    && row.resource.as_deref() == Some("table:accounts")
            }),
            "{findings:?}"
        );
    }

    #[test]
    fn generic_parameters_shadow_native_receivers_in_functions_and_impls() {
        let findings = inspect(
            r#"use laravel::db; use laravel::db::Connection;
            fn direct<Connection>(tx: &Connection) {
                db::query!(tx, "SELECT id FROM accounts").select();
            }
            struct Wrapper;
            impl<Connection> Wrapper {
                fn method(tx: &Connection) {
                    db::query!(tx, "SELECT id FROM accounts").select();
                }
            }
            trait Deferred<Connection> {
                fn method(tx: &Connection) {
                    db::query!(tx, "SELECT id FROM accounts").select();
                }
            }"#,
        );
        assert!(
            findings.iter().all(|row| {
                row.rule == "ownership-unknown"
                    && row.reason == Some("unresolved_connection")
                    && row.resource.as_deref() == Some("table:accounts")
            }),
            "{findings:?}"
        );
        assert_eq!(findings.len(), 3, "{findings:?}");
    }

    #[test]
    fn closure_and_pattern_bindings_reject_inherited_receiver_proof() {
        let findings = inspect(
            r#"use laravel::db; use laravel::db::Transaction;
            async fn process(tx: &mut Transaction<'_>, optional: Option<Connectish>, connections: Vec<Connectish>) -> laravel::Result<()> {
                let closure = |tx: Connectish| {
                    db::query!(tx, "SELECT id FROM accounts").select().await
                };
                match optional {
                    Some(tx) => { db::query!(tx, "SELECT id FROM accounts").select().await?; }
                    None => {}
                }
                if let Some(tx) = optional {
                    db::query!(tx, "SELECT id FROM accounts").select().await?;
                }
                for tx in connections {
                    db::query!(tx, "SELECT id FROM accounts").select().await?;
                }
                Ok(())
            }"#,
        );
        assert!(
            !findings.iter().any(|row| row.rule == "write-owner"),
            "{findings:?}"
        );
        assert!(
            findings.iter().all(|row| {
                row.rule == "ownership-unknown"
                    && row.reason == Some("unresolved_connection")
                    && row.resource.as_deref() == Some("table:accounts")
            }),
            "{findings:?}"
        );
        assert_eq!(findings.len(), 4, "{findings:?}");
    }

    #[test]
    fn escaped_queries_retain_candidates_without_manufacturing_proof() {
        let findings = inspect(
            r#"use laravel::db;
            async fn process() -> laravel::Result<()> {
                let query = db::query!("DELETE FROM accounts");
                let alias = query;
                alias.delete().await?;
                let delayed = db::query!("DELETE FROM accounts");
                let unrelated = 1;
                delayed.delete().await?;
                consume(db::query!("DELETE FROM accounts"));
                Ok(())
            }"#,
        );
        assert!(
            !findings.iter().any(|row| row.rule == "write-owner"),
            "{findings:?}"
        );
        assert!(findings.iter().all(|row| {
            row.rule == "ownership-unknown"
                && row.classification == "unknown"
                && row.reason == Some("unconfirmed_target")
        }));
        assert!(
            findings
                .iter()
                .all(|row| row.resource.as_deref() == Some("table:accounts"))
        );
        assert_eq!(findings.len(), 3, "{findings:?}");
    }

    #[test]
    fn conditional_optional_dependencies_remain_governed_by_the_all_features_graph() {
        let root = std::env::temp_dir();
        let metadata: Metadata = serde_json::from_value(json!({
            "workspace_root":root, "build_directory":root.join("target"),
            "workspace_members":["app","billing"],
            "packages":[
                {"id":"app","name":"app","manifest_path":root.join("app/Cargo.toml"),"targets":[],"metadata":{"dune":{"schema":2,"role":"application","owns":[]}}},
                {"id":"billing","name":"billing","manifest_path":root.join("billing/Cargo.toml"),"targets":[],"metadata":{"dune":{"schema":2,"role":"package","features":{"reports":{"owns":[]}}}}},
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
        let billing_files = [
            (
                "src/lib.rs".into(),
                syn::parse_file("pub mod features;").unwrap(),
            ),
            (
                "src/features/mod.rs".into(),
                syn::parse_file("pub mod reports;").unwrap(),
            ),
            (
                "src/features/reports/mod.rs".into(),
                syn::parse_file("pub mod private;").unwrap(),
            ),
            (
                "src/features/reports/private.rs".into(),
                syn::parse_file("pub fn probe() {}").unwrap(),
            ),
        ];
        let files = [(
            "src/lib.rs".into(),
            syn::parse_file(
                "#[cfg(feature = \"off\")] use shared::features::reports::private::probe; async fn process() {}",
            )
            .unwrap(),
        )];
        let workspace_modules = BTreeMap::from([
            ("app".into(), boundary_modules(&files)),
            ("billing".into(), boundary_modules(&billing_files)),
        ]);
        let findings = check(
            &metadata,
            app,
            &catalog,
            &files,
            &workspace_modules,
            &BTreeMap::new(),
        );
        assert!(
            findings
                .iter()
                .any(|row| row.rule == "module-boundary" && row.classification == "violation"),
            "{findings:?}"
        );
        let _ = billing;
    }

    #[test]
    fn known_modular_root_writes_remain_confirmed_foreign_writes() {
        let findings = inspect_at(
            "src/lib.rs",
            "use laravel::db; async fn outside() -> laravel::Result<()> { db::table(\"invoices\").delete().await?; Ok(()) }",
        );
        assert!(
            findings.iter().any(|row| {
                row.rule == "write-owner"
                    && row.classification == "violation"
                    && row.reason == Some("confirmed_foreign_write")
                    && row.resource.as_deref() == Some("table:invoices")
                    && row.domain.as_deref() == Some("workspace")
            }),
            "{findings:?}"
        );
        assert!(!findings.iter().any(|row| row.rule == "ownership-unknown"));
    }

    #[test]
    fn undeclared_resources_retain_their_deployment_domain() {
        let findings = inspect(
            "use laravel::db; async fn process() { db::table(\"unclaimed\").delete().await; }",
        );
        assert!(
            findings.iter().any(|row| {
                row.rule == "ownership-unknown"
                    && row.reason == Some("undeclared_resource")
                    && row.domain.as_deref() == Some("workspace")
                    && row.resource.as_deref() == Some("table:unclaimed")
            }),
            "{findings:?}"
        );
    }

    #[test]
    fn escaped_model_update_macro_stays_unconfirmed() {
        let findings = inspect(
            r#"use super::models::Account; use laravel::model::update;
            async fn process() -> laravel::Result<()> {
                let account = Account::find_or_fail(1).await?;
                let escaped = account;
                update!(escaped { cents += 1 }).await?;
                Ok(())
            }"#,
        );
        assert!(
            findings.iter().any(|row| {
                row.rule == "ownership-unknown"
                    && row.reason == Some("unconfirmed_target")
                    && row.model_candidate.as_deref()
                        == Some("app::features::billing::models::Account")
            }),
            "{findings:?}"
        );
        assert!(!findings.iter().any(|row| row.rule == "write-owner"));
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
