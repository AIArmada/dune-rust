# Dune Rust — implementation and acceptance ledger

## Objective

Build a native Laravel Rust counterpart to AIArmada/dune. The core product is a development-time, agent-first architecture governance system for Laravel Rust applications, Laravel package crates and Cargo monorepos containing Laravel Rust consumers. Do not build a second runtime or wrap Rust unnecessarily. Target official laravel-rust 0.3, not generic Rust, Axum, Laravel PHP or Commerce. Keep Dune out of the production application graph.

## Architecture decisions

- Follow the official Laravel Rust skeleton and package development guide; use Cargo metadata, native module privacy, compiler visibility and crate boundaries where justified. Do not require a crate per feature in ordinary Laravel applications.
- Prefer Laravel-native handlers, action functions, model/ORM, providers, typed config, migrations, jobs, listeners and workflows. Add feature boundaries without inventing a runtime; use API crates only in the multi-crate profile.
- One owner per logical durable resource. Any future writer enforcement must bind the real target and the actual writer, reject unresolved targets in supported adapters, and document unsupported ones.
- Every enforced rule must expose a stable identifier, deterministic diagnostic, remediation, coverage record and positive/negative/bypass fixtures.
- Prefer the stable toolchain and stable APIs. Introduce compiler-internal/nightly dependencies only after a documented necessity and an explicit decision.
- Do not suppress diagnostics, create parallel implementations, add compatibility shims, or weaken an invariant to make a consumer pass.

## Wave 0 — foundation (verified on 9495e4e)

- [x] Cargo CLI, strict package metadata schema, resolved workspace dependency direction.
- [x] Logical resource catalog, deterministic inventory, transitive development-only boundary.
- [x] Source AST suppression check and native CI command.
- [x] Core unit fixtures and initial sample consumer.
- [x] Native library crate, service provider, command and Laravel application integration fixture authored.
- [x] Verify native provider command success/failure and a real Laravel application consumer against the pinned framework. CI 48375808225.
- [x] Build, format, Clippy, unit tests, consumer smoke test and exact-head CI green. CI 48375808225.
- [x] Generate and commit Cargo.lock for the package and Laravel consumer.
- [x] Validate local Cargo package archive and metadata. CI 48375808225; registry publication remains disabled.

## Wave 1 — adoption and native agent context (verified cfc4396, CI 48379654089)

- [x] Define focused package, workspace and application catalog profiles; no mandatory crate per feature. Module-level enforcement remains Wave 2.
- [x] Author install/sync --dry-run, managed-file ownership, per-file atomic writes, drift doctor and conflict rejection; verified on 07f5de2 (CI 48377785527).
- [x] Author AGENTS.md managed block and native dune-development skill with references; verified baseline e7503ec2.
- [x] Author role-selectable metadata and native local feature scaffold previews; verified baseline e7503ec2.
- [x] Author focused Laravel provider package and local-module Laravel application within the existing multi-crate fixture; expanded consumer lock and verified baseline e7503ec2.

## Wave 2 — architecture and API proof

- [x] Author local feature module declarations, private feature internals, direct API re-export and opaque item checks; verified baseline e7503ec2.
- [x] Author direct and import-alias API signature/type checks and API-crate checks; verified baseline e7503ec2.
- [x] Harden chained/conditional import resolution, direct public API re-exports and retargeted canonical feature modules; verified baseline e7503ec2.
- [ ] Extend full compiler type/path resolution and opaque macro-expanded proof.
- [x] Author explicit direct external dependency/build-script classification, native framework alias, proc-macro and role checks; verified baseline e7503ec2. Transitive external code remains a documented trust boundary.
- [x] Author machine-readable rule registry and JSON check diagnostics with explicit proof limits; verified baseline e7503ec2. Native libtest inventory validation added for all registered core and PostgreSQL fixture identities; new CI pending.
- [x] Author direct contained custom paths, declared Cargo generated-source inventory and referenced AST checks, plus excluded-local-dependency checks; real build-script consumer verified baseline e7503ec2.
- [x] Add recursively nested cfg and symlink-component regressions; new CI pending.
- [ ] Expand adversarial nested workspace, macro/re-export and external dependency tests.

## Wave 3 — durable ownership, transactions and schema

