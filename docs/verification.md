# Verification

Run cargo dune install and doctor to reconcile managed agent guidance. Architecture is the structural gate; check also runs mandatory locked workspace/all-target/all-feature Clippy with -D warnings. Consumer owns formatting, Clippy configuration, dependency versions, service profiles and CI orchestration. Run cargo fmt and any additional consumer quality tools directly.

cargo dune ci runs the check and strict native test reconciliation. tests:discover, tests:shard and tests:reconcile preserve every libtest/rustdoc identity, including mandatory listing summaries and execution receipts. Do not skip, suppress, filter away or fabricate tests. No arbitrary worker cap.

Optional feature maps under verify/feature-map require Sub-features, How to get to it (user POV), Driving it with <Harness> starting with Preconditions:, and Gotchas. verify:run executes the five literal argv stages in verify/harness.json and verifies fresh artifacts and cleanup. Use trusted disposable environments.

routes:snapshot/compare and commands:snapshot/compare inspect native Laravel Rust behavior for the selected application manifest. Exercise native application and package tests, rollback, model operations, Redis namespace isolation and production dependency graphs. Unknown architecture evidence requires relevant integration verification, not a false static safety claim.


Unknown-only diagnostics intentionally exit zero, matching PHP Dune's merged native rectification contract. This is not a behavioral acceptance receipt. Recognized opaque operations require targeted native integration proof; unrecognized terminal methods on recognized table or model receivers are reported as unknown, not interpreted as writes. CI smoke tests for the clean billing fixture must remain clean.

## Distributed test receipts

Run these commands from a trusted clean workspace with evidence in an ignored target directory:

    cargo dune tests:discover target/dune/inventory.json
    cargo dune tests:shard target/dune/inventory.json 1/2 target/dune/shard-1.json
    cargo dune tests:shard target/dune/inventory.json 2/2 target/dune/shard-2.json
    cargo dune tests:reconcile target/dune/inventory.json target/dune/shard-1.json target/dune/shard-2.json

Each shard rediscovers the same source, lockfile, toolchain and test identities. Reconciliation parses exact libtest stdout and SHA-256-bound receipts, rejects duplicates and omissions, and requires zero ignored, failed or measured tests. Rustdoc suites are indivisible execution groups; standard libtest binaries are shardable by individual test identity. CI owns trusted checkouts, toolchains, environment and artifact transport. Receipts are not signatures or proof against malicious test code impersonating native output. Custom harnesses are unsupported.
