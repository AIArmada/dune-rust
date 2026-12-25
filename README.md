# Dune Rust

Development-only agent navigation, modular architecture and verification for **Laravel Rust**. Dune is not a runtime framework and does not govern arbitrary Rust architecture. Laravel Rust owns implementation, connection selection, models, providers, routes, events and transactions. Laravel-native first: use native Laravel Rust features and APIs unless they hurt performance; see the [Laravel-native first policy](resources/laravel-native-first.md).

## Install

```sh
cargo install --locked --git https://github.com/AIArmada/dune-rust --rev <reviewed-commit> aiarmada-dune
cargo dune install --dry-run
cargo dune install
cargo dune doctor
```

Dune manages only its agent guidance. It never installs a runtime provider, edits Cargo manifests, configures CI or replaces consumer formatting/lint configuration.

## Canonical metadata

Add development metadata to each governed Cargo workspace member.

```toml
[package.metadata.dune]
schema = 2
role = "application"

[package.metadata.dune.features.billing]
owns = ["table:invoices"]
exports = ["models.rs"]
```

A focused package uses `role = "package"` and an optional root `owns` list instead. A modular package uses the same features map as an application. `role = "tooling"` identifies development tools. Native Cargo membership and local dependency edges are authoritative. A normal repository defaults to one logical resource scope; independent deployments can declare exact member directories in `[workspace.metadata.dune.domains]`.

Features live in `src/features/<name>`. `api.rs` or `api/` is public by convention; exact feature-relative exported Rust files allow deliberate native model, event or service surfaces. Normal Rust visibility still applies. No mandatory API file for a private feature, DTO, action, persistence layer or paired crate.

## Commands

```sh
cargo dune inventory
cargo dune inventory table:invoices
cargo dune feature:context src/features/billing
cargo dune dependencies
cargo dune architecture
cargo dune diagnose --json --rule=write-owner
cargo dune explain DUNE-<id>
cargo dune check
cargo dune ci
```

Architecture blocks confirmed structural violations and incomplete tools. Dynamic/undeclared resources, escaped or custom SQL/model evidence, and explicitly selected connection candidates are reported separately as unknown with one closed reason and any model candidate; it does not require rewriting native code or imply safety. The full check additionally verifies managed agent files and locked, workspace-wide Clippy with denied warnings. CI also reconciles all native libtest and rustdoc identities; consumer workflows control execution and service allocation.

See [architecture](docs/architecture.md), [ownership](docs/durable-ownership.md), [diagnostics](docs/diagnostics.md), [verification](docs/verification.md), [package development](docs/laravel-package-development.md) and [security](docs/security.md). The [rectification contract](docs/laravel-native-rectification.md) explains the upstream alignment.
