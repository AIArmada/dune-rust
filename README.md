# Dune for Rust

Agent-first, deterministic architecture governance for Laravel Rust. Dune is a standalone development CLI, not an application framework, runtime, service container, ORM or macro ecosystem.

This is the native Laravel Rust counterpart of AIArmada/dune. It is a native Laravel Rust package with a library, a development-only service provider and a standalone Cargo command. It depends on official Laravel Rust 0.3 with default features disabled; it does not depend on Laravel PHP, Commerce, or a separate web framework. The package and CLI names are aiarmada-dune and cargo-dune.

## Install from this checkout

    cargo install --locked --path . --force

From a consumer workspace root:

    cargo dune scaffold application
    cargo dune scaffold application billing
    cargo dune install --dry-run
    cargo dune install
    cargo dune doctor
    cargo dune rules
    cargo dune coverage
    cargo dune dependencies
    cargo dune check --json
    cargo dune inventory
    cargo dune inventory table:invoices
    cargo dune check
    cargo dune ci

Pass --manifest-path Cargo.toml to target a different workspace. Never add the CLI to application dependencies. The checker uses Cargo's resolved graph with all features and all targets represented in metadata. It fails with a nonzero exit on violations. Run cargo dune ci on each supported deployment target.

## Native package integration

Use the standalone CLI for normal adoption so no Dune dependency is linked into the deployed application. For a Laravel package test host, add this crate under dev-dependencies and register its native service provider only in the test application builder:

    [dev-dependencies]
    aiarmada-dune = { git = "https://github.com/AIArmada/dune-rust" }

    Application::configure()
        .with_providers(|providers| {
            providers.add(aiarmada_dune::service_provider());
        })

The native command is dune:check. Never add this provider to production src/app.rs. A separate local development host can register it; the Cargo CLI performs the same check without booting an application. This is a single enforcement engine, not two implementations.

See docs/laravel-package-development.md for package conventions, reference research and version policy.

## Architecture

Use native Laravel Rust application conventions by default; multi-crate projects may separate public contracts and private implementations where justified. Cargo's dependency resolution and Rust's privacy system enforce boundaries more reliably than import-name matching.

| Role | Production workspace dependencies |
| --- | --- |
| shared | shared |
| api | shared, api |
| feature | shared, api |
| adapter | shared, api |
| composition | shared, api, feature, adapter |
| application | shared, api, feature, adapter, package |
| package | shared, api, package |
| tooling | shared, tooling |

Only a composition crate wires concrete features and adapters. Features own their business operations and persistence contracts. Keep private internals non-public. Public APIs expose owned DTOs, enums and narrow traits, not database connections or framework-specific request types. Prefer explicit injected collaborators over globals and service locators. Keep transactions in owning use cases and use native Laravel Rust database and ORM APIs at the persistence boundary. These semantic recommendations are not all enforced by this initial CLI.

For native single-crate Laravel applications and focused packages, use the application or package role and declare local feature ownership without adding crates:

    [package.metadata.dune]
    schema = 1
    role = "application"

    [package.metadata.dune.features.billing]
    owns = ["table:invoices"]

This records ownership; declare exact authorized writer functions as described in the durable ownership guide to authorize recognized writes. Keep existing Laravel directory and module conventions. In the multi-crate profile, each workspace member declares its role using Cargo package metadata:

    [package.metadata.dune]
    schema = 1
    role = "feature"
    feature = "billing"
    owns = ["table:invoices", "store:billing-cache"]

An api crate declares the same feature identity without owns. Roles other than feature and api omit feature. A resource is declared once globally; inventory returns a deterministic owner. Resource names use lower-case ASCII identifiers with digits, underscores or hyphens. This catalog is logical ownership; recognized write authorization is checked separately, and physical database identity requires deployment verification.

## Core capabilities

- Workspace metadata validation, unique feature/API roles and unique resource ownership.
- Resolved production workspace dependency direction, including build dependencies, renamed and target-specific dependency edges represented in Cargo metadata.
- Transitive development-only governance dependency detection.
- AST-based detection of allow, expect, ignore and nested cfg_attr suppressions in scanned conventional Rust source and Cargo target roots.
- Deterministic inventory JSON, diagnostic ordering, and a nonzero exit on findings.
- Native Laravel service provider and command; native CI orchestration: rustfmt, Clippy, all-target workspace tests and library doctests, without test filters.
- Positive and adversarial unit fixtures and a native sample consumer workspace.

## Managed adoption

Install and sync publish AGENTS.md (preserving unrelated content) and the native dune-development skill with references. Use --dry-run to preview and doctor to detect drift. The reserved dune-development skill tree rejects unowned files and symlinks while preserving unrelated skills. The full consumer CI gate includes doctor. Managed files with local edits or ambiguous markers are rejected; no silent overwrite. Each file is atomically replaced, with all conflicts checked before writing; the multi-file operation is not a filesystem transaction and concurrent editors are not supported. The scaffold command previews role metadata and optional explicitly named local feature source files as JSON; it does not rewrite Cargo manifests or application source. Application and package roles may be previewed without a feature; API and feature crate roles require a feature name. Merge declarations into existing module files rather than overwriting unrelated features. For application/package roles with declared local features, use src/lib.rs with mod features; src/features/mod.rs listing the declared modules; and src/features/<feature>/mod.rs with one visible out-of-line api module and private implementation modules. Keep Laravel-native entry points and provider wiring in their existing paths. Public API re-exports and opaque root/API item macros are rejected in this profile. This is structural enforcement, not full compiler type resolution.

