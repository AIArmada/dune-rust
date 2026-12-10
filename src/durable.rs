use crate::{
    policy::{Catalog, Package},
    sql::{self, Operation},
};
use std::collections::BTreeSet;
use syn::{Expr, ExprMethodCall, Item, Lit, LitStr, Path, UseTree, visit::Visit};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Domain {
    Db,
    Cache,
    Storage,
    Redis,
}

fn domain_path(path: &Path, local_module: bool) -> Option<(Domain, String)> {
    let names: Vec<_> = path
        .segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect();
    let parts = if names.first().is_some_and(|name| name == "laravel") {
        &names[1..]
    } else {
        if path.leading_colon.is_none() && local_module {
            return None;
        }
        &names[..]
    };
    match parts {
        [module, name] => {
            let domain = match module.as_str() {
                "db" => Domain::Db,
                "cache" => Domain::Cache,
                "storage" => Domain::Storage,
                "redis" => Domain::Redis,
                _ => return None,
            };
            Some((domain, name.clone()))
        }
        _ => None,
    }
}

fn unwrap(expr: &Expr) -> &Expr {
    match expr {
        Expr::Await(value) => unwrap(&value.base),
        Expr::Try(value) => unwrap(&value.expr),
        Expr::Paren(value) => unwrap(&value.expr),
        Expr::Group(value) => unwrap(&value.expr),
        _ => expr,
    }
}

fn chain<'a>(expr: &'a Expr, methods: &mut Vec<&'a ExprMethodCall>) -> &'a Expr {
    collect_chain(expr, methods, false)
}

fn collect_chain<'a>(
    expr: &'a Expr,
    methods: &mut Vec<&'a ExprMethodCall>,
    across_await: bool,
) -> &'a Expr {
    let expr = match expr {
        Expr::Await(value) if across_await || methods.is_empty() => {
            return collect_chain(&value.base, methods, across_await);
        }
        Expr::Try(value) => return collect_chain(&value.expr, methods, across_await),
        Expr::Paren(value) => return collect_chain(&value.expr, methods, across_await),
        Expr::Group(value) => return collect_chain(&value.expr, methods, across_await),
        other => other,
    };
    if let Expr::MethodCall(method) = expr {
        methods.push(method);
        collect_chain(&method.receiver, methods, across_await)
    } else {
        expr
    }
}

fn literal(expr: &Expr) -> Option<String> {
    match unwrap(expr) {
        Expr::Lit(value) => match &value.lit {
            Lit::Str(value) => Some(value.value()),
            _ => None,
        },
        _ => None,
    }
}

fn valid_redis_name(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'_' | b'-')
        })
}

fn database_escape(name: &str) -> bool {
    matches!(
        name,
        "connection"
            | "default_connection"
            | "using_connection"
            | "raw"
            | "schema"
            | "query"
            | "statement"
            | "unprepared"
            | "begin_transaction"
            | "outside_transaction"
            | "add_connection"
            | "remove_connection"
    )
}

fn write_method(domain: Domain, name: &str) -> bool {
    match domain {
        Domain::Db => matches!(
            name,
            "insert"
                | "insert_get_id"
                | "insert_or_ignore"
                | "upsert"
                | "update"
                | "update_values"
                | "update_or_insert"
                | "delete"
                | "increment"
                | "decrement"
        ),
        Domain::Cache => matches!(
            name,
            "put"
                | "put_many"
                | "add"
                | "forget"
                | "pull"
                | "touch"
                | "remember"
                | "flexible"
                | "increment"
                | "decrement"
                | "increment_or_add"
                | "decrement_or_add"
        ),
        Domain::Storage => matches!(
            name,
            "put"
                | "write_stream"
                | "delete"
                | "make_directory"
                | "delete_directory"
                | "copy"
                | "move_file"
                | "append"
                | "prepend"
        ),
        Domain::Redis => matches!(
            name,
            "set"
                | "set_ex"
                | "set_nx"
                | "del"
                | "expire"
                | "persist"
                | "incr"
                | "decr"
                | "hset"
                | "hdel"
                | "sadd"
                | "srem"
                | "zadd"
                | "zrem"
                | "lpush"
                | "rpush"
                | "lpop"
                | "rpop"
                | "publish"
                | "xadd"
                | "xdel"
                | "xtrim"
        ),
    }
}

fn read_method(domain: Domain, name: &str) -> bool {
    match domain {
        Domain::Db => matches!(
            name,
            "get"
                | "first"
                | "find"
                | "value"
                | "pluck"
                | "count"
                | "exists"
                | "doesnt_exist"
                | "max"
                | "min"
                | "sum"
                | "avg"
        ),
        Domain::Cache => matches!(name, "get" | "has" | "many" | "missing"),
        Domain::Storage => matches!(
            name,
            "get"
                | "json"
                | "get_with_limit"
                | "exists"
                | "missing"
                | "url"
                | "size"
                | "last_modified"
                | "files"
                | "directories"
                | "read_stream"
                | "temporary_url"
        ),
        Domain::Redis => matches!(
            name,
            "get"
                | "exists"
                | "ttl"
                | "pttl"
                | "hget"
                | "hgetall"
                | "smembers"
                | "scard"
                | "zcard"
                | "zscore"
                | "lrange"
                | "llen"
                | "xlen"
                | "xrange"
        ),
    }
}

