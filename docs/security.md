# Security and execution boundaries

Dune is a development-only tool for trusted workspaces. Cargo metadata and build commands may resolve dependencies; generated-source discovery and tests can execute consumer build scripts, procedural macros and test code. Verification journeys and evaluation adapters execute explicitly configured programs. Do not execute these operations against untrusted repositories or untrusted manifests outside an independently isolated environment. Dune is not a sandbox, authorization server or runtime policy engine.

The resolved Cargo graph, declared trust roles, bounded source syntax, inventory and receipts are separate evidence types. None proves arbitrary macro expansion, external code behavior, runtime connection identity or arbitrary SQL. Unknown forms are rejected where explicitly recognized; no claim of a complete detection boundary is made. Keep application credentials and production endpoints out of verification fixtures. Use disposable resources and least-privilege CI credentials.

Report security findings privately to AIArmada through the repository's security reporting channel when available. Include the affected revision, rule, reproduction and proof boundary. Do not include real secrets or customer data.

Release readiness requires exact-head CI, locked install, reproducible package archive, minimum supported toolchain build, and explicit acceptance of remaining proof boundaries. Registry publishing is intentionally disabled until release approval. No automatic publication or tag creation is performed by CI.

## Counterpart acceptance review

- Dependency isolation: normal and build edges, transitive governance dependencies, unmanaged local crates and recognized direct raw durable drivers are checked. External registry/Git code and proc-macro expansion remain trusted inputs.
- Source and managed paths: source reference containment, symlink rejection, reserved skill ownership, exact file drift, explicit agent targets and immutable CI revision are checked. The local filesystem and managed state must be trusted; concurrent editors and multi-file crash atomicity are not promised.
- Ownership: supported query, ORM, migration, Redis and Lua forms require exact declared ownership. Unknown recognized mutation targets fail closed. The PostgreSQL check observes the active catalog and known implicit mutation hazards; deployment must independently verify connection/server identity, permissions and subsequent schema/configuration changes.
- Test integrity: standard enabled targets, conventional integration-file inclusion, ignored identities, exact execution counts, revision/lock/toolchain-bound inventories and receipt digests are checked. Receipts are evidence, not signatures; use trusted runners and artifacts. Do not claim arbitrary cfg coverage or protection against malicious test code.
- Adoption and release: use the native CLI outside production, use disposable test services, pin an approved revision, review generated configuration and run the canonical CI gate on each supported platform. Publishing, external downstream changes and acceptance of unproven deployment topology require separate approval.

This is a bounded implementation review, not an independent penetration test or universal soundness certification. Concrete supported-pattern bypasses remain defects; report them with reproductions rather than suppressing diagnostics.

Journey execution removes GitHub token variables (`GITHUB_TOKEN`, `GH_TOKEN`) like the evaluation harness, but otherwise retains the native Laravel Rust test environment. This is credential hygiene, not sandboxing; never run untrusted consumer code or supply production credentials. CI checkout is pinned to an immutable official revision. PostgreSQL 19 and Redis 8 image tags deliberately track patches within the required major series; deployments requiring immutable image digests should own an externally managed CI profile.
