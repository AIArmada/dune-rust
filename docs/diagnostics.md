# Classified diagnostics

All architecture, check, diagnose and explain commands use one canonical analysis. Schema 2 output contains status, completed checks, total_findings, total_violations, total_unknown, selected_findings, findings and blockers. Each finding carries deterministic ID, rule, known location, member and feature (ownership syntax positions use one-based line and column), classification, resource/domain evidence where known, remediation, preservation and verification obligations. No owner is inferred from diagnostic text.

Ownership findings include one closed `reason`. Violations use `confirmed_foreign_write`; unknowns use `unsupported_operation`, `unresolved_connection`, `unconfirmed_target`, `unresolved_resource`, `unresolved_model_table`, `undeclared_resource` or `unresolved_caller`. Unknown model evidence also carries `model_candidate` with its member package and native module identity. The candidate never confirms a table or connection. Invalid reason or candidate metadata blocks analysis instead of weakening a finding. Distinct candidates on one source position keep distinct IDs; explain resolves only the exact current record. Rust knows declared feature roots, so same-member root writes stay violations; locking SELECT and unsupported terminals stay unknowns and are never promoted to confirmed writes.

```sh
cargo dune architecture --json
cargo dune diagnose --json --rule=write-owner --feature=billing
cargo dune explain DUNE-<64-hex-digits>
```

Default check/diagnose includes doctor and the locked workspace/all-target/all-feature Clippy gate with denied warnings. Architecture-only omits those checks. Filters select output only; full totals and exit status remain. Exit 0 means no confirmed structural violations or tool blockers; status unknown identifies unresolved evidence requiring behavioral verification. Exit 1 means confirmed violation. Exit 2 means blocked analysis, invalid arguments or stale explanation identity. A stale ID can have a clean/unknown recomputed report.

Compiler diagnostics retain original codes, reported source coordinates, native compiler spans (including macro expansion evidence), and Cargo target context. Workspace-local native span paths (including expansion and child diagnostics) and target source paths are normalized to workspace-relative paths; external paths retain their original identity. Only byte-identical structured findings collapse, after native tool completeness validation. Distinct evidence and conflicting classifications have distinct IDs; IDs describe the current report and are not portable across changed analysis contexts. Registered examples provide targeted guidance; unknown codes are not fabricated. Invalid Cargo reports and abnormal subprocess exits block. Failed generated-source discovery retains the source-safety finding and blocks analysis; incomplete evidence never passes. Structural feature-map errors block, malformed content is a violation.

The commands do not modify source or consumer configuration, but Cargo may compile trusted build scripts and write build artifacts. Run only trusted code.