fn modifier(domain: Domain, name: &str) -> bool {
    domain == Domain::Db
        && matches!(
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

fn sql_method(operation: Operation, name: &str) -> bool {
    match operation {
        Operation::Select => matches!(
            name,
            "select" | "select_one" | "select_as" | "select_one_as" | "scalar"
        ),
        Operation::Insert => matches!(
            name,
            "insert"
                | "insert_returning_id"
                | "insert_returning"
                | "insert_returning_all"
                | "insert_returning_as"
                | "insert_returning_all_as"
        ),
        Operation::Update => matches!(
            name,
            "update"
                | "update_returning"
                | "update_returning_all"
                | "update_returning_as"
                | "update_returning_all_as"
        ),
        Operation::Delete => matches!(
            name,
            "delete"
                | "delete_returning"
                | "delete_returning_all"
                | "delete_returning_as"
                | "delete_returning_all_as"
        ),
    }
}

#[derive(Default)]
struct Findings {
    issues: BTreeSet<String>,
}

impl Findings {
    fn add(&mut self, rule: &str, message: impl AsRef<str>) {
        self.issues.insert(format!("{rule}: {}", message.as_ref()));
    }
}

struct Checker<'a> {
    writer: Option<String>,
    models: &'a crate::orm::Models,
    model_scope: crate::scope::Scope,
    redis_catalog: &'a crate::redis_inputs::Catalog,
    instances: crate::orm::InstanceBindings,
    redis_inputs: crate::redis_inputs::Inputs,
    allowed: &'a dyn Fn(&str, Option<&str>) -> bool,
    transaction_allowed: &'a dyn Fn(Option<&str>) -> bool,
    findings: Findings,
}

impl Checker<'_> {
    fn domain_path(&self, path: &Path) -> Option<(Domain, String)> {
        domain_path(
            path,
            self.redis_catalog.local_module(&self.model_scope, path),
        )
    }

    fn authorize(&mut self, resource: &str) {
        if !(self.allowed)(resource, self.writer.as_deref()) {
            self.findings.add(
                "write-owner",
                format!(
                    "unauthorized writer {} for {resource}",
                    self.writer.as_deref().unwrap_or("<unresolved>")
                ),
            );
        }
    }

    fn native_call(
        &mut self,
        domain: Domain,
        name: &str,
        args: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
        methods: &[&ExprMethodCall],
    ) {
        if domain == Domain::Redis {
            self.redis(name, args, methods);
            return;
        }
        let handle = matches!(
            (domain, name),
            (Domain::Db, "table") | (Domain::Cache, "store") | (Domain::Storage, "disk")
        );
        if handle {
            let resource = if args.len() == 1 {
                args.first().and_then(literal)
            } else {
                None
            };
            let Some(resource) = resource else {
                self.findings.add(
                    "write-owner",
                    "native durable handle requires a literal resource name",
                );
                return;
            };
            let kind = if domain == Domain::Db {
                "table"
            } else {
                "store"
            };
            let Some((terminal, preceding)) = methods.split_first() else {
                self.findings.add(
                    "write-owner",
                    "native durable handles must not escape a direct terminal chain",
                );
                return;
            };
            if preceding
                .iter()
                .any(|method| !modifier(domain, &method.method.to_string()))
            {
                self.findings.add(
                    "write-owner",
                    "unsupported or retargeted durable handle chain",
                );
                return;
            }
            let terminal = terminal.method.to_string();
            if write_method(domain, &terminal) {
                self.authorize(&format!("{kind}:{resource}"));
            } else if !read_method(domain, &terminal) {
                self.findings.add(
                    "write-owner",
                    format!("unsupported durable terminal {terminal}"),
                );
            }
            return;
        }
        if domain == Domain::Db && name == "transaction" {
            if !(self.transaction_allowed)(self.writer.as_deref()) {
                self.findings.add(
                    "transaction-owner",
                    "transaction must be inside a declared owning action",
                );
            }
            if args.len() != 1 || !matches!(args.first(), Some(Expr::Closure(_))) {
                self.findings.add(
                    "transaction-owner",
                    "transaction requires a directly visible closure",
                );
            }
        } else if domain == Domain::Db && database_escape(name) {
            self.findings.add(
                "schema-sql",
                format!("unsupported native database escape {name}"),
            );
        } else if matches!(domain, Domain::Cache | Domain::Storage) && !read_method(domain, name) {
            self.findings.add("write-owner", format!("default, dynamic or unsupported durable operation {name}; use a literal named store"));
        }
    }

    fn redis_resource(expression: &Expr) -> Option<String> {
        let value = if let Some(value) = literal(expression) {
            value
        } else if let Expr::Macro(expression) = unwrap(expression)
            && expression.mac.path.is_ident("format")
        {
            use syn::{Token, punctuated::Punctuated};
            let args = expression
                .mac
                .parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated)
                .ok()?;
            let value = literal(args.first()?)?;
            let (prefix, suffix) = value.split_once(':')?;
            if !valid_redis_name(prefix) || suffix.is_empty() {
                return None;
            }
            return Some(format!("redis-prefix:{prefix}"));
        } else {
            return None;
        };
        if let Some((prefix, suffix)) = value.split_once(':') {
            if !valid_redis_name(prefix) || suffix.is_empty() {
                return None;
            }
            Some(format!("redis-prefix:{prefix}"))
        } else if valid_redis_name(&value) {
            Some(format!("redis-key:{value}"))
        } else {
            None
        }
    }

    fn redis_key(&self, expression: &Expr) -> Option<BTreeSet<String>> {
        self.redis_inputs.resource(expression)
    }

    fn redis_eval(&mut self, methods: &[&ExprMethodCall]) -> Result<(), String> {
        let (eval, rest) = methods.split_last().ok_or("missing native eval")?;
        if eval.args.len() != 1 {
            return Err("native eval requires exactly one literal script".into());
        }
        let script = eval
            .args
            .first()
            .and_then(|expression| self.redis_inputs.script(expression))
            .ok_or("unresolved Lua script; use a literal script or same-file literal constant")?;
        let access = crate::redis_lua::inspect(&script)?;
        let mut keys = Vec::new();
        let mut arguments = 0usize;
        for method in rest.iter().rev() {
            if method.args.len() != 1 {
                return Err("invalid native eval key or argument arity".into());
            }
            match method.method.to_string().as_str() {
                "key" => keys.push(
                    self.redis_key(method.args.first().ok_or("missing key")?).ok_or(
                        "unresolved Redis script key; use a literal key or fixed literal namespace",
                    )?,
                ),
                "arg" => arguments += 1,
                _ => return Err("unsupported native eval chain".into()),
            }
        }
        if access.keys.iter().any(|index| *index > keys.len())
            || access.arguments.iter().any(|index| *index > arguments)
            || access.keys.len() != keys.len()
        {
            return Err("Redis script key/argument inventory mismatch".into());
        }
        for index in access.writes {
            for resource in &keys[index - 1] {
                self.authorize(resource);
            }
        }
        Ok(())
    }

    fn redis(
        &mut self,
        name: &str,
        args: &syn::punctuated::Punctuated<Expr, syn::Token![,]>,
        methods: &[&ExprMethodCall],
    ) {
        if name == "default_connection"
            && args.is_empty()
            && methods.last().is_some_and(|method| method.method == "eval")
        {
            if let Err(error) = self.redis_eval(methods) {
                self.findings.add("redis-owner", error);
            }
            return;
        }
        let (operation, arguments) =
            if name == "default_connection" && args.is_empty() && methods.len() == 1 {
                (methods[0].method.to_string(), &methods[0].args)
            } else if methods.is_empty() && name != "default_connection" && name != "connection" {
                (name.to_owned(), args)
            } else {
                self.findings.add(
                    "redis-owner",
                    "unresolved Redis connection or command chain",
                );
                return;
            };
        if read_method(Domain::Redis, &operation) {
            return;
        }
        if !write_method(Domain::Redis, &operation) {
            self.findings.add("redis-owner", format!("unsupported Redis operation {operation}; raw commands, scripts, pipelines and dynamic connections need separate ownership proof"));
            return;
        }
        if operation == "del" {
            let Some(argument) = arguments.first() else {
                self.findings
                    .add("redis-owner", "missing Redis deletion keys");
                return;
            };
            let values: Vec<&Expr> = match unwrap(argument) {
                Expr::Array(array) => array.elems.iter().collect(),
                Expr::Reference(reference) => match unwrap(&reference.expr) {
                    Expr::Array(array) => array.elems.iter().collect(),
                    value => vec![value],
                },
                value => vec![value],
            };
            if values.is_empty() || arguments.len() != 1 {
                self.findings.add(
                    "redis-owner",
                    "Redis deletion requires an explicit nonempty key inventory",
                );
            }
            for value in values {
                if let Some(key) = self.redis_key(value) {
                    for resource in key {
                        self.authorize(&resource);
                    }
                } else {
                    self.findings
                        .add("redis-owner", "unresolved Redis deletion key");
                }
            }
            return;
        }
        let Some(key) = arguments
            .first()
            .and_then(|expression| self.redis_key(expression))
        else {
            self.findings.add(
                "redis-owner",
                "Redis writes require a literal key or fixed literal namespace",
            );
            return;
        };
        for resource in key {
            self.authorize(&resource);
        }
    }

    fn model_call(&mut self, path: &Path, methods: &[&ExprMethodCall]) -> bool {
        let mut segments = path.segments.iter().rev();
        let Some(operation) = segments.next() else {
            return false;
        };
        let mut model = path.clone();
        model.segments.pop();
        if self.models.factory(&model) {
            self.findings.add("model-owner", "native factory execution is test setup; delegate production mutations to explicit owning actions");
            return true;
        }
        let Some(table) = self.models.path_table(&model, &self.model_scope) else {
            return false;
        };
        let Some(table) = table.map(str::to_owned) else {
            self.findings
                .add("model-owner", "unresolved native model table");
            return true;
        };
        let operation = operation.ident.to_string();
        if operation == "query" {
            if let Some((terminal, preceding)) = methods.split_first() {
                let instance_write = matches!(
                    terminal.method.to_string().as_str(),
                    "delete" | "delete_quietly" | "increment" | "decrement" | "update_values"
                ) && preceding.first().is_some_and(|method| {
                    matches!(
                        method.method.to_string().as_str(),
                        "first" | "first_or_fail" | "find" | "find_or_fail"
                    )
                }) && preceding[1..]
                    .iter()
                    .all(|method| modifier(Domain::Db, &method.method.to_string()));
                if instance_write {
                    self.authorize(&table);
                } else if preceding
                    .iter()
                    .any(|method| !modifier(Domain::Db, &method.method.to_string()))
                {
                    self.findings.add(
                        "model-owner",
                        "unsupported or retargeted native model query",
                    );
                } else if write_method(Domain::Db, &terminal.method.to_string()) {
                    self.authorize(&table);
                } else if !read_method(Domain::Db, &terminal.method.to_string())
                    && !matches!(
                        terminal.method.to_string().as_str(),
                        "find_or_fail" | "first_or_fail"
                    )
                {
                    self.findings
                        .add("model-owner", "unsupported native model query terminal");
                }
            } else {
                self.findings
                    .add("model-owner", "native model query handle escape");
            }
        } else if matches!(
            operation.as_str(),
            "insert"
                | "upsert"
                | "create"
                | "update_or_create"
                | "first_or_create"
                | "delete"
                | "destroy"
        ) {
            if !methods.is_empty() || operation == "create" {
                self.findings.add(
                    "model-owner",
                    "unsupported model write builder; use an explicit supported native operation",
                );
            } else {
                self.authorize(&table);
            }
        } else if matches!(operation.as_str(), "find" | "find_or_fail" | "all") {
            if methods.len() == 1
                && operation != "all"
                && matches!(
                    methods[0].method.to_string().as_str(),
                    "delete" | "delete_quietly" | "increment" | "decrement" | "update_values"
                )
            {
                self.authorize(&table);
            } else if !methods.is_empty() {
                self.findings
                    .add("model-owner", "unsupported chained native model lookup");
            }
        } else {
            self.findings.add(
                "model-owner",
                format!("unsupported native model operation {operation}"),
            );
        }
        true
    }

    fn model_instance(&mut self, path: &Path, methods: &[&ExprMethodCall]) -> bool {
        let Some(name) = path.get_ident() else {
            return false;
        };
        let Some(table) = self.instances.table(&name.to_string()) else {
            return false;
        };
        if methods.is_empty() {
            return false;
        }
        let table = table.map(str::to_owned);
        let operation = methods[0].method.to_string();
        if let Some(table) = table.as_deref()
            && let Some((relation_call, chain)) = methods.split_last()
            && !chain.is_empty()
            && relation_call.args.is_empty()
            && let Some(relation) = self
                .models
                .relation(table, &relation_call.method.to_string())
                .cloned()
        {
            let terminal = &chain[0];
            let operation = terminal.method.to_string();
            let preceding = &chain[1..];
            let valid_chain = preceding
                .iter()
                .all(|method| modifier(Domain::Db, &method.method.to_string()));
            if let Some(pivot) = &relation.pivot
                && preceding.is_empty()
                && matches!(
                    operation.as_str(),
                    "attach" | "detach" | "sync" | "toggle" | "update_join_row"
                )
            {
                self.authorize(pivot);
            } else if valid_chain
                && matches!(
                    operation.as_str(),
                    "delete" | "increment" | "decrement" | "update_values"
                )
            {
                self.authorize(&relation.related);
            } else if !valid_chain || !read_method(Domain::Db, &operation) {
                self.findings.add(
                    "model-owner",
                    "unsupported or retargeted native relationship query",
                );
            }
            return true;
        }
        if methods.len() == 1
            && matches!(
                operation.as_str(),
                "delete" | "delete_quietly" | "increment" | "decrement" | "update_values"
            )
        {
            if let Some(table) = table {
                self.authorize(&table);
            } else {
                self.findings.add(
                    "model-owner",
                    "unresolved native instance origin or connection",
                );
            }
        } else if methods.len() != 1 || !matches!(operation.as_str(), "refresh" | "is" | "is_not") {
            self.findings.add(
                "model-owner",
                format!("unsupported model instance or relationship operation {operation}"),
            );
        }
        true
    }

    fn mutation_target(&self, target: &Expr, create: bool) -> Option<(String, Option<String>)> {
        let mut methods = Vec::new();
        let root = chain(target, &mut methods);
        match root {
            Expr::Path(path) if path.qself.is_none() => {
                let table = self
                    .instances
                    .table(&path.path.get_ident()?.to_string())??;
                if methods.is_empty() {
                    return (!create).then(|| (table.to_owned(), None));
                }
                let (relation, modifiers) = methods.split_last()?;
                if !relation.args.is_empty()
                    || create && !modifiers.is_empty()
                    || modifiers
                        .iter()
                        .any(|method| !modifier(Domain::Db, &method.method.to_string()))
                {
                    return None;
                }
                let relation = self.models.relation(table, &relation.method.to_string())?;
                Some((
                    relation.related.clone(),
                    if create { relation.pivot.clone() } else { None },
                ))
            }
            Expr::Call(call) if !create && call.args.is_empty() => {
                let Expr::Path(path) = &*call.func else {
                    return None;
                };
                let mut model = path.path.clone();
                if path.qself.is_some()
                    || model.segments.pop()?.into_value().ident != "query"
                    || methods
                        .iter()
                        .any(|method| !modifier(Domain::Db, &method.method.to_string()))
                {
                    return None;
                }
                Some((
                    self.models
                        .path_table(&model, &self.model_scope)??
                        .to_owned(),
                    None,
                ))
            }
            _ => None,
        }
    }

    fn explicit_model_mutation(&mut self, mac: &syn::Macro, create: bool) -> Result<(), String> {
        let mutation = mac.parse_body::<crate::orm::ModelMutation>().map_err(
            |_| "opaque model mutation requires an explicit native receiver and field expressions",
        )?;
        if create && mutation.fields.iter().any(|field| field.arithmetic) {
            return Err("arithmetic model creation fields are unsupported".into());
        }
        let (table, pivot) = self
            .mutation_target(&mutation.target, create)
            .ok_or("unresolved or retargeted native model mutation receiver")?;
        self.authorize(&table);
        if let Some(pivot) = pivot {
            self.authorize(&pivot);
        }
        let resources = if create {
            self.models.create_fields(
                &table,
                mutation
                    .fields
                    .iter()
                    .map(|field| (field.name.as_str(), &field.value)),
                &self.model_scope,
            )?
        } else {
            self.models.relationship_fields(
                &table,
                mutation.fields.iter().map(|field| field.name.clone()),
            )?
        };
        for resource in resources {
            self.authorize(&resource);
        }
        let mut methods = Vec::new();
        chain(&mutation.target, &mut methods);
        for method in methods {
            for arg in &method.args {
                self.visit_expr(arg);
            }
        }
        for field in &mutation.fields {
            self.visit_expr(&field.value);
        }
        Ok(())
    }

    fn model_macro(&mut self, mac: &syn::Macro) -> bool {
        let names: Vec<_> = mac
            .path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        if matches!(names.last().map(String::as_str), Some("create" | "update"))
            && (names.len() == 1 || names.iter().any(|part| part == "model"))
        {
            if names.last().is_some_and(|name| name == "update") {
                if let Err(error) = self.explicit_model_mutation(mac, false) {
                    self.findings.add("model-owner", error);
                }
            } else if mac.parse_body::<Expr>().is_ok() {
                match self.models.create_targets(mac, &self.model_scope) {
                    Ok(resources) => {
                        for resource in resources {
                            self.authorize(&resource);
                        }
                    }
                    Err(error) => self.findings.add("model-owner", error),
                }
                if let Ok(expression) = mac.parse_body::<Expr>() {
                    self.visit_expr(&expression);
                }
            } else if let Err(error) = self.explicit_model_mutation(mac, true) {
                self.findings.add("model-owner", error);
            }
            return true;
        }
        false
    }

    fn raw_query(&mut self, mac: &syn::Macro, methods: &[&ExprMethodCall]) {
        let parsed = mac
            .parse_body::<LitStr>()
            .map_err(|_| "query requires one literal SQL template".to_owned())
            .and_then(|literal| sql::parse(&literal.value()));
        match parsed {
            Ok(query) => {
                if methods.len() != 1
                    || !sql_method(query.operation, &methods[0].method.to_string())
                {
                    self.findings.add(
                        "schema-sql",
                        "SQL statement and terminal operation do not match",
                    );
                } else if query.operation != Operation::Select {
                    self.authorize(&format!("table:{}", query.table));
                }
            }
            Err(error) => self.findings.add("schema-sql", error),
        }
    }

    fn inspect_use(&mut self, tree: &UseTree, prefix: &mut Vec<String>) {
        match tree {
            UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.inspect_use(&path.tree, prefix);
                prefix.pop();
            }
            UseTree::Group(group) => {
                for item in &group.items {
                    self.inspect_use(item, prefix);
                }
            }
            UseTree::Rename(rename) => {
                if prefix
                    .iter()
                    .any(|name| matches!(name.as_str(), "db" | "cache" | "storage" | "redis"))
                    || matches!(
                        rename.ident.to_string().as_str(),
                        "laravel" | "db" | "cache" | "storage" | "redis" | "model"
                    )
                    || prefix.iter().any(|part| part == "model")
                    || self.models.table(&rename.ident.to_string()).is_some()
                    || self.models.factory(&syn::Path::from(rename.ident.clone()))
                {
                    self.findings.add(
                        "write-owner",
                        "native durable imports must use canonical module names",
                    );
                }
            }
            UseTree::Glob(_) => {
                if prefix.as_slice() == ["laravel", "prelude"] {
                    return;
                }
                if prefix.iter().any(|name| {
                    matches!(
                        name.as_str(),
                        "laravel" | "db" | "cache" | "storage" | "redis"
                    )
                }) {
                    self.findings.add(
                        "write-owner",
                        "durable module glob imports obscure target resolution",
                    );
                }
            }
            UseTree::Name(name) => {
                let name = name.ident.to_string();
                if matches!(
                    prefix.first().map(String::as_str),
                    Some("crate" | "self" | "super")
                ) {
                    return;
                }
                let domain = prefix.iter().rev().find_map(|part| match part.as_str() {
                    "db" => Some(Domain::Db),
                    "cache" => Some(Domain::Cache),
                    "storage" => Some(Domain::Storage),
                    "redis" => Some(Domain::Redis),
                    _ => None,
                });
                if domain.is_some_and(|domain| {
                    write_method(domain, &name)
                        || domain == Domain::Db && database_escape(&name)
                        || matches!(
                            (domain, name.as_str()),
                            (Domain::Db, "table" | "transaction")
                                | (Domain::Cache, "store" | "flush" | "build")
                                | (Domain::Storage, "disk" | "build")
                                | (Domain::Redis, "default_connection" | "connection")
                        )
                }) {
                    self.findings.add(
                        "write-owner",
                        "import the native module rather than its durable operation",
                    );
                }
            }
        }
    }
}

