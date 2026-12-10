# Verification and native route identity

Feature maps live in verify/feature-map/*.md with exactly these ordered H2 sections: Sub-features; How to get to it (user POV); Driving it with <Harness>; Gotchas. The third starts with Preconditions: followed by instructions. Run cargo dune verify:map.

The optional verify/harness.json contains schema 1 and a journeys map. Each journey declares launch, doctor, drive, evidence, cleanup (nonempty argv arrays), and nonempty artifact paths strictly under verify/evidence/<journey>/. Run cargo dune verify:run <journey> --dry-run to preview, then without --dry-run. Execute only trusted project code; Dune is not a sandbox. Cleanup runs after stage failure, and fresh nonempty evidence files must survive cleanup. Existing artifacts and symlinks are rejected, not silently removed.

For route identity, run cargo dune routes:snapshot target/routes-before.json --manifest-path <app/Cargo.toml>, repeat after conversion, and run cargo dune routes:compare target/routes-before.json target/routes-after.json --manifest-path <app/Cargo.toml>. Snapshot uses Laravel's native route:list --json -v, retains all returned metadata, and normalizes row order only. Choose the application manifest explicitly in multi-app workspaces. Evidence output paths are workspace-relative and never overwritten.

## Strict standard libtest verification

Dune uses native Cargo compilation and the standard libtest harness. cargo dune tests builds all workspace test targets and features, lists each compiled test executable, rejects ignored tests and unsupported listing formats, runs exact identities, and reconciles every successful execution and summary count. Declared Cargo test targets must produce a standard libtest artifact. Standard library, binary, integration and proc-macro test targets cannot disable tests; ordinary library doctests cannot be disabled. Conventional tests/*.rs and tests/*/main.rs files must appear as enabled Cargo integration targets, including when automatic discovery is disabled. Helper modules such as tests/common/mod.rs are not independent targets. Conditional compilation, nonconventional undiscovered files and malicious custom harnesses are not whole-program test proofs. Native rustdoc suites are discovered per package and reconciled alongside libtest tests. cargo dune ci adds managed-context doctor, rustfmt and Clippy. No arbitrary thread or shard-worker limit is imposed.

Distributed evidence commands (run at a clean Git workspace root; put evidence in an ignored target directory):

    cargo dune tests:discover target/dune/inventory.json
    cargo dune tests:shard target/dune/inventory.json 1/2 target/dune/shard-1.json
    cargo dune tests:shard target/dune/inventory.json 2/2 target/dune/shard-2.json
    cargo dune tests:reconcile target/dune/inventory.json target/dune/shard-1.json target/dune/shard-2.json

Each shard rebuilds and rediscovers the same source, lockfile, toolchain and test identities. Test identities are partitioned deterministically across shards, including individual tests within a binary. Receipts include exact standard libtest stdout and SHA-256 bindings; reconciliation independently parses the receipts, checks assignment, rejects duplicates and omissions and requires zero ignored/failed/measured tests. CI is responsible for trusted checkouts, toolchains, environment and artifact transport. A receipt is not a cryptographic signature or proof against malicious test code. Custom harnesses and benchmark runners are unsupported; arbitrary test code that impersonates the native output format remains a trust boundary.

## Performance baseline

Run cargo dune benchmark 5 --manifest-path Cargo.toml. It reports full architecture-check elapsed microseconds for the first and repeated runs, includes Cargo metadata time, verifies diagnostic stability and fails if architecture findings exist. It does not manipulate OS caches or claim a controlled cold-cache measurement. Use the same toolchain and revision for comparisons; no speculative cache is introduced.

## Console contract snapshots

Laravel 0.3's native list command renders Clap help rather than a JSON list. cargo dune commands:snapshot target/commands-before.txt --manifest-path <app/Cargo.toml> captures the uncolored native help, and commands:compare compares the full text with only trailing whitespace and line endings normalized. The comparison includes command identities and descriptions. It is intentionally not a fabricated JSON command registry.

Native rustdoc suites are indivisible execution groups. Rustdoc's internal merged/unmerged harnesses may not honor a libtest exact-name filter consistently; run the package's full doctest suite and reconcile every discovered name, aggregate counts, zero filtered/ignored/failed tests, and all group summaries. Ordinary libtest binaries remain shardable by individual test identity.

The release-readiness stable job runs fixtures/scaling/measure.py against the installed packaged CLI. It generates fresh local Cargo workspaces of 1, 16, 64 and 128 members, records five full-check timings each, requires zero findings on the clean workspace and confirms duplicate ownership fails and the restored workspace passes. This isolates source and graph scale without fetching application dependencies. OS caches are not controlled; the timings are not a cold-cache or real production workload claim.

The optional managed GitHub Actions workflow uses a consumer-approved immutable Git revision; custom CI must run the same canonical gate.

The managed services workflow verifies the live PostgreSQL major version before running the canonical gate. Use the external mode for different deployment topology.
