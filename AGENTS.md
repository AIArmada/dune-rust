# Dune Rust

Agent-first. One canonical implementation per responsibility. Cargo and Rust remain native.

Read README.md and PLAN.md before changing code. Never add governance as a production dependency or bypass a diagnostic. Keep ownership explicit; use public API crates, private feature implementation, and a composition root. No compatibility aliases, legacy paths, backfills, parallel implementations, or suppressions.

For a rule change, add a passing fixture, a failing fixture, and an attempted bypass fixture. State the proof boundary. Do not convert a documentation recommendation into a claim of enforcement.

Run cargo fmt --all, cargo clippy --workspace --all-targets --all-features -- -D warnings, cargo test --workspace --all-features, and the consumer smoke check. Review PLAN.md and update verified evidence before declaring completion.