impl<'ast> Visit<'ast> for Checker<'_> {
    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.inspect_use(&item.tree, &mut Vec::new());
    }

    fn visit_item_extern_crate(&mut self, item: &'ast syn::ItemExternCrate) {
        if item.ident == "laravel" && item.rename.is_some() {
            self.findings.add(
                "write-owner",
                "native Laravel crate aliases obscure durable target resolution",
            );
        }
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        let previous = self.redis_inputs.snapshot();
        for statement in &block.stmts {
            self.visit_stmt(statement);
            self.redis_inputs.activate(statement);
        }
        self.redis_inputs.restore(previous);
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        let previous = self.writer.take();
        let redis_inputs = std::mem::take(&mut self.redis_inputs);
        let scope = self.model_scope.for_function(item);
        let previous_scope = std::mem::replace(&mut self.model_scope, scope);
        let instances = std::mem::replace(
            &mut self.instances,
            crate::orm::InstanceBindings::build(item, self.models, &self.model_scope),
        );
        syn::visit::visit_item_fn(self, item);
        self.instances = instances;
        self.model_scope = previous_scope;
        self.redis_inputs = redis_inputs;
        self.writer = previous;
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
        syn::visit::visit_item_mod(self, item);
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        let mut methods = Vec::new();
        let root = chain(expr, &mut methods);
        if matches!(root, Expr::Await(_)) {
            let mut full = Vec::new();
            let base = collect_chain(expr, &mut full, true);
            let recognized = match base {
                Expr::Call(call) => {
                    if let Expr::Path(path) = unwrap(&call.func)
                        && self.model_call(&path.path, &full)
                    {
                        for arg in &call.args {
                            self.visit_expr(arg);
                        }
                        true
                    } else {
                        false
                    }
                }
                Expr::Path(path) => self.model_instance(&path.path, &full),
                Expr::Macro(expression) if self.model_macro(&expression.mac) => {
                    self.findings.add(
                        "model-owner",
                        "unsupported chained native model mutation result",
                    );
                    true
                }
                _ => false,
            };
            if recognized {
                for method in full {
                    for arg in &method.args {
                        self.visit_expr(arg);
                    }
                }
                return;
            }
        }
        match root {
            Expr::Path(path) if self.model_instance(&path.path, &methods) => {
                for method in methods {
                    for arg in &method.args {
                        self.visit_expr(arg);
                    }
                }
                return;
            }
            Expr::Call(call) => {
                if let Expr::Path(path) = unwrap(&call.func)
                    && self.model_call(&path.path, &methods)
                {
                    for arg in &call.args {
                        self.visit_expr(arg);
                    }
                    for method in methods {
                        for arg in &method.args {
                            self.visit_expr(arg);
                        }
                    }
                    return;
                }
                if let Expr::Path(path) = unwrap(&call.func)
                    && let Some((domain, name)) = self.domain_path(&path.path)
                {
                    self.native_call(domain, &name, &call.args, &methods);
                    for arg in &call.args {
                        self.visit_expr(arg);
                    }
                    for method in methods {
                        for arg in &method.args {
                            self.visit_expr(arg);
                        }
                    }
                    return;
                }
            }
            Expr::Macro(expression) => {
                if self.model_macro(&expression.mac) {
                    if !methods.is_empty() {
                        self.findings.add(
                            "model-owner",
                            "unsupported chained native model mutation result",
                        );
                    }
                    for method in methods {
                        for arg in &method.args {
                            self.visit_expr(arg);
                        }
                    }
                    return;
                }
                if let Some((Domain::Db, name)) = self.domain_path(&expression.mac.path) {
                    if name == "query" {
                        self.raw_query(&expression.mac, &methods);
                        for method in methods {
                            for arg in &method.args {
                                self.visit_expr(arg);
                            }
                        }
                        return;
                    }
                    if name == "raw" {
                        self.findings
                            .add("schema-sql", "opaque raw SQL expression is unsupported");
                        return;
                    }
                }
            }
            _ => {}
        }
        syn::visit::visit_expr(self, expr);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        if self.model_macro(mac) {
            return;
        }
        if mac.path.is_ident("format") {
            use syn::{Token, punctuated::Punctuated};
            match mac.parse_body_with(Punctuated::<Expr, Token![,]>::parse_terminated) {
                Ok(args) => {
                    for arg in &args {
                        self.visit_expr(arg);
                    }
                }
                Err(_) => self.findings.add("write-owner", "opaque format arguments"),
            }
            return;
        }
        if mac.path.is_ident("values")
            || self
                .domain_path(&mac.path)
                .is_some_and(|(domain, name)| domain == Domain::Db && name == "values")
        {
            match syn::parse_str::<Expr>(&format!("DuneValues {{ {} }}", mac.tokens)) {
                Ok(expression) => self.visit_expr(&expression),
                Err(_) => self
                    .findings
                    .add("write-owner", "opaque native values expression"),
            }
            return;
        }
        if self.domain_path(&mac.path).is_some_and(|(domain, name)| {
            domain == Domain::Db && matches!(name.as_str(), "query" | "raw")
        }) {
            self.findings
                .add("schema-sql", "native SQL requires a visible terminal");
        }
        syn::visit::visit_macro(self, mac);
    }

    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        let mut model = path.path.clone();
        if model.segments.len() > 1 {
            let operation = model.segments.pop().unwrap().into_value().ident.to_string();
            if matches!(
                operation.as_str(),
                "query"
                    | "insert"
                    | "upsert"
                    | "create"
                    | "update_or_create"
                    | "first_or_create"
                    | "delete"
                    | "destroy"
                    | "factory"
            ) && self.models.path_table(&model, &self.model_scope).is_some()
                || self.models.factory(&model)
            {
                self.findings.add(
                    "model-owner",
                    "native model callable capture is unsupported",
                );
            }
        }
        if self.domain_path(&path.path).is_some_and(|(domain, name)| {
            if domain == Domain::Redis {
                return true;
            }
            matches!(
                (domain, name.as_str()),
                (Domain::Db, "table" | "transaction")
                    | (Domain::Cache, "store")
                    | (Domain::Storage, "disk")
            ) || (domain == Domain::Db && database_escape(&name))
                || write_method(domain, &name)
        }) {
            self.findings
                .add("write-owner", "durable callable capture is unsupported");
        }
        if self.models.factory(&path.path) {
            self.findings.add(
                "model-owner",
                "native factory value escape is unsupported in production",
            );
        }
        syn::visit::visit_expr_path(self, path);
    }
}

