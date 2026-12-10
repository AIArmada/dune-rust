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

## Counterpart scope and acceptance boundary

Reference: AIArmada/dune main at `986be075535f267e6a9d3021c7a497bf7c66aace156fa575336bf10f1a2ef56a` ([architecture](https://github.com/AIArmada/dune/blob/986be075535f267e6a9d3021c7a497bf7c66aace156fa575336bf10f1a2ef56a/docs/architecture.md)). The intended parity is **architectural intent, adoption experience and verifiable guarantees**, not PHP class names or command-for-command duplication.

| Original responsibility | Native Rust counterpart | Acceptance gap |
| --- | --- | --- |
| One canonical feature path and narrow public API | Native modules, privacy, Cargo dependency graph and explicit local roles | Adversarial fixtures and supported API/alias resolution |
| Resource ownership and exact authorized writers | Cargo metadata catalog, native Laravel DB/ORM/cache/storage/Redis checks | Supported native writer provenance; integration and documented proof limits |
| Agent instructions and conversion protocol | Managed AGENTS.md, skill, install/sync/doctor and native scaffold preview | Consumer CI drift check and complete adoption journey; named scaffold preview, optional agent targets and immutable-revision managed CI authored; exact-head verification pending |
| Static analysis, lint, tests and distributed evidence | Cargo, rustfmt, Clippy, AST rules, strict libtest/rustdoc receipts | Exact-head gates; no diagnostic suppression |
| Route/cache parity and production without dev tooling | Native route/command snapshots, release feature matrix and Cargo normal/build graph | Native equivalent of any additional relevant optimization gate; no fabricated PHP cache implementation |
| Laravel-native packages and monorepos | Standalone development CLI, optional native test provider, native workspace roles | Clean package/application/workspace consumer proof |

Do not port PHP-specific Platform classes, Composer scripts, PHPStan, Pest, Pint, Rector or Laravel Boost integration literally. Do not introduce a runtime, generic Rust governance platform, compiler fork, ORM replacement, or mandatory feature-per-crate architecture. A recognized supported native pattern must have equivalent positive, negative and bypass evidence; unresolved targets within that boundary must fail closed. Whole-program compiler and database-server proofs beyond the original product's guarantees are not an unconditional PR #1 requirement; document and escalate concrete supported-pattern gaps instead of either broadening scope indefinitely or claiming unsupported proof. Games is a read-only compatibility trial here; changes to the Games repository and registry publication are separate decisions.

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
- Deferred beyond initial counterpart: arbitrary compiler type/path resolution and opaque macro-expanded proof; recognized API aliases, re-exports and opaque contract items have explicit checks.
- [x] Author explicit direct external dependency/build-script classification, native framework alias, proc-macro and role checks; verified baseline e7503ec2. Transitive external code remains a documented trust boundary.
- [x] Author machine-readable rule registry and JSON check diagnostics with explicit proof limits; verified baseline e7503ec2. Native libtest inventory validation added for all registered core and PostgreSQL fixture identities; new CI pending.
- [x] Author direct contained custom paths, declared Cargo generated-source inventory and referenced AST checks, plus excluded-local-dependency checks; real build-script consumer verified baseline e7503ec2.
- [x] Add recursively nested cfg and symlink-component regressions; new CI pending.
- [x] Add concrete adversarial canonical module cfg, opaque contract item, extern alias and excluded dependency regressions; API/module additions verified at aa9c2ba; direct raw-driver additions require current CI.

## Wave 3 — durable ownership, transactions and schema

- [x] Author literal native query-builder/cache/disk ownership checks and exact writer manifest mapping; verified baseline e7503ec2.
- [x] Author bounded native model inventory, direct query and explicit create macro ownership; verified baseline e7503ec2.
- [x] Author bounded direct Redis single-key and stream ownership with raw-command/Lua fail-closed diagnostics; verified baseline e7503ec2.
- [x] Author bounded native instance mutation proof for unique, non-reassigned model locals from create! and find_or_fail, with typed-parameter/retargeting/relationship negative cases; verified baseline e7503ec2.
- [x] Author bounded literal Lua command/KEYS proof and fixed top-level Redis namespace writer mapping with bypass fixtures; core verified in CI 48395385283. Native Redis service integration passed in CI 48398559963.
- [x] Author same-file literal Lua constants and immutable direct key-local proof; CI pending.
- [x] Reject recognized raw driver dependency and durable import escapes; current CI required.
- [ ] Extend practical native instance/relationship receivers, configured Redis namespaces and cross-function key propagation. Arbitrary compiler-semantic resolution remains outside scope; unsupported recognized inputs fail closed, with no waiver for Games.
- [x] Author exact file#function writer validation, named resource target checks and recognized connection escape rejection; verification pending.
- Deployment verification boundary: arbitrary external server/connection identity is not statically proven. Supported direct connection escape forms fail closed.
- [x] Author direct transaction boundary and strict tokenized single-table SQL grammar; reject modifying CTEs, function calls, DDL and stacked statements in recognized runtime raw queries; verification pending.
- [x] Author conventional native migration schema target ownership and connection escape rejection; verified baseline e7503ec2.
- [x] Reject recognized global durable calls in native migrations as well as direct receiver escapes; verified baseline e7503ec2.
- [x] Author literal native registered migration directory discovery and direct durable import alias rejection; verified baseline e7503ec2.
- [x] Author bounded native blueprint operation/relationship checking and multi-key Redis DEL regression; new CI pending.
- Deferred beyond bounded counterpart proof: arbitrary opaque/indirect migration calls and raw DDL grammar. Recognized unsupported forms are rejected; physical identity is a deployment check.
- [x] Author native Laravel PostgreSQL integration fixture with owned model creation, transaction rollback and negative cross-feature/retargeted query checks; lockfile committed in 0ec2de4; native insert/rollback and negative checks passed on d5174aa (CI 48393138746). Real native instance update/delete and custom migration path verified in CI 48395255391.
- [x] Author native development-provider PostgreSQL physical relation snapshot, duplicate schema rejection and direct scoped connection escape checks; fixture lock and optional feature verified in CI 48398559963.
- [x] Author physical catalog checks for enabled user triggers, rewrite rules, cascading/setting foreign keys and non-table descendants, with native trigger/FK negative and recovery fixture; CI pending.
- Deployment verification boundary: later runtime retargeting, external server identity and opaque database expressions are not certified by a catalog snapshot.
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
- [x] Full-check repeated consumer timings and synthetic workspace scaling are implemented; a writer-revocation/recovery regression verifies immediate re-analysis without a cache (current CI required). Controlled OS cold-cache measurements and production incremental profiling are separate performance research.
- [x] Author independent seed-copy/context ablation harness and deterministic smoke oracle; verified baseline e7503ec2. Real agent efficacy and externally sandboxed execution remain unmeasured.
- [x] Inspect pinned AIArmada/games native source and author read-only adoption diagnostic trial in CI; verification pending.
- [x] Representative application, focused native package, workspace, generated-source, native ORM and Redis fixtures and read-only Games diagnostic trial passed at aa9c2ba. Games runtime adoption is not claimed; configured namespaces and indirect keys are concrete unsupported inputs.
- [x] Author non-publishing release readiness, minimum/stable Linux toolchain and packaged CLI installation checks; verified baseline e7503ec2.
- [x] Record bounded security review in docs/security.md.
- [ ] Verify intended supported development platforms (Linux, macOS and Windows where the native toolchain/framework supports them); investigate platform-specific failures. Registry release is a separate approval gate; publication remains disabled.

## Verified checkpoints and current integration gate

- All three exact-head workflows at e7503ec2 passed: core 48398560046, PostgreSQL 19 and Redis 48398559963, release 48398559942. This verifies the optional feature, real Redis reservation, physical duplicate/wrong-schema negatives, and dependency isolation.

- Core and release matrix: 18d98af4 (48395385283, 48395385087), including restricted Lua ownership fixtures. Native PostgreSQL baseline: 48395385268.
- Native instance update/delete and custom registered migration directory tests: 2ce4b895 (48395255391).
- Expanded core and packaged release matrix: 54313361 (48395614489, 48395614954). Native Redis service integration required enabling the native Redis feature; that correction is committed but runtime proof remains pending.
- Optional PostgreSQL provider feature: 2254dff (48397047635) passed formatting, minimal build, all-feature Clippy, 50 unit tests and 2 native provider tests. Archive correctly refused uncommitted regenerated locks. Both exact Cargo-generated locks are committed in ae84e91; the temporary generation step has been removed. Default CLI and consumer production graph checks explicitly reject driver and Dune leakage respectively. New exact-head core, service and release results are required.
- Remaining work includes the unchecked proof and adoption items above. The physical-schema check is a point-in-time catalog/search-path observation, not proof of future connection state, all triggers or arbitrary runtime aliases. No unsupported syntax is to be silently accepted to pass a fixture.

## Latest alignment corrections

- `3c27bf5`: corrected malformed PostgreSQL trigger SQL in the existing integration fixture; previous exact-head PostgreSQL workflow 48479947067 failed on a single-dollar delimiter. Negative trigger/FK assertions are unchanged.
- `167b371` / `277768c`: reject unmanaged entries and symlinks in the reserved skill tree; preserve unrelated skills. Intermediate core run 48480920304 reported a rustfmt difference, subsequently corrected.
- `058936e` / `7122d59`: mandatory doctor in consumer CI and negative drift smoke, followed by canonical full CI.
- `b1f91a7`: align installed agent bootstrap with original Dune hard-cutover protocol and native route/command preservation.
- At `08c42b0`, core 48479947030 and release 48479947016 passed; database 48479947067 failed as above. No claim of green latest-head CI until all three current workflows complete.
- `72cdd68` / `7748256`: replace hardcoded Billing scaffolds with explicit native feature names and identifier validation; added regression tests for multiple roles, traversal, keywords and invalid names. `c0a730f` documents the CLI.
- Next: inspect exact-head checks; fix any failures without weakening gates. Review managed CI/agent targets and remaining native writer/API proof against original guarantees. Close only with concrete evidence; keep external consumer changes and publication out of scope.

## Scope review and latest remediation

- All three workflows passed at `70f9617`: core 48482041129, native services 48482041234, release 48482041168. This establishes the named scaffold, doctor and original bootstrap baseline.
- `aa9c2ba`: conditional module and opaque API/extern alias regression coverage. All three passed: core 48482189095, native services 48482189097, release 48482189015.
- `51564a0`: optional agent targets and pinned managed CI with safe deselection, workflow conflict and drift checks; the intermediate format failure was corrected in `d0eb112`.
- `b986ab0`: known direct raw driver dependency and durable import escape checks, with registry-backed regression tests. `d0eb112` applies the full CI rustfmt diff.
- Native action/configuration/process boundary and live PostgreSQL version gate authored after comparing the PHP counterpart's banned-footgun/layer-direction and generated CI rules with Laravel Rust 0.3 native configuration/container docs. Exact-head verification required.
- Original Dune forbids opaque Redis eval in PHP and leaves arbitrary runtime connection identity to deployment verification. Rust permits only the bounded native Lua/KEYS subset; Games' configured namespace and cross-function string parameters are concrete unsupported inputs, not permission to rewrite atomic Lua or invent a runtime resolver. Keep this evidence in the read-only consumer review.
- Continue supported API, migration and writer provenance regressions where concrete native reproductions exist; separate arbitrary compiler/macro/runtime analysis, controlled OS cold-cache trials, downstream Games changes and publication from the initial counterpart's acceptance. Do not mark any unchecked supported capability as passed without evidence.

## Final initial-scope gate

- Named scaffold, native application/package/workspace adoption, API and module adversarial fixtures and read-only Games diagnostics: all three workflows passed at aa9c2ba. The later managed CI/agent-target and raw-driver revisions passed native services and release at d0eb112 (48482723915, 48482723910); exact-head core must also pass.
- Native configuration/action/host rule, PostgreSQL server version gate, omitted Cargo target checks and immediate writer revocation/recovery were implemented in later commits. The latest formatting errors were corrected from runner output. These changes are not verified until the final revision passes all three workflows.
- Review all current workflow results and update PR evidence without changing code just to refresh a SHA. If a supported invariant fails, fix the cause and re-run the exact revision. Do not mark ready before the gate.

The deferred research/deployment items above are explicit limits of the initial native counterpart, not unchecked tasks silently waived. They require separate concrete reproductions, downstream permissions or deployment evidence. No compatibility shims, bypasses, raw-driver migration of native ORM behavior, second runtime, compiler fork or external repository edits are introduced.

## Reinstated practical counterpart acceptance

Difficulty is not an exclusion. Common Laravel Rust native model receivers and relationship writes, configured Redis namespace ownership, cross-function key provenance, practical mutation detection, real Games read-only compatibility and supported host verification remain active. Only arbitrary whole-program compiler/macro analysis, general Lua interpretation, downstream repository edits and registry publication are outside PR #1. Keep explicit proof limits for genuinely unbounded patterns, not for missing common native patterns.

- [x] Redis finite configuration alternatives and same-file key helper/alias provenance: core and real Redis integration passed at `1478985` (48485606887, 48485606873). Every possible key owner must authorize the actual writer. Unbounded configured top-level namespaces remain an active practical proof task, not an exclusion.
- [x] Native ORM relationship mutation and typed receiver proof: explicit related/pivot resource, no parent-ownership inheritance, native integration and bypass tests. Core 48485606887 and native PostgreSQL/Redis 48485606873 passed at `1478985`; canonical reexport and callable-capture additions still require latest-head proof.
- [ ] Extend cross-module helper/parameter provenance for practical Games patterns without changing Games or introducing a runtime resolver. Canonical module helpers, finite alternatives, closed direct caller propagation, lexical binding snapshots and real writer-parameter fixture are committed; final CI required. Guarded native Result constructors, generic/private-module callsites and a bounded environment-driven configuration contract are now implemented with fixtures; exact-head verification is outstanding. Arbitrary unconstrained namespace strings remain a recognized diagnostic, not a silently accepted target.
- [ ] Re-run read-only Games diagnostics; classify every remaining supported native pattern as implemented or concrete unresolved defect.
- [ ] Reconcile exact-head core, native service, release and supported platform checks.

## Current continuation evidence

- `3883e267`: core 48483717590, native PostgreSQL/Redis 48483717499, release 48483717594 all passed before adding host gates.
- `1478985`: core 48485606887 and native PostgreSQL/Redis 48485606873 passed, including real relationship and pivot mutations and finite configured Redis namespace checks. macOS job 148943588203 passed, and every Linux release job passed. Windows 148943588177 failed on Cargo generated-output containment; equivalent ordinary/verbatim drive normalization and reparse-point rejection are implemented at `42adac4`, Clippy correction at `d1a84fb`.
- `adbe4a0` through `deddd5e`: shared canonical module scope, cross-file Redis key constructors, closed-callsite string parameter provenance, alias escape rejection, native Redis writer parameter and unauthorized alternate-key fixture.
- `0fd1baa`: canonical model reexports and callable capture rejection. Formatting and collapsible-if CI findings corrected in the following revision without suppressions.
- Exact-head CI and final pinned Games diagnostics remain mandatory. Continue unresolved common native forms; no completion or merge claim until they are closed.

## Latest practical acceptance revision

- Core `d1a84fb` (48487402176) passed. Native service `deddd5e` (48487655277) passed with the cross-function Redis writer parameter and unauthorized-key regression. Core 48488123586 and native services 48488123532 passed at `7155ab3` including canonical model reexports and model callable capture negatives.
- `3dac29a`, `1114893` and `d1b028e` implement native error-only key guards, finite environment-configured Result alternatives, generic direct callers and public functions inside private canonical modules, with export/unknown-input negatives. `eec2683` applies exact CI formatting. These additions still require successful latest-head checks.
- The Games baseline diagnostic only proved missing metadata. A disposable metadata overlay trial now reaches actual non-manifest rules without altering the original Games checkout or remote. Its exact output must be classified against the original counterpart before acceptance.
- Next: inspect exact latest core/services/release host results; fix compilation, Clippy, formatting or functional findings without suppression; classify Games overlay diagnostics; resolve concrete remaining common mutation forms; update the evidence ledger and rerun final gates. No scope reduction and no merge until verified.

## Follow-through: native configured Redis, Windows, and Games overlay

- `dd7fb3c` core 48489150928 passed. Native services 48489151034 exposed a real closed-callsite false positive: reexporting an unrelated public type invalidated all writers inside intermediate module names. `c653e24` distinguishes leaf exports from module/writer exports, corrects Windows package/target containment and normalizes strict test inventory manifests. Core 48489694687 and native services 48489694753 passed.
- `fc55844` and `5186f98` further reject traversal in normalized paths, check aliases/export paths, and add two actual Redis service tests for alternate configured namespace and invalid configuration before any write. Native services 48490325486 passed, including both additional test identities.
- The `dd7fb3c` Games overlay reaches canonical API/module rules but exposed Cargo's shared intermediate build directory. Cargo metadata exports build_directory on the supported toolchain; `608a808` uses it instead of final target_directory. No Games file or remote changed. Next overlay must reach native source/ownership diagnostics.
- `608a808` through `aeeef9b` expand native model destroy/quiet delete/update_values, distinguish related deletes from pivot mutations, require nested creation's pivot/related effects, and support explicit direct relationship create! and model/query arithmetic update! using one native mutation parser. Regression tests include unresolved retargeting, missing pivot authorization, and native PostgreSQL linked creation and atomic updates. Verify exact latest CI before marking these additions complete.
- MacOS host passed at `c653e24` (job 148957264078). Windows fix still requires a completed host job; previous `7155ab3` Windows check failed at package/workspace containment.
- Remaining active work: inspect current exact-head formatting, Clippy, tests, PostgreSQL/Redis, release and host outcomes; classify the Games overlay after Cargo build-directory correction; remediate actual checker defects; record any remaining consumer adoption changes separately, and close only on verified exact head.

## Native framework surface alignment

- At `919ea15`, core 48491293679 and real PostgreSQL/Redis 48491293726 passed, including linked relationship creation and atomic bulk model update. The earlier release matrix 48489694738 completed green on every job, including Windows 148957264482 and macOS 148957264078.
- Corrected Games overlay reached actual rules without source containment failures. Consumer adoption findings: explicit canonical APIs and private internals, ownership of framework tables, explicit model table identity and bounded Redis namespace. Real native checker false positives: storage module collision, Laravel prelude, framework table migration macros, empty schema registration.
- `77d5499` through `ec3c0b8` remediate those four checker defects; exact formatting from CI is applied in the next commit. The pinned overlay now has explicit positive/negative diagnostic assertions, not merely a nonzero exit.
- Remaining: verify native factory builder versus executed mutation distinction, final exact-head CI and pinned Games diagnostic, reconcile any genuine failures. No weakening of native write ownership or consumer modifications.

## Definition of done

All active rules have documented proof boundaries and executable fixtures, all supported consumer profiles pass exact-head CI, no ignored or silently excluded tests remain in the supported verification model, and the production dependency graph contains no governance runtime. Full acceptance is required before declaring the Rust counterpart complete.

## Upstream Laravel Rust alignment — PHP Dune PR #19

Upstream `cbd4dbda76b3c433c652d661a1d325b56e65094c0f8a470145637064302e9c2e` adds structured diagnose/explain, canonical remediation, owner-aware resolution and fail-closed analysis process reporting. Scope is specifically Laravel Rust applications, packages and their Cargo workspaces, not generic Rust. The prior verified baseline remains `6ede093`. Port the semantics using the existing Dune catalog/architecture engine and Laravel Rust Cargo/Clippy gate; preserve full CI, no auto-fixes, no compatibility or parallel implementation. Verify real consumer clean, violation, ownership, filter, explain, doctor drift, catalog and abnormal-process cases before updating the accepted upstream revision.

## Audit remediation (55c3c04)

- Chained native model lookups and instance writes: require the exact declared writer; reject opaque chained relations. Other native domain await boundaries are retained.
- Custom Cargo target module trees: follow plain out-of-line modules and nested inline declarations; fail closed on missing, ambiguous or escaping module sources.
- Strict test discovery: request standard libtest summaries and reject missing summaries, including silent custom harnesses.
- Diagnostics: preserve dependency graph feature attribution and inventoried generated paths, distinguish structural feature-map failures from content findings, retain generated source safety findings, validate Cargo JSON and accept empty artifact filename arrays.
- Exact-head CI and native consumer evidence are pending; no merge certification is implied by this ledger.

### Audit follow-through

- At `170b190`, native PostgreSQL/Redis and full release matrix passed, including the actual chained lookup/delete fixture and strict libtest listing changes. Core failed only in the multi-crate diagnostic regression: a compiler error prevented generated-source discovery. The overall blocked status is correct; the regression now asserts exit 2, retained explainable source-safety diagnostic and independently completed Clippy finding.
- Additional fixes trace direct native query lookup locals to the table, aggregate feature-map content violations without masking later structural failures, preserve exact check/diagnose findings, add Redis owner proof, pin official checkout and strip GitHub token variables from trusted journey stages. The shared syntax helper centralizes test-only predicates and raw string literal recognition without broadening accepted migration/Redis expressions. Opaque cfg_attr and arbitrary compiler expansions remain conservative.
- All fixes are scoped to Laravel Rust governance. No generic Rust rule expansion, source exclusions, compatibility shims or suppression. Rolling PostgreSQL 19/Redis 8 patch images remain deliberate service configuration; large-module refactoring is deferred rather than mixing unrelated structural churn into audit remediation. Exact-head verification must pass before merge.
