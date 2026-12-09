# Security and execution boundaries

Dune is a development-only tool for trusted workspaces. Cargo metadata and build commands may resolve dependencies; generated-source discovery and tests can execute consumer build scripts, procedural macros and test code. Verification journeys and evaluation adapters execute explicitly configured programs. Do not execute these operations against untrusted repositories or untrusted manifests outside an independently isolated environment. Dune is not a sandbox, authorization server or runtime policy engine.

The resolved Cargo graph, declared trust roles, bounded source syntax, inventory and receipts are separate evidence types. None proves arbitrary macro expansion, external code behavior, runtime connection identity or arbitrary SQL. Unknown forms are rejected where explicitly recognized; no claim of a complete detection boundary is made. Keep application credentials and production endpoints out of verification fixtures. Use disposable resources and least-privilege CI credentials.

Report security findings privately to AIArmada through the repository's security reporting channel when available. Include the affected revision, rule, reproduction and proof boundary. Do not include real secrets or customer data.

Release readiness requires exact-head CI, locked install, reproducible package archive, minimum supported toolchain build, and explicit acceptance of remaining proof boundaries. Registry publishing is intentionally disabled until release approval. No automatic publication or tag creation is performed by CI.