fn factory_builder<'a>(
    item: &syn::ItemImpl,
    method: &'a syn::ImplItemFn,
    file: &syn::File,
    models: &crate::orm::Models,
    scope: &crate::scope::Scope,
) -> Option<&'a syn::Macro> {
    if item.trait_.is_some()
        || !item.attrs.is_empty()
        || !item.generics.params.is_empty()
        || item.unsafety.is_some()
        || method.sig.ident != "definition"
        || method.sig.asyncness.is_some()
        || method.sig.unsafety.is_some()
        || method.sig.abi.is_some()
        || !method.sig.generics.params.is_empty()
        || !method.attrs.is_empty()
        || method.sig.inputs.len() != 1
    {
        return None;
    }
    let syn::FnArg::Typed(argument) = method.sig.inputs.first()? else {
        return None;
    };
    let syn::Type::Reference(reference) = &*argument.ty else {
        return None;
    };
    if reference.mutability.is_none()
        || !matches!(&*reference.elem, syn::Type::Path(path) if scope.native_model_member(&path.path, "Faker"))
    {
        return None;
    }
    let syn::Type::Path(factory) = &*item.self_ty else {
        return None;
    };
    let factory = factory.path.get_ident()?;
    let mut declarations = file.items.iter().filter_map(|entry| {
        let Item::Struct(entry) = entry else {
            return None;
        };
        if entry.ident != *factory || !matches!(entry.fields, syn::Fields::Unit) {
            return None;
        }
        entry
            .attrs
            .iter()
            .find(|attr| scope.native_model_member(attr.path(), "factory"))
    });
    let model = declarations.next()?.parse_args::<Path>().ok()?;
    if declarations.next().is_some() {
        return None;
    }
    let expected = models.path_table(&model, scope)??;
    let identity = scope.resolve(&model)?;
    let syn::ReturnType::Type(_, ty) = &method.sig.output else {
        return None;
    };
    let syn::Type::ImplTrait(ty) = &**ty else {
        return None;
    };
    if ty.bounds.len() != 1 {
        return None;
    }
    let syn::TypeParamBound::Trait(bound) = ty.bounds.first()? else {
        return None;
    };
    if !scope.native_model_member(&bound.path, "IntoCreate") {
        return None;
    }
    let syn::PathArguments::AngleBracketed(args) = &bound.path.segments.last()?.arguments else {
        return None;
    };
    let Some(syn::GenericArgument::Type(returned)) = args.args.first() else {
        return None;
    };
    if args.args.len() != 1
        || !matches!(returned, syn::Type::Path(path) if scope.resolve(&path.path).as_ref() == Some(&identity))
        || models.type_table(returned, scope)?? != expected
    {
        return None;
    }
    let [syn::Stmt::Expr(Expr::Macro(expression), None)] = method.block.stmts.as_slice() else {
        return None;
    };
    let mac = &expression.mac;
    if !scope.native_model_member(&mac.path, "create") {
        return None;
    }
    let Expr::Struct(created) = mac.parse_body::<Expr>().ok()? else {
        return None;
    };
    if scope.resolve(&created.path).as_ref() != Some(&identity)
        || models.path_table(&created.path, scope)?? != expected
        || models.create_targets(mac, scope).is_err()
    {
        return None;
    }
    Some(mac)
}

