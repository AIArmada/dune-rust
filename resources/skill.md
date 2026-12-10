---
name: dune-development
description: Adopt and develop Laravel Rust applications and packages under Dune governance; resolve architecture and ownership diagnostics and verify changes.
---

Read references/bootstrap.md, references/remediation.md and references/verification.md. Do not replace Laravel-native mechanisms or invent a second runtime. Run cargo dune rules and inventory before editing; keep a self-contained verification ledger and do not suppress diagnostics. Use the official Laravel Rust writing and upgrading skills for framework APIs.

Before remediation, run `cargo dune diagnose --json` and `cargo dune explain <diagnostic-id>`. Use rule/feature filters only to select findings, not to change analysis. Diagnose does not edit consumer source or managed files; Cargo analysis may execute trusted consumer build scripts and write build artifacts. A blocked catalog or managed configuration must be repaired before relying on Clippy. Architecture-only output is not acceptance. Scope is exclusively Laravel Rust applications, packages and workspaces; never apply this package as generic Rust architecture governance.