## Managed CI and optional agent targets

The consumer-owned workspace-root `.dune/config.json` selects optional targets and CI ownership. For a custom workflow choose `{"ci":{"mode":"external"}}`; without a config only native AGENTS.md and the native skill are managed. To generate Dune's CI workflow, use the following shape (replace the example revision with an approved full commit SHA):

```json
{
  "agents": ["claude_code", "cursor", "copilot"],
  "ci": {
    "mode": "managed",
    "revision": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "services": true
  }
}
```

The generated workflow installs Dune from that exact Git revision and runs the canonical gate. The optional services profile provides disposable PostgreSQL 19 and Redis 8; project tests must use the supplied test endpoints and never production data. Use external CI for custom services or deployment profiles, and always run `cargo dune ci` there. `sync` reconciles selected targets and removes only unchanged, previously managed content on deselection, preserving unrelated guidelines and skills. It refuses unexpected files, edited managed files, symlinks and conflicting reserved workflow files. Commit the config, managed state and resources together; never hand-edit the generated workflow or skill.

## Durable ownership

See [native durable ownership](docs/durable-ownership.md) for the bounded literal native query and writer rules. Do not mistake these checks for whole-program write authorization.

## Verification

Use cargo dune tests for strict standard-libtest identity checks; use discovery, sharding and reconciliation commands for distributed evidence. See [verification and native route identity](docs/verification.md) for feature maps, executable journeys and route snapshots.

## Native action and host boundaries

Use native typed configuration sections and `laravel::config()` for settings. Actions receive collaborators explicitly rather than using the service locator. Native handlers and provider factories retain their framework injection and resolution APIs. OS process access belongs in a host, driver, adapter or native services module. The direct-path/import check has a bounded proof surface; it is not whole-program Rust analysis.

## Dependency and API trust boundaries

Declare direct external normal/build dependency names under package.metadata.dune.dependencies using framework (only laravel-rust), pure, adapter, macro, or build (build-only). Declare build_script = true when Cargo discovers a build script. These are explicit trust classifications, not proof of external implementation purity. API/shared crates cannot directly require the Laravel runtime. Public API checks inspect direct and imported framework/private type paths and aliases, without claiming compiler-expanded semantic resolution.

## Proof boundaries

The current literal native write and SQL subset does not prove arbitrary durable write call sites, general SQL semantics, complete transaction ownership, external crate purity, arbitrary macro expansions, unobserved generated code or feature configurations, complete public API leakage, universal test completeness, or physical resource identity. Cargo test success alone does not prove that every test executed. Dev edges are intentionally excluded from production graph rules. Unmanaged local crates on production paths, unresolved custom module paths and dynamic include! calls fail closed; registry and Git dependencies and opaque macro expansion remain external trust boundaries. Cargo metadata requires a committed current lockfile. Source checks inspect conventional directories, target roots, contained literal references, and declared Cargo-generated Rust sources; they do not inspect arbitrary compiler-expanded source. Declare generated_sources in package metadata and classify the build script explicitly. This check invokes Cargo with the consumer's build scripts; run only on trusted source. Do not claim stronger guarantees until the relevant rule has positive, negative and bypass fixtures.

The self-contained implementation plan in [PLAN.md](PLAN.md) is the acceptance ledger for subsequent work, including the original counterpart scope, verified evidence and remaining gaps.

## Existing Dune alignment

The source principles are taken from the Laravel Dune architecture at commit 986be075535f267e6a9d3021c7a497bf7c66aace156fa575336bf10f1a2ef56a. Language-specific PHP rules are not copied. Native Rust tools remain canonical.

## Verification and evaluation documentation

See [verification](docs/verification.md), [durable ownership](docs/durable-ownership.md), and [agent evaluation](docs/evaluation.md) for the native checks and their proof limits. The evaluation harness does not claim measured model improvement without real trials.

See [release readiness and installation](docs/release.md) for the minimum toolchain, archive install and production feature matrix.

The optional `postgres` Cargo feature is for a native development/test provider host only. It enables Laravel's PostgreSQL driver and the read-only `dune:postgres --schema public` command. The default CLI does not enable the driver.

## Context-aware Laravel Rust diagnostics

`cargo dune diagnose [--json] [--architecture-only] [--rule=<id>] [--feature=<name>]` and `cargo dune explain <diagnostic-id> [--architecture-only]` produce structured reports without editing consumer source or managed files for Laravel Rust applications, packages and their Cargo workspaces. The default runs the existing catalog/architecture and optional feature-map checks, managed doctor and unfiltered Cargo Clippy gate. Cargo analysis may execute trusted consumer build scripts and write build artifacts. Architecture-only deliberately excludes doctor and Clippy. See [diagnostics](docs/diagnostics.md) for the schema, ownership remediation, exit contract and proof limits. Full `cargo dune ci` is still mandatory. Dune Rust does not govern arbitrary Rust projects.