fn inspect_with_catalog(
    file: &syn::File,
    relative: &str,
    allowed: &dyn Fn(&str, Option<&str>) -> bool,
    transaction: &dyn Fn(Option<&str>) -> bool,
    models: &crate::orm::Models,
    redis_catalog: &std::rc::Rc<crate::redis_inputs::Catalog>,
) -> BTreeSet<String> {
    let mut checker = Checker {
        writer: None,
        models,
        model_scope: crate::scope::Scope::build(file, relative),
        redis_catalog,
        instances: crate::orm::InstanceBindings::default(),
        redis_inputs: crate::redis_inputs::Inputs::default(),
        allowed,
        transaction_allowed: transaction,
        findings: Findings::default(),
    };
    for item in &file.items {
        if let Item::Fn(function) = item {
            checker.writer = Some(format!("{relative}#{}", function.sig.ident));
            let scope = checker.model_scope.for_function(function);
            let previous_scope = std::mem::replace(&mut checker.model_scope, scope);
            checker.instances =
                crate::orm::InstanceBindings::build(function, models, &checker.model_scope);
            checker.redis_inputs = crate::redis_inputs::Inputs::build(
                function,
                redis_catalog,
                relative,
                Checker::redis_resource,
            );
            for statement in &function.block.stmts {
                checker.visit_stmt(statement);
                checker.redis_inputs.activate(statement);
            }
            checker.instances = crate::orm::InstanceBindings::default();
            checker.model_scope = previous_scope;
            checker.redis_inputs = crate::redis_inputs::Inputs::default();
            checker.writer = None;
        } else if let Item::Impl(implementation) = item {
            for member in &implementation.items {
                if let syn::ImplItem::Fn(method) = member
                    && let Some(mac) =
                        factory_builder(implementation, method, file, models, &checker.model_scope)
                    && let Ok(Expr::Struct(created)) = mac.parse_body::<Expr>()
                {
                    for field in &created.fields {
                        checker.visit_expr(&field.expr);
                    }
                } else {
                    checker.visit_impl_item(member);
                }
            }
        } else {
            checker.visit_item(item);
        }
    }
    checker.findings.issues
}

pub fn redis_catalog(files: &[(String, syn::File)]) -> std::rc::Rc<crate::redis_inputs::Catalog> {
    crate::redis_inputs::Catalog::build(files, Checker::redis_resource)
}

pub fn check(
    file: &syn::File,
    relative: &str,
    package: &Package,
    catalog: &Catalog,
    models: &crate::orm::Models,
    redis_catalog: &std::rc::Rc<crate::redis_inputs::Catalog>,
) -> BTreeSet<String> {
    inspect_with_catalog(
        file,
        relative,
        &|resource, writer| catalog.writer_allowed(package, resource, writer),
        &|writer| catalog.transaction_allowed(package, writer),
        models,
        redis_catalog,
    )
}

