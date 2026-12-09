# Dune Rust — implementation and acceptance ledger

## Objective

Build an independent Rust counterpart to AIArmada/dune. The core product is a development-time, agent-first architecture governance system for Rust workspaces, focused crates, applications and monorepos. Do not build a second runtime or wrap Rust unnecessarily. No Laravel, Commerce, PHP or mandatory web-framework dependency.

## Architecture decisions

- Use Cargo metadata and the resolved dependency graph; use compiler visibility and native crate boundaries rather than filesystem imitation of PHP namespaces.
- API crates contain contracts; implementation crates own use cases; adapters handle external integrations; composition assembles dependencies.
- One owner per logical durable resource. Any future writer enforcement must bind the real target and the actual writer, reject unresolved targets in supported adapters, and document unsupported ones.
- Every enforced rule must expose a stable identifier, deterministic diagnostic, remediation, coverage record and positive/negative/bypass fixtures.
- Prefer the stable toolchain and stable APIs. Introduce compiler-internal/nightly dependencies only after a documented necessity and an explicit decision.
- Do not suppress diagnostics, create parallel implementations, add compatibility shims, or weaken an invariant to make a consumer pass.

## Wave 0 — foundation (implemented, execution verification pending)

- [x] Cargo CLI, strict package metadata schema, resolved workspace dependency direction.
- [x] Logical resource catalog, deterministic inventory, transitive development-only boundary.
- [x] Source AST suppression check and native CI command.
- [x] Core unit fixtures and sample consumer.
- [ ] Build, format, Clippy, unit tests, consumer smoke test and exact-head CI green.
- [ ] Generate and commit Cargo.lock, validate package naming and release metadata.

## Wave 1 — adoption and native agent context

- [ ] Define focused crate, workspace and application profiles; avoid forcing multi-crate layout for small libraries where the same invariant can be established with native module privacy.
- [ ] Implement install/sync --dry-run, managed-file ownership, atomic writes, drift doctor, and no destructive overwrites.
- [ ] Publish AGENTS.md and canonical dune-development skill with bootstrap/conversion, rules/remediation and verification references.
- [ ] Add scaffold previews for role crates, feature API/implementation and composition; use Cargo-native manifests.
- [ ] Consumer proof: standalone library, Axum app, CLI and mixed monorepo. No framework dependency in the checker.

## Wave 2 — architecture and API proof

- [ ] Check module privacy and re-exports, dependency alias and feature-gate bypasses, custom source paths, include!/macro-generated code policy and public API type leaks.
- [ ] Explicit dependency classification for third-party SDKs, build scripts and proc macros; distinguish direct proof from trust boundaries.
- [ ] Machine-readable rule registry, JSON diagnostics and coverage evidence. No false claims of whole-program semantic proof.
- [ ] Add tests for adversarial cfg, nested workspace/excluded crates, symlink components and external path dependencies.

## Wave 3 — durable ownership, transactions and schema

- [ ] Implement one canonical, typed persistence-boundary model for supported SQLx/PostgreSQL, cache, filesystem and stream operations.
- [ ] Define exact authorized writer identity, prove target ownership at mutation sites and prevent direct connection escapes in supported profiles.
- [ ] Prove transaction boundaries and migration-only schema changes. Validate literal parameterized SQL, modifying CTEs and side effects; do not rely on regex alone.
- [ ] Integration test duplicate physical relations, schemas, connection retargeting, transactions and cross-feature write attempts.
- [ ] Keep adapters optional; no mandatory database dependency in the CLI. Document limits for opaque code and unsupported drivers.

## Wave 4 — verification and CI integrity

- [ ] Discover test identities across supported targets, reject ignored tests and hidden selection, reconcile execution receipts and detect omissions.
- [ ] Distributed deterministic shards and SHA-256-bound evidence without arbitrary worker limits.
- [ ] Feature maps and verification journeys with safe artifact paths, explicit argv, cleanup and nonempty evidence.
- [ ] Snapshot public HTTP/CLI contracts where applicable; compare before/after during conversion.
- [ ] Verify production builds have no Dune runtime dependency and compare relevant feature configurations.

## Wave 5 — performance and adoption

- [ ] Measure cold and incremental analysis, workspace scaling and false positives; implement cache only with correct invalidation.
- [ ] Agent evaluation harness with reproducible isolated trials and objective evidence; do not claim agent improvements without measurement.
- [ ] Trial on an AIArmada Rust consumer separately after its architecture is inspected; avoid changing unrelated repositories.
- [ ] Complete docs, MIT licensing, lockfile, release workflow, supported toolchain matrix, reproducible installation and security review.

## Definition of done

All active rules have documented proof boundaries and executable fixtures, all supported consumer profiles pass exact-head CI, no ignored or silently excluded tests remain in the supported verification model, and the production dependency graph contains no governance runtime. Full acceptance is required before declaring the Rust counterpart complete.
