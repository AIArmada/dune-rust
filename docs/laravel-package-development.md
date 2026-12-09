# Laravel Rust package alignment

Research verified on 2026-12-10.

## Primary references

- Official framework: https://github.com/laravel/rust-framework
- Official application skeleton and agent skills: https://github.com/laravel/rust
- Official package guide: https://laravel.com/rust/docs/packages
- Native application directory structure: https://laravel.com/rust/docs/structure
- Console and native command testing: https://laravel.com/rust/docs/console
- Spatie Laravel Rust template: https://github.com/spatie/package-template-laravel-rust
- Spatie package tools source: https://github.com/spatie/laravel-package-tools-rust
- Spatie provider conventions: https://spatie.be/docs/laravel-package-tools-rust/v1/usage
- Spatie integration testing: https://spatie.be/docs/laravel-package-tools-rust/v1/testing

## Decisions

The official Laravel application skeleton uses Laravel Rust 0.3, Rust 1.99, edition 2024, app library name, src/app.rs, native routes/handlers/models and database/migrations. The package is a normal Cargo library with default Laravel features disabled; its public provider uses the native ServiceProvider trait and Registrar. Spatie's template and package tools use the same lifecycle, and provide a helpful fluent facade for registering multiple resources. Dune currently registers one command; using the native provider avoids adding a redundant dependency. Reconsider Spatie only if it materially simplifies a future registration requirement, not to imitate a PHP provider.

Dune targets the current 0.3 minor line and does not advertise compatibility with earlier beta releases. Read installed, version-matched docs and the framework upgrade skill on each upgrade. Do not add compatibility branches.

The primary installation is a Cargo-installed dev command. The library and provider can be used by package tests or a separate dev-only host. A consumer must never depend on Dune through a normal or build dependency or link its provider into a deployed application. Dune does not ship application routes, migrations, views, database drivers or runtime boot behavior.

## Governance profiles

The starting multi-crate catalog is not a requirement for every Laravel app. Ordinary applications retain src/app.rs, native route wiring, resource handlers, policies, model definitions, config, jobs, events, workflows and migrations. A later single-crate Laravel profile establishes explicit feature ownership and module visibility without requiring speculative repository abstractions or unnecessary wrappers. Package and monorepo profiles preserve native package provider registration and Cargo dependency boundaries.

Enforcement must use real framework model/query/schema/cache/storage/queue/workflow APIs and version-matched positive and negative fixtures. SQLx-only or generic AST heuristics cannot be advertised as Laravel ownership proof. Native framework tests verify provider commands and application behavior. Build a real production consumer without Dune and inspect the resolved normal dependency graph.

## Verification requirements

Use the template's package checks: rustfmt, no-default-features check, Clippy warnings as errors, all-target tests, doctests, rustdoc warnings as errors, cargo package and locked dependency resolution. Verify an official-layout Laravel app against the pinned framework before calling the package complete. Test provider registration using a fresh Application::configure().for_testing(...) host and native command assertions. No suppressed tests or diagnostics.