#[cfg(test)]
fn inspect(
    file: &syn::File,
    relative: &str,
    allowed: &dyn Fn(&str, Option<&str>) -> bool,
    transaction: &dyn Fn(Option<&str>) -> bool,
    models: &crate::orm::Models,
) -> BTreeSet<String> {
    let catalog = crate::redis_inputs::Catalog::build(
        &[(relative.into(), file.clone())],
        Checker::redis_resource,
    );
    inspect_with_catalog(file, relative, allowed, transaction, models, &catalog)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evaluate(code: &str) -> BTreeSet<String> {
        inspect(
            &syn::parse_file(code).unwrap(),
            "src/actions.rs",
            &|resource, writer| {
                resource == "table:invoices" && writer == Some("src/actions.rs#issue")
                    || resource == "store:billing" && writer == Some("src/actions.rs#issue")
            },
            &|writer| writer == Some("src/actions.rs#issue"),
            &crate::orm::Models::default(),
        )
    }

    #[test]
    fn native_factory_definitions_are_builders_not_authorized_runtime_writers() {
        let base = r#"use laravel::model::{Faker, IntoCreate, create, factory, model}; #[model(table = "users")] struct User {} #[factory(User)] struct UserFactory;"#;
        let check = |source: &str| {
            let file = syn::parse_file(&format!("{base} {source}")).unwrap();
            let (models, findings) =
                crate::orm::Models::build(&[("src/models.rs".into(), file.clone())], |_| true);
            assert!(findings.is_empty());
            inspect(&file, "src/models.rs", &|_, _| false, &|_| false, &models)
        };
        assert!(check(r#"impl UserFactory { fn definition(fake: &mut Faker) -> impl IntoCreate<User> { create!(User { name: fake.name() }) } }"#).is_empty());
        for source in [
            r#"impl UserFactory { async fn definition(fake: &mut Faker) -> impl IntoCreate<User> { create!(User { name: fake.name() }).await } }"#,
            r#"impl UserFactory { fn definition(fake: &mut Faker) -> impl IntoCreate<User> { db::table("users").delete(); create!(User { name: fake.name() }) } }"#,
            r#"impl UserFactory { fn definition(fake: &mut Faker) -> impl IntoCreate<User> { create!(User { name: db::table("users").delete() }) } }"#,
            r#"fn execute() { User::factory().create(); }"#,
            r#"fn execute() { UserFactory::default().create(); }"#,
            r#"fn execute() { let create = User::factory; }"#,
            r#"fn execute(factory: UserFactory) { factory.create(); }"#,
        ] {
            assert!(!check(source).is_empty(), "{source}");
        }
    }

    #[test]
    fn canonical_native_prelude_and_local_storage_modules_are_not_durable_facades() {
        for code in [
            "use laravel::prelude::*; fn handle() {}",
            "use laravel::prelude::*; use laravel::storage; fn issue() { storage::disk(\"billing\").put(key, value); }",
        ] {
            assert!(evaluate(code).is_empty(), "{code}");
        }
        let files = [
            ("src/lib.rs", "mod rooms;"),
            (
                "src/rooms/mod.rs",
                "mod storage; mod actions; fn handle() { storage::change(key); }",
            ),
            ("src/rooms/storage.rs", "fn change(key: &str) {}"),
            (
                "src/rooms/actions.rs",
                "use super::storage; fn handle() { storage::read(key); }",
            ),
        ]
        .map(|(path, source)| (path.to_owned(), syn::parse_file(source).unwrap()));
        let catalog = redis_catalog(&files);
        for (relative, file) in &files {
            assert!(
                inspect_with_catalog(
                    file,
                    relative,
                    &|_, _| false,
                    &|_| false,
                    &crate::orm::Models::default(),
                    &catalog
                )
                .is_empty()
            );
        }
        for code in [
            "use laravel::prelude::*; fn handle() { laravel::storage::disk(\"billing\").put(key, value); }",
            "mod storage; fn handle() { laravel::storage::disk(\"billing\").put(key, value); }",
            "use laravel::storage::*; fn handle() {}",
            "use super::storage; fn handle() { storage::disk(\"billing\").put(key, value); }",
            "use laravel::*; fn handle() {}",
        ] {
            assert!(!evaluate(code).is_empty(), "{code}");
        }
    }

    #[test]
    fn permits_literal_native_table_and_named_store_owned_writes() {
        assert!(evaluate(r#"async fn issue() { db::table("invoices").filter(col("id").eq(1)).update(db::values! { paid: true }).await; cache::store("billing")?.put("key", "value", ttl).await; storage::disk("billing")?.put("key", "value").await; db::query!("UPDATE invoices SET paid = {paid} WHERE id = {id}").update().await; db::transaction(async |_| {}).await; }"#).is_empty());
    }

    #[test]
    fn native_redis_literal_keys_and_streams_require_owning_writers() {
        let check = |code| {
            inspect(
                &syn::parse_file(code).unwrap(),
                "src/actions.rs",
                &|resource, writer| {
                    matches!(
                        resource,
                        "redis-key:counter" | "redis-key:events" | "redis-prefix:rooms"
                    ) && writer == Some("src/actions.rs#issue")
                },
                &|_| false,
                &crate::orm::Models::default(),
            )
        };
        assert!(check(r#"async fn issue() { redis::default_connection()?.incr("counter", 1).await?; redis::default_connection()?.publish("events", message).await?; }"#).is_empty());
        assert!(check(r#"async fn issue() { redis::default_connection()?.set(format!("rooms:{id}"), 1).await?; }"#).is_empty());
        assert!(check(r#"const SCRIPT: &str = "return redis.call('DEL', KEYS[1])"; async fn issue() { let key = format!("rooms:{id}"); redis::default_connection()?.eval(SCRIPT).key(key).await?; }"#).is_empty());
        assert!(
            check(r#"async fn issue() { redis::del(["counter", "events"]).await?; }"#).is_empty()
        );
        assert!(check(r#"async fn issue() { redis::default_connection()?.eval("redis.call('SET', KEYS[1], ARGV[1]) return redis.call('DEL', KEYS[2])").key(format!("rooms:{id}")).key("counter").arg(1).await?; }"#).is_empty());
        for code in [
            r#"fn room(id: i64) -> String { format!("rooms:{id}") } async fn issue() { let key = room(1); let alias = &key; redis::del(alias).await?; }"#,
            r#"fn room(code: &str) -> laravel::Result<String> { if code.is_empty() { return Err(laravel::abort(404)); } Ok(format!("rooms:{code}")) } async fn issue() { redis::del(room("A")?).await?; }"#,
            r#"fn namespace() -> laravel::Result<&'static str> { match laravel::config().section::<Storage>().namespace.as_str() { "rooms" => Ok("rooms"), _ => Err(laravel::abort(503)) } } fn room(code: &str) -> laravel::Result<String> { Ok(format!("{}:{code}", namespace()?)) } async fn issue() { redis::del(room("A")?).await?; }"#,
            r#"fn namespace() -> &'static str { match laravel::config().app.env { Environment::Local => "rooms", _ => "rooms" } } async fn issue() { redis::del(format!("{}:party:1", namespace())).await?; }"#,
            r#"async fn issue() { let key = if condition { "counter" } else { "events" }; redis::del(key).await?; }"#,
        ] {
            assert!(check(code).is_empty(), "{code}");
        }
        for code in [
            r#"fn namespace() -> &'static str { match laravel::config().app.env { Environment::Local => "rooms", _ => "foreign" } } async fn issue() { redis::del(format!("{}:party:1", namespace())).await?; }"#,
            r#"fn room(id: i64) -> String { format!("rooms:{id}") } async fn issue() { let room = other; redis::del(room(1)).await?; }"#,
            r#"fn room(id: i64) -> String { format!("rooms:{id}") } async fn handle() { redis::del(room(1)).await?; }"#,
            r#"fn room() -> String { room() } async fn issue() { redis::del(room()).await?; }"#,
            r#"fn room(code: &str) -> laravel::Result<String> { if code.is_empty() { return Ok("foreign".into()); } Ok(format!("rooms:{code}")) } async fn issue() { redis::del(room("A")?).await?; }"#,
            r#"use other::Ok; fn room() -> laravel::Result<String> { Ok(format!("rooms:A")) } async fn issue() { redis::del(room()?).await?; }"#,
            r#"fn namespace() -> laravel::Result<&'static str> { match configuration { "rooms" => Ok("rooms"), _ => Ok("foreign") } } fn room() -> laravel::Result<String> { Ok(format!("{}:A", namespace()?)) } async fn issue() { redis::del(room()?).await?; }"#,
            r#"fn namespace() -> laravel::Result<String> { Ok(laravel::config().section::<Storage>().namespace.clone()) } async fn issue() { redis::del(format!("{}:A", namespace()?)).await?; }"#,
            r#"fn room() -> &'static str { match { return "foreign"; } { _ => "rooms" } } async fn issue() { redis::del(room()).await?; }"#,
            r#"fn room() -> String { format!("rooms:{}", hidden!()) } async fn issue() { redis::del(room()).await?; }"#,
            r#"async fn issue() { let key = if condition { "counter" } else { "foreign" }; redis::del(key).await?; }"#,
            r#"async fn issue() { redis::default_connection()?.eval("return redis.call('DEL', KEYS[1])").key("foreign").await?; }"#,
            r#"async fn issue() { redis::default_connection()?.eval("return redis.call('DEL', ARGV[1])").key("counter").arg("foreign").await?; }"#,
            r#"async fn issue() { redis::default_connection()?.eval("return redis.call('DEL', KEYS[2])").key("counter").await?; }"#,
            r#"async fn issue() { redis::default_connection()?.set(format!("{prefix}:rooms:{id}"), 1).await?; }"#,
            r#"async fn handle() { redis::default_connection()?.set("counter", 1).await?; }"#,
            r#"async fn issue() { redis::default_connection()?.set("foreign", 1).await?; }"#,
            r#"async fn issue() { redis::del(["counter", "foreign"]).await?; }"#,
            r#"async fn issue() { redis::del(keys).await?; }"#,
            r#"macro_rules! format { ($($t:tt)*) => { "foreign" } } async fn issue() { redis::del(format!("rooms:{id}")).await?; }"#,
            r#"use other::format; async fn issue() { redis::del(format!("rooms:{id}")).await?; }"#,
            r#"const SCRIPT: &str = "return redis.call('DEL', KEYS[1])"; async fn issue(SCRIPT: &str) { redis::default_connection()?.eval(SCRIPT).key("counter").await?; }"#,
            r#"async fn issue() { let key = "counter"; let key = "foreign"; redis::del(key).await?; }"#,
            r#"async fn issue() { redis::del(key).await?; let key = "counter"; }"#,
            r#"async fn issue() { let mut key = "counter"; key = "foreign"; redis::del(key).await?; }"#,
            r#"async fn issue() { redis::default_connection()?.set(key, 1).await?; }"#,
            r#"async fn issue() { redis::connection("other")?.set("counter", 1).await?; }"#,
            r#"async fn issue() { redis::default_connection()?.eval(script).key("counter").await?; }"#,
            r#"async fn issue() { redis::default_connection()?.command("FLUSHALL").await?; }"#,
        ] {
            assert!(!check(code).is_empty(), "{code}");
        }
    }

    #[test]
    fn private_redis_writer_parameters_require_all_direct_callers() {
        let check = |source: &str| {
            inspect(
                &syn::parse_file(source).unwrap(),
                "src/actions.rs",
                &|target, writer| {
                    target == "redis-prefix:rooms" && writer == Some("src/actions.rs#write")
                },
                &|_| false,
                &crate::orm::Models::default(),
            )
        };
        let writer = r#"async fn write(key: &str) { redis::del(key).await?; }"#;
        for caller in [
            r#"pub async fn issue() { let key = format!("rooms:{id}"); write(&key).await?; }"#,
            r#"pub async fn issue() { if condition { let key = "rooms:one"; write(key).await?; } }"#,
            r#"async fn forward(key: &str) { write(key).await?; } pub async fn issue() { forward("rooms:one").await?; }"#,
            r#"async fn forward<T>(key: &str, value: T) { write(key).await?; } pub async fn issue() { forward("rooms:one", 1).await?; }"#,
        ] {
            assert!(check(&format!("{writer} {caller}")).is_empty(), "{caller}");
        }
        for caller in [
            r#"pub async fn issue(key: &str) { write(key).await?; }"#,
            r#"pub async fn issue() { write("rooms:one").await?; write("foreign:one").await?; }"#,
            r#"pub async fn issue() { write("rooms:one").await?; let callback = write; }"#,
            r#"pub async fn issue() { write("rooms:one").await?; opaque!(write); }"#,
            "",
        ] {
            assert!(!check(&format!("{writer} {caller}")).is_empty(), "{caller}");
        }
        assert!(!check(r#"pub async fn write(key: &str) { redis::del(key).await?; } fn caller() { write("rooms:one"); }"#).is_empty());
    }

    #[test]
    fn public_writers_inside_private_modules_require_closed_callsites() {
        let check = |root: &str| {
            let files = [
                ("src/lib.rs".into(), syn::parse_file(root).unwrap()),
                (
                    "src/storage.rs".into(),
                    syn::parse_file("pub async fn write(key: &str) { redis::del(key).await?; }")
                        .unwrap(),
                ),
            ];
            let catalog = crate::redis_inputs::Catalog::build(&files, Checker::redis_resource);
            inspect_with_catalog(
                &files[1].1,
                "src/storage.rs",
                &|target, writer| {
                    target == "redis-prefix:rooms" && writer == Some("src/storage.rs#write")
                },
                &|_| false,
                &crate::orm::Models::default(),
                &catalog,
            )
        };
        assert!(
            check(r#"mod storage; pub async fn issue() { storage::write("rooms:A").await; }"#)
                .is_empty()
        );
        assert!(
            !check(r#"pub mod storage; pub async fn issue() { storage::write("rooms:A").await; }"#)
                .is_empty()
        );
        assert!(!check(r#"mod storage; pub use storage::write; pub async fn issue() { storage::write("rooms:A").await; }"#).is_empty());
        assert!(check(r#"mod storage; pub use storage::Unrelated; pub async fn issue() { storage::write("rooms:A").await; }"#).is_empty());
        assert!(!check(r#"mod storage; pub use crate::storage::{self as exported}; pub async fn issue() { storage::write("rooms:A").await; }"#).is_empty());
        assert!(
            !check(r#"mod storage; pub async fn issue(key: &str) { storage::write(key).await; }"#)
                .is_empty()
        );
    }

    #[test]
    fn redis_helpers_resolve_canonical_modules_and_forward_proven_arguments() {
        let check = |keys: &str, actions: &str, root: &str| {
            let files = [
                ("src/lib.rs".into(), syn::parse_file(root).unwrap()),
                ("src/keys.rs".into(), syn::parse_file(keys).unwrap()),
                ("src/actions.rs".into(), syn::parse_file(actions).unwrap()),
            ];
            let catalog = crate::redis_inputs::Catalog::build(&files, Checker::redis_resource);
            inspect_with_catalog(
                &files[2].1,
                "src/actions.rs",
                &|target, writer| {
                    target == "redis-prefix:rooms" && writer == Some("src/actions.rs#issue")
                },
                &|_| false,
                &crate::orm::Models::default(),
                &catalog,
            )
        };
        let helper = "pub fn namespace() -> &'static str { \"rooms\" } pub fn identity(key: String) -> String { key }";
        let writer = r#"use crate::keys; async fn issue() { let key = keys::identity(format!("{}:party:1", keys::namespace())); redis::del(key).await?; }"#;
        assert!(check(helper, writer, "mod keys; mod actions;").is_empty());
        assert!(!check(helper, writer, "mod actions;").is_empty());
        assert!(
            !check(
                helper,
                writer,
                "#[path = \"different.rs\"] mod keys; mod actions;"
            )
            .is_empty()
        );
        assert!(!check(helper, writer, "#[cfg(any())] mod keys; mod actions;").is_empty());
        let shadow = r#"use crate::keys; async fn issue() { let keys = other; redis::del(keys::namespace()).await?; }"#;
        assert!(!check(helper, shadow, "mod keys; mod actions;").is_empty());
    }

    #[test]
    fn native_model_queries_and_creation_use_the_same_writer_catalog() {
        let (models, findings) = crate::orm::Models::build(
            &[(
                "src/models.rs".into(),
                syn::parse_file(r#"#[model(table = "invoices")] struct Invoice { id: i64 }"#)
                    .unwrap(),
            )],
            |_| true,
        );
        assert!(findings.is_empty());
        let check = |code: &str| {
            inspect(
                &syn::parse_file(&format!("use crate::models::Invoice; {code}")).unwrap(),
                "src/actions.rs",
                &|resource, writer| {
                    resource == "table:invoices" && writer == Some("src/actions.rs#issue")
                },
                &|_| false,
                &models,
            )
        };
        assert!(check("async fn issue() { Invoice::query().delete().await; create!(Invoice { id: 1 }).await; }").is_empty());
        assert!(!check("async fn handle() { Invoice::query().delete().await; }").is_empty());
        assert!(
            !check("async fn issue() { Invoice::query().connection(\"other\").delete().await; }")
                .is_empty()
        );
        assert!(!check("async fn issue() { update!(invoice { id: 1 }).await; }").is_empty());
        assert!(check("async fn issue() { let mut invoice = create!(Invoice { id: 1 }).await?; update!(invoice { id: 2 }).await?; invoice.delete().await?; }").is_empty());
        assert!(check("async fn issue() { let invoice = Invoice::find_or_fail(1).await?; invoice.delete().await?; }").is_empty());
        for operation in [
            "Invoice::find_or_fail(1).await?.delete().await?",
            "Invoice::query().first().await?.update_values(v).await?",
        ] {
            assert!(check(&format!("async fn issue() {{ {operation}; }}")).is_empty());
            assert!(
                check(&format!("async fn handle() {{ ({operation}); }}"))
                    .iter()
                    .any(|finding| finding.contains("table:invoices"))
            );
        }
        assert!(
            !check(
                "async fn issue() { Invoice::find_or_fail(1).await?.tags().attach(ids).await?; }"
            )
            .is_empty()
        );
        assert!(check("async fn issue(invoice: Invoice) { invoice.delete().await?; }").is_empty());
        assert!(check("async fn issue(invoice: &Invoice) { invoice.delete().await?; }").is_empty());
        assert!(check("async fn issue() { Invoice::destroy([1, 2]).await?; }").is_empty());
        assert!(
            check(
                "async fn issue(mut invoice: Invoice) { update!(invoice { cents += 1 }).await?; }"
            )
            .is_empty()
        );
        assert!(check("async fn issue() { update!(Invoice::query().filter(condition) { cents: 1 }).await?; }").is_empty());
        assert!(!check("async fn issue() { update!(Invoice::query().connection(other) { cents: 1 }).await?; }").is_empty());
        assert!(!check("async fn handle() { Invoice::destroy([1, 2]).await?; }").is_empty());
        assert!(
            check("async fn issue(invoice: Invoice) { invoice.delete_quietly().await?; }")
                .is_empty()
        );
        for source in [
            "async fn handle(invoice: Invoice) { invoice.delete().await?; }",
            "async fn issue(invoice: Invoice) { invoice.refresh().await?.delete().await?; }",
            "async fn issue() { create!(Invoice { id: 1 }).await?.tags().attach(ids).await?; }",
            "async fn issue() { let callback = Invoice::query; }",
            "async fn issue(invoice: other::Invoice) { invoice.delete().await?; }",
            "async fn handle() { let invoice = Invoice::find_or_fail(1).await?; invoice.delete().await?; }",
            "async fn issue() { let mut invoice = Invoice::find_or_fail(1).await?; invoice = helper(); update!(invoice { id: 2 }).await?; }",
            "async fn issue() { let invoice = Invoice::find_or_fail(1).await?; invoice.tags().attach(ids).await?; }",
        ] {
            assert!(!check(source).is_empty(), "{source}");
        }
        assert!(
            check(r#"async fn issue() { create!(Invoice { id: db::table("users").delete().await? }).await; }"#)
                .iter()
                .any(|finding| finding.contains("table:users"))
        );
        assert!(!check("use crate::models::Invoice as I; fn issue() {}").is_empty());
        assert!(!check("use laravel::model::create as insert_model; fn issue() {}").is_empty());
    }

    #[test]
    fn relationship_mutations_require_the_related_or_explicit_pivot_writer() {
        let (models, findings) = crate::orm::Models::build(
            &[(
                "src/models.rs".into(),
                syn::parse_file(r#"#[model(table = "invoices")] struct Invoice { #[has_many] lines: HasMany<Line>, #[belongs_to_many(table = "invoice_tag")] tags: BelongsToMany<Tag>, #[belongs_to_many] unresolved: BelongsToMany<Tag> } #[model(table = "lines")] struct Line {} #[model(table = "tags")] struct Tag {}"#).unwrap(),
            )],
            |_| true,
        );
        assert!(findings.is_empty());
        let check = |source: &str, resource: &str| {
            inspect(
                &syn::parse_file(&format!("use crate::models::Invoice; {source}")).unwrap(),
                "src/actions.rs",
                &|target, writer| target == resource && writer == Some("src/actions.rs#issue"),
                &|_| false,
                &models,
            )
        };
        let line = "async fn issue(invoice: &Invoice) { invoice.lines().delete().await?; }";
        let pivot = "async fn issue(invoice: &Invoice) { invoice.tags().attach(1).await?; }";
        assert!(check("async fn issue(invoice: &Invoice) { update!(invoice.tags() { featured: true }).await?; }", "table:tags").is_empty());
        assert!(!check("async fn issue(invoice: &Invoice) { update!(invoice.tags() { featured: true }).await?; }", "table:invoice_tag").is_empty());
        assert!(check("async fn issue(invoice: &Invoice) { create!(invoice.lines() { cents: 1 }).await?; }", "table:lines").is_empty());
        assert!(check("async fn issue(invoice: &Invoice) { let line = create!(invoice.lines() { cents: 1 }).await?; line.delete().await?; }", "table:lines").is_empty());
        assert!(!check("async fn issue(invoice: &Invoice) { let line = create!(invoice.lines() { cents: 1 }).await?; line.delete().await?; }", "table:invoices").is_empty());
        assert!(
            !check(
                "async fn issue(invoice: &Invoice) { create!(invoice.tags() { id: 1 }).await?; }",
                "table:tags"
            )
            .is_empty()
        );
        let related_delete =
            "async fn issue(invoice: &Invoice) { invoice.tags().delete().await?; }";
        assert!(check(related_delete, "table:tags").is_empty());
        assert!(!check(related_delete, "table:invoice_tag").is_empty());
        assert!(check(line, "table:lines").is_empty());
        assert!(check(pivot, "table:invoice_tag").is_empty());
        assert!(!check(line, "table:invoices").is_empty());
        assert!(!check(pivot, "table:invoices").is_empty());
        assert!(!check(pivot, "table:tags").is_empty());
        assert!(
            !check(
                "async fn issue(invoice: &Invoice) { invoice.unresolved().sync(ids).await?; }",
                "table:invoice_tag"
            )
            .is_empty()
        );
        assert!(!check("async fn issue(invoice: &Invoice) { invoice.lines().connection(\"other\").delete().await?; }", "table:lines").is_empty());
        assert!(
            !check(
                "async fn issue<Invoice>(invoice: &Invoice) { invoice.tags().attach(1).await?; }",
                "table:invoice_tag"
            )
            .is_empty()
        );
    }

    #[test]
    fn nested_native_model_creation_requires_pivot_and_related_ownership() {
        let (models, findings) = crate::orm::Models::build(
            &[(
                "src/models.rs".into(),
                syn::parse_file(r#"#[model(table = "invoices")] struct Invoice { #[belongs_to_many(table = "invoice_tag")] tags: BelongsToMany<Tag> } #[model(table = "tags")] struct Tag {}"#).unwrap(),
            )],
            |_| true,
        );
        assert!(findings.is_empty());
        let file = syn::parse_file(r#"use crate::models::{Invoice, Tag}; async fn issue() { create!(Invoice { tags: [Tag { id: 1 }] }).await?; }"#).unwrap();
        let check = |missing: &str| {
            inspect(
                &file,
                "src/actions.rs",
                &|target, writer| target != missing && writer == Some("src/actions.rs#issue"),
                &|_| false,
                &models,
            )
        };
        assert!(check("").is_empty());
        assert!(!check("table:invoices").is_empty());
        assert!(!check("table:tags").is_empty());
        assert!(!check("table:invoice_tag").is_empty());
        let relation = syn::parse_file(r#"use crate::models::Invoice; async fn issue(invoice: &Invoice) { create!(invoice.tags() { id: 1 }).await?; }"#).unwrap();
        let check = |missing: &str| {
            inspect(
                &relation,
                "src/actions.rs",
                &|target, writer| target != missing && writer == Some("src/actions.rs#issue"),
                &|_| false,
                &models,
            )
        };
        assert!(check("").is_empty());
        assert!(!check("table:tags").is_empty());
        assert!(!check("table:invoice_tag").is_empty());
    }

    #[test]
    fn native_results_can_be_processed_after_await() {
        assert!(evaluate(r#"async fn issue() { let value = db::table("invoices").first().await?.unwrap_or_default(); use laravel::http::Request as Input; }"#).is_empty());
        assert!(
            !evaluate(r#"async fn issue() { db::table("users").delete().await?.to_string(); }"#)
                .is_empty()
        );
    }

    #[test]
    fn rejects_foreign_targets_and_undeclared_writers() {
        assert!(
            evaluate(r#"async fn issue() { db::table("users").delete().await; }"#)
                .iter()
                .any(|finding| finding.contains("table:users"))
        );
        assert!(
            evaluate(r#"async fn handle() { db::table("invoices").delete().await; }"#)
                .iter()
                .any(|finding| finding.contains("unauthorized writer"))
        );
    }

    #[test]
    fn rejects_opaque_handles_retargeting_aliases_and_nested_function_bypass() {
        for code in [
            r#"fn issue() { let query = db::table("invoices"); }"#,
            r#"use laravel::redis::set; fn issue() {}"#,
            r#"async fn issue() { db::table("invoices").update(db::values! { paid: db::table("users").delete().await? }).await; }"#,
            r#"fn issue() { let write = db::table; }"#,
            r#"fn issue() { db::table("invoices").connection("other").delete(); }"#,
            r#"fn issue() { db::table(name).delete(); }"#,
            r#"fn issue() { db::using_connection("archive", async { db::table("invoices").delete().await }); }"#,
            r#"fn issue() { db::default_connection()?.outside_transaction(); }"#,
            r#"fn issue() { let connection = db::default_connection; }"#,
            r#"use laravel::db as other; fn issue() {}"#,
            r#"extern crate laravel as other; fn issue() { other::db::table("users").delete(); }"#,
            r#"use laravel::*; fn issue() { db::table("users").delete(); }"#,
            r#"use laravel::db::add_connection; fn issue() { add_connection(config); }"#,
            r#"use laravel::cache::increment; fn issue() { increment("key", 1); }"#,
            r#"use laravel::storage::append; fn issue() { append("key", "value"); }"#,
            r#"fn issue() { fn nested() { db::table("invoices").delete(); } }"#,
            r#"fn issue() { cache::remember("key", ttl, f); }"#,
            r#"fn issue() { storage::disk("billing")?.copy_to_disk(other, "key"); }"#,
            r#"fn issue() { db::query!("DELETE FROM users").select(); }"#,
            r#"fn issue() { db::query!("DROP TABLE invoices").statement(); }"#,
            r#"fn handle() { db::transaction(async |_| {}); }"#,
        ] {
            assert!(!evaluate(code).is_empty(), "{code}");
        }
    }

    #[test]
    fn permits_direct_reads_and_unrelated_methods() {
        assert!(evaluate(r#"fn read() { db::table("invoices").count(); storage::get("file"); other.update(); }"#).is_empty());
    }
}
