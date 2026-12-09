# Dune for Rust

Agent-first, deterministic architecture governance for Rust. Dune is a standalone development CLI, not an application framework, runtime, service container, ORM or macro ecosystem.

This is the initial foundation of AIArmada/dune-rust. It does not depend on PHP, Laravel, Commerce, or a specific Rust web framework. The package and CLI names are aiarmada-dune and cargo-dune.

## Install from this checkout

    cargo install --path . --force

From a consumer workspace root:

    cargo dune rules
    cargo dune inventory
    cargo dune inventory table:invoices
    cargo dune check
    cargo dune ci

Pass --manifest-path Cargo.toml to target a different workspace. Never add the CLI to application dependencies. The checker uses Cargo's resolved graph with all features and all targets represented in metadata. It fails with a nonzero exit on violations. Run cargo dune ci on each supported deployment target.

## Architecture

Use separate Cargo crates for public contracts and private implementations. Cargo's dependency resolution and Rust's privacy system enforce boundaries more reliably than import-name matching.

| Role | Production workspace dependencies |
| --- | --- |
| shared | shared |
| api | shared, api |
| feature | shared, api |
| adapter | shared, api |
| composition | shared, api, feature, adapter |
| tooling | shared, tooling |

Only a composition crate wires concrete features and adapters. Features own their business operations and persistence contracts. Keep private internals non-public. Public APIs expose owned DTOs, enums and narrow traits, not database connections or framework-specific request types. Prefer explicit injected collaborators over globals and service locators. Keep transactions in owning use cases and use native Rust/SQLx APIs at the persistence boundary. These semantic recommendations are not all enforced by this initial CLI.

Each workspace member declares its role using Cargo package metadata:

    [package.metadata.dune]
    schema = 1
    role = "feature"
    feature = "billing"
    owns = ["table:invoices", "store:billing-cache"]

An api crate declares the same feature identity without owns. Roles other than feature and api omit feature. A resource is declared once globally; inventory returns a deterministic owner. Resource names use lower-case ASCII identifiers with digits, underscores or hyphens. This is logical ownership, not a proof of physical database identity or write authorization.

## Implemented in this foundation

- Workspace metadata validation, unique feature/API roles and unique resource ownership.
- Resolved production workspace dependency direction, including build dependencies, renamed and target-specific dependency edges represented in Cargo metadata.
- Transitive development-only governance dependency detection.
- AST-based detection of allow, expect, ignore and nested cfg_attr suppressions in scanned conventional Rust source and Cargo target roots.
- Deterministic inventory JSON, diagnostic ordering, and a nonzero exit on findings.
- Native CI orchestration: rustfmt, Clippy, all-target workspace tests and library doctests, without test filters.
- Positive and adversarial unit fixtures and a native sample consumer workspace.

## Proof boundaries

This foundation does not yet prove durable write call sites, SQL semantics, transaction ownership, external crate purity, macro expansions, generated code, arbitrary module paths, public API leakage, test completeness, or physical resource identity. Cargo test success alone does not prove that every test executed. Dev edges are intentionally excluded from production graph rules. Source checks inspect conventional directories and target roots, not compiler-expanded source. Do not claim stronger guarantees until the relevant rule has positive, negative and bypass fixtures.

The self-contained implementation plan in PLAN.md is the acceptance ledger for subsequent work.

## Existing Dune alignment

The source principles are taken from the Laravel Dune architecture at commit 986be075535f267e6a9d3021c7a497bf7c66aace156fa575336bf10f1a2ef56a. Language-specific PHP rules are not copied. Native Rust tools remain canonical.
