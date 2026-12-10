# Dune Rust

Agent-first. One canonical implementation per responsibility. Laravel Rust remains the runtime; Cargo and Rust remain native. Read version-matched Laravel Rust docs and the official writing-laravel-rust-apps and upgrading-laravel-rust skills before modifying framework-facing code.

Read README.md and PLAN.md before changing code. Never add governance as a production dependency or bypass a diagnostic. Keep ownership explicit; use Laravel-native handlers, actions, models, migrations and composition; use crate boundaries where the multi-crate profile requires them. No compatibility aliases, legacy paths, backfills, parallel implementations, or suppressions.

For a rule change, add a passing fixture, a failing fixture, and an attempted bypass fixture. State the proof boundary. Do not convert a documentation recommendation into a claim of enforcement.

Run cargo fmt --all, cargo clippy --workspace --all-targets --all-features -- -D warnings, cargo test --workspace --all-features, and the consumer smoke check. Review PLAN.md and update verified evidence before declaring completion.
Dune Rust governs Laravel Rust applications, packages and their Cargo workspaces only. It is not a generic Rust governance framework. For a violation, run `cargo dune diagnose --json`, optionally filter the output by rule or feature, and run `cargo dune explain <diagnostic-id>` before editing. Resolve the actual Laravel Rust resource and declared writer; never invent ownership or bypass the canonical API. The architecture-only diagnostic is not acceptance. Full `cargo dune ci` remains mandatory.
