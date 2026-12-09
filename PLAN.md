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
- [x] Author AGENTS.md managed block and native dune-development skill with references; exact-head verification pending.
- [x] Author role-selectable metadata and native local feature scaffold previews; exact-head verification pending.
- [x] Author focused Laravel provider package and local-module Laravel application within the existing multi-crate fixture; expanded consumer lock and exact-head CI pending.

## Wave 2 — architecture and API proof

- [x] Author local feature module declarations, private feature internals, direct API re-export and opaque item checks; exact-head CI pending.
- [x] Author direct and import-alias API signature/type checks and API-crate checks; CI pending.
- [x] Harden chained/conditional import resolution, direct public API re-exports and retargeted canonical feature modules; CI pending.
- [ ] Extend full compiler type/path resolution and opaque macro-expanded proof.
- [x] Author explicit direct external dependency/build-script classification, native framework alias, proc-macro and role checks; CI pending. Transitive external code remains a documented trust boundary.
- [x] Author machine-readable rule registry and JSON check diagnostics with explicit proof limits; exact-head verification pending. Fixture evidence mapping remains open.
- [x] Author direct contained custom paths, declared Cargo generated-source inventory and referenced AST checks, plus excluded-local-dependency checks; real build-script consumer CI pending.
- [ ] Expand adversarial cfg, nested workspace, macro/re-export, symlink component and external dependency tests.

## Wave 3 — durable ownership, transactions and schema

- [x] Author literal native query-builder/cache/disk ownership checks and exact writer manifest mapping; exact-head CI pending.
- [x] Author bounded native model inventory, direct query and explicit create macro ownership; CI pending.
- [x] Author bounded direct Redis single-key and stream ownership with raw-command/Lua fail-closed diagnostics; CI pending.
- [x] Author bounded native instance mutation proof for unique, non-reassigned model locals from create! and find_or_fail, with typed-parameter/retargeting/relationship negative cases; CI pending.
- [x] Author bounded literal Lua command/KEYS proof and fixed top-level Redis namespace writer mapping with bypass fixtures; core verified in CI 48395385283. Native Redis service integration authored; final runtime result pending.
- [ ] Extend proof to arbitrary typed instance receivers, relationships, configured Redis namespaces and indirect script/key expressions, raw driver escapes, and semantic type resolution.
- [x] Author exact file#function writer validation, named resource target checks and recognized connection escape rejection; verification pending.
- [ ] Prove arbitrary supported receiver resolution and physical connection identity.
- [x] Author direct transaction boundary and strict tokenized single-table SQL grammar; reject modifying CTEs, function calls, DDL and stacked statements in recognized runtime raw queries; verification pending.
- [x] Author conventional native migration schema target ownership and connection escape rejection; CI pending.
- [x] Reject recognized global durable calls in native migrations as well as direct receiver escapes; CI pending.
- [x] Author literal native registered migration directory discovery and direct durable import alias rejection; CI pending.
- [ ] Extend migration proof to opaque/indirect calls, blueprint relationships, raw DDL and physical database identity.
- [x] Author native Laravel PostgreSQL integration fixture with owned model creation, transaction rollback and negative cross-feature/retargeted query checks; lockfile committed in 0ec2de4; native insert/rollback and negative checks passed on d5174aa (CI 48393138746). Real native instance update/delete and custom migration path verified in CI 48395255391.
- [x] Author native development-provider PostgreSQL physical relation snapshot, duplicate schema rejection and direct scoped connection escape checks; fixture lock committed from 48396513982; integration verification pending.
- [ ] Extend physical proof to later runtime retargeting, triggers and external server identity.
- [ ] Keep adapters optional; no mandatory database dependency in the CLI. Document limits for opaque code and unsupported drivers.

## Wave 4 — verification and CI integrity

- [x] Author Cargo artifact discovery, standard-libtest identity and ignored-test detection, exact execution reconciliation; CI pending.
- [x] Author native per-package atomic doctest reconciliation (unfiltered suite, multiple native summary groups) and declared test-target artifact matching; CI pending.
- [x] Author deterministic per-test sharding, revision/lock/toolchain-bound inventory and SHA-256 receipt reconciliation; CI pending.
- [x] Author feature-map validation and verification journeys with safe paths, literal argv, cleanup and nonempty evidence; CI pending.
- [x] Author native Laravel route:list JSON snapshot and compare; CI pending.
- [x] Author native console list snapshot/compare and executable Laravel route journey success/failure cleanup smoke; CI pending.
- [x] Author default/minimal/all-feature production release-build and dependency/route matrix with a real optional Laravel provider; exact-head CI pending.

## Wave 5 — performance and adoption

- [x] Implement repeatable full-check performance baseline; historical full-check timing verified in CI 48390691145.
- [x] Author reproducible 1/16/64/128-member synthetic workspace scaling and duplicate ownership regression using the packaged CLI; historical scaling verified in CI 48389616266.
- [ ] Measure controlled cold-cache and real consumer incremental performance; no speculative cache.
- [x] Author independent seed-copy/context ablation harness and deterministic smoke oracle; CI pending. Real agent efficacy and externally sandboxed execution remain unmeasured.
- [x] Inspect pinned AIArmada/games native source and author read-only adoption diagnostic trial in CI; verification pending.
- [ ] Complete actual consumer adoption after generated modules, Redis and native ORM scope are supported.
- [x] Author non-publishing release readiness, minimum/stable Linux toolchain and packaged CLI installation checks; exact-head CI pending.
- [ ] Complete security review, broader platform proof and approved release; publication remains disabled.

## Verified checkpoints and current integration gate

- Core and release matrix: 18d98af4 (48395385283, 48395385087), including restricted Lua ownership fixtures. Native PostgreSQL baseline: 48395385268.
- Native instance update/delete and custom registered migration directory tests: 2ce4b895 (48395255391).
- Expanded core and packaged release matrix: 54313361 (48395614489, 48395614954). Native Redis service integration required enabling the native Redis feature; that correction is committed but runtime proof remains pending.
- Optional PostgreSQL provider feature: 2254dff (48397047635) passed formatting, minimal build, all-feature Clippy, 50 unit tests and 2 native provider tests. Archive correctly refused uncommitted regenerated locks. Both exact Cargo-generated locks are committed in ae84e91; the temporary generation step has been removed. Default CLI and consumer production graph checks explicitly reject driver and Dune leakage respectively. New exact-head core, service and release results are required.
- Remaining work includes the unchecked proof and adoption items above. The physical-schema check is a point-in-time catalog/search-path observation, not proof of future connection state, all triggers or arbitrary runtime aliases. No unsupported syntax is to be silently accepted to pass a fixture.

## Definition of done

All active rules have documented proof boundaries and executable fixtures, all supported consumer profiles pass exact-head CI, no ignored or silently excluded tests remain in the supported verification model, and the production dependency graph contains no governance runtime. Full acceptance is required before declaring the Rust counterpart complete.
