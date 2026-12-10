# Security and proof boundaries

Dune is a separately installed development CLI. Production Cargo normal/build graphs must not reach Dune or declared tooling. Consumer native Laravel Rust providers and runtime behavior remain untouched.

Managed writes, declared source/exports, evidence paths and module traversal use contained paths, reject symlinks and reparse points, and refuse unmanaged edits. Known suppression directives and silent test omissions are rejected. Cargo metadata and compiler reports are checked; abnormal tools are blocked.

Logical ownership is not physical database identity. Confirmed direct foreign mutations block; unresolved calls, dynamic namespaces, implicit model targets and generated behavior require native integration evidence. Native database prefixes, connections, triggers, events and transactions are valid; do not rewrite them to manufacture proof.

Only run trusted consumer code. Cargo and verification journeys execute code; this is not a sandbox. Journey/evaluation processes remove GitHub token variables, but retain necessary runtime environment. Use disposable service credentials. CI uses immutable checkout SHA and rolling PostgreSQL 19/Redis 8 major images by design.
