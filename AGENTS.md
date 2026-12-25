# Dune Rust development

Dune is development-only modular and agent governance for Laravel Rust applications, packages and Cargo workspaces. Laravel Rust is the implementation authority. Laravel-native first: prefer native Laravel Rust features and APIs over custom alternatives unless native Laravel Rust hurts performance; follow `laravel-native-first.md` in `dune-development`. Do not add a runtime framework, compatibility modes, legacy schemas, duplicate engines, backfills or suppressions.

Use Cargo's real workspace graph. Resolve exact feature locality, public exports and logical resource ownership before modifying code. Proven foreign mutations and private dependencies block. Unknown evidence is visible and requires behavioral verification, not rewriting legitimate native code.

Run cargo fmt --all -- --check, cargo clippy --locked --workspace --all-targets --all-features -- -D warnings, cargo test --locked --all-features and cargo dune architecture against the appropriate consumer. The consumer owns CI, Cargo profiles and tool configuration. Review every source diff independently for unnecessary comments; keep only legal, generated, machine-required or necessary explanation of non-obvious invariants, justified by evidence. No blanket lint suppression.
