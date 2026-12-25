# Laravel Rust modular governance

Cargo defines real workspace membership, target roots and resolved dependency aliases. Each governed member declares development-only schema 2 metadata. Roles identify applications, reusable packages and tooling, not a directory-based dependency hierarchy. A reusable package must not reach a host application; no production graph may reach Dune or development tooling. Native dependencies, build scripts, framework types and ordinary composition are permitted.

Focused packages can own logical resources at their root. Modular members declare features under src/features and optional explicit exports. The public convention is api.rs or api/; any deliberate native Rust source file can be exported by exact feature-relative path. Rust visibility and compilation still apply. Confirmed cross-feature private references are architectural violations, not reasons to introduce wrappers. No mandatory API, action, service or DTO shape.

Ownership scopes are deployment domains: default shared workspace, or exact Cargo member directories declared under workspace.metadata.dune.domains. Same logical resource in separate domains is valid. Duplicate declarations in one domain are not. Native connections, prefixes, schema and routing are determined at runtime; tests must establish actual behavior.

Known suppression directives, unreadable/escaping source and invalid declarations cannot be silently ignored. Unknown dynamic behavior is surfaced separately. Dune is not a Rust compiler or a Laravel Rust runtime interpreter.

A workspace member must be included in each declared deployment domain of a member that reaches it through production dependencies. Dependencies are resolved using Cargo's actual aliases and package IDs, including renamed Laravel Rust dependencies. Unknown dynamic calls are reported separately.

## Laravel-native first

The canonical Laravel-native policy ships with the Dune skill in [laravel-native-first.md](../resources/laravel-native-first.md). Prefer native Laravel Rust APIs and idioms by default, confirm APIs against the installed `laravel-rust` version and enabled Cargo features, avoid reimplementing built-in Laravel Rust facilities with custom substitutes, keep wrappers thin, and explain any genuinely required non-native deviation in the change description. Native Laravel Rust behavior is valid by default.