- [x] Author literal native query-builder/cache/disk ownership checks and exact writer manifest mapping; verified baseline e7503ec2.
- [x] Author bounded native model inventory, direct query and explicit create macro ownership; verified baseline e7503ec2.
- [x] Author bounded direct Redis single-key and stream ownership with raw-command/Lua fail-closed diagnostics; verified baseline e7503ec2.
- [x] Author bounded native instance mutation proof for unique, non-reassigned model locals from create! and find_or_fail, with typed-parameter/retargeting/relationship negative cases; verified baseline e7503ec2.
- [x] Author bounded literal Lua command/KEYS proof and fixed top-level Redis namespace writer mapping with bypass fixtures; core verified in CI 48395385283. Native Redis service integration passed in CI 48398559963.
- [x] Author same-file literal Lua constants and immutable direct key-local proof; CI pending.
- [ ] Extend proof to arbitrary typed instance receivers, relationships, configured Redis namespaces and cross-function key provenance, raw driver escapes, and semantic type resolution.
- [x] Author exact file#function writer validation, named resource target checks and recognized connection escape rejection; verification pending.
- [ ] Prove arbitrary supported receiver resolution and physical connection identity.
- [x] Author direct transaction boundary and strict tokenized single-table SQL grammar; reject modifying CTEs, function calls, DDL and stacked statements in recognized runtime raw queries; verification pending.
- [x] Author conventional native migration schema target ownership and connection escape rejection; verified baseline e7503ec2.
- [x] Reject recognized global durable calls in native migrations as well as direct receiver escapes; verified baseline e7503ec2.
- [x] Author literal native registered migration directory discovery and direct durable import alias rejection; verified baseline e7503ec2.
- [x] Author bounded native blueprint operation/relationship checking and multi-key Redis DEL regression; new CI pending.
- [ ] Extend migration proof to opaque/indirect calls, raw DDL and physical database identity.
- [x] Author native Laravel PostgreSQL integration fixture with owned model creation, transaction rollback and negative cross-feature/retargeted query checks; lockfile committed in 0ec2de4; native insert/rollback and negative checks passed on d5174aa (CI 48393138746). Real native instance update/delete and custom migration path verified in CI 48395255391.
- [x] Author native development-provider PostgreSQL physical relation snapshot, duplicate schema rejection and direct scoped connection escape checks; fixture lock and optional feature verified in CI 48398559963.
- [x] Author physical catalog checks for enabled user triggers, rewrite rules, cascading/setting foreign keys and non-table descendants, with native trigger/FK negative and recovery fixture; CI pending.
- [ ] Extend physical proof to later runtime retargeting, external server identity and opaque database expressions.
- [x] Optional PostgreSQL adapter, default CLI driver-free and consumer production isolation verified at e7503ec2.

## Wave 4 — verification and CI integrity

- [x] Author Cargo artifact discovery, standard-libtest identity and ignored-test detection, exact execution reconciliation; verified baseline e7503ec2.
- [x] Author native per-package atomic doctest reconciliation (unfiltered suite, multiple native summary groups) and declared test-target artifact matching; verified baseline e7503ec2.
- [x] Author deterministic per-test sharding, revision/lock/toolchain-bound inventory and SHA-256 receipt reconciliation; verified baseline e7503ec2.
- [x] Author feature-map validation and verification journeys with safe paths, literal argv, cleanup and nonempty evidence; verified baseline e7503ec2.
- [x] Author native Laravel route:list JSON snapshot and compare; verified baseline e7503ec2.
- [x] Author native console list snapshot/compare and executable Laravel route journey success/failure cleanup smoke; verified baseline e7503ec2.
- [x] Author default/minimal/all-feature production release-build and dependency/route matrix with a real optional Laravel provider; verified baseline e7503ec2.

## Wave 5 — performance and adoption

- [x] Implement repeatable full-check performance baseline; historical full-check timing verified in CI 48390691145.
- [x] Author reproducible 1/16/64/128-member synthetic workspace scaling and duplicate ownership regression using the packaged CLI; historical scaling verified in CI 48389616266.
- [ ] Measure controlled cold-cache and real consumer incremental performance; no speculative cache.
- [x] Author independent seed-copy/context ablation harness and deterministic smoke oracle; verified baseline e7503ec2. Real agent efficacy and externally sandboxed execution remain unmeasured.
- [x] Inspect pinned AIArmada/games native source and author read-only adoption diagnostic trial in CI; verification pending.
- [ ] Complete actual consumer adoption after generated modules, Redis and native ORM scope are supported.
- [x] Author non-publishing release readiness, minimum/stable Linux toolchain and packaged CLI installation checks; verified baseline e7503ec2.
- [ ] Complete security review, broader platform proof and approved release; publication remains disabled.

## Verified checkpoints and current integration gate

- All three exact-head workflows at e7503ec2 passed: core 48398560046, PostgreSQL 19 and Redis 48398559963, release 48398559942. This verifies the optional feature, real Redis reservation, physical duplicate/wrong-schema negatives, and dependency isolation.

- Core and release matrix: 18d98af4 (48395385283, 48395385087), including restricted Lua ownership fixtures. Native PostgreSQL baseline: 48395385268.
- Native instance update/delete and custom registered migration directory tests: 2ce4b895 (48395255391).
- Expanded core and packaged release matrix: 54313361 (48395614489, 48395614954). Native Redis service integration required enabling the native Redis feature; that correction is committed but runtime proof remains pending.
- Optional PostgreSQL provider feature: 2254dff (48397047635) passed formatting, minimal build, all-feature Clippy, 50 unit tests and 2 native provider tests. Archive correctly refused uncommitted regenerated locks. Both exact Cargo-generated locks are committed in ae84e91; the temporary generation step has been removed. Default CLI and consumer production graph checks explicitly reject driver and Dune leakage respectively. New exact-head core, service and release results are required.
- Remaining work includes the unchecked proof and adoption items above. The physical-schema check is a point-in-time catalog/search-path observation, not proof of future connection state, all triggers or arbitrary runtime aliases. No unsupported syntax is to be silently accepted to pass a fixture.

## Definition of done

All active rules have documented proof boundaries and executable fixtures, all supported consumer profiles pass exact-head CI, no ignored or silently excluded tests remain in the supported verification model, and the production dependency graph contains no governance runtime. Full acceptance is required before declaring the Rust counterpart complete.
