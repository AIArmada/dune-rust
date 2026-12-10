# Laravel Rust diagnostic and remediation contract

Upstream reference: [PHP Dune PR #19](https://github.com/AIArmada/dune/pull/19), revision `cbd4dbda76b3c433c652d661a1d325b56e65094c0f8a470145637064302e9c2e`. Dune Rust ports its agent-first diagnostic intent to Laravel Rust; no PHPStan, Composer, generic Rust governance or alternate enforcement engine is introduced.

```sh
cargo dune diagnose --json
cargo dune diagnose --architecture-only --rule=write-owner --feature=billing
cargo dune explain DUNE-<64-lowercase-hex-digits>
```

All commands accept `--manifest-path Cargo.toml`. The JSON schema 1 includes status (clean, violations, blocked), scope, completed checks, filters, total and selected findings, blockers and findings. Exit 0 means requested checks are clean, 1 means findings exist regardless of filtering, 2 means blocked analysis, invalid arguments or an explanation ID is no longer present. Valid invocations emit JSON even on blocked checks; invalid arguments print usage to stderr. A missing explanation ID returns exit 2 even if the recomputed workspace is clean; the explanation field identifies this condition. Explanations recompute the entire requested scope. Rule and exact qualified package::feature or short feature filters select output only. IDs identify identical engine/rule/location/message values, not an arbitrary future edit.

Default scope: resolved Cargo catalog, existing Dune Laravel Rust architecture rules, optional feature maps, doctor, and the same workspace/all-target/all-feature locked Clippy settings as CI. Structural feature-map failures block analysis; malformed map content is a finding. Invalid catalog prevents ownership/architecture analysis; managed drift prevents reliance on Clippy. Dependency failures, malformed or incomplete Cargo JSON and abnormal process exits remain blocked, with process status and bounded stderr. Compiler diagnostics retain native identifiers and primary source lines where reported. Dune AST producers currently report file-level diagnostics; line is null when not established. No fabricated line or owner. Architecture-only excludes doctor and Clippy and cannot certify full static or CI acceptance.

Each finding contains original rule and message, engine, deterministic ID, known workspace-relative file, line, caller feature/manifest, risk, examples, canonical remediation, forbidden changes, preservation obligations and verification steps. Native compiler codes with registry entries use targeted guidance; unregistered compiler diagnostics use conservative guidance without invented examples. Known compiler locations outside the member directory retain their reported path and line. Unresolved model/Redis targets intentionally have no invented resource identities. The rule registry is the single policy source; there is no automatic fix.

For recognized durable writes, the exact target from the existing ownership producer is resolved against the canonical Cargo metadata catalog. Unknown targets or undeclared resources require proof. Foreign and outside-feature callers delegate through the owning API at an allowed entry/composition boundary; shared/core layers use permitted contracts. Same-feature callers use existing declared writers. These are remediation directions, never authorization to change ownership or public/runtime behavior.

The existing `check` and `ci` enforcement gates remain unchanged in intent. Filtering never alters them. The diagnostics run Cargo tools and therefore may compile Laravel Rust build scripts and write Cargo build artifacts; they do not edit managed files, application source or Cargo manifests. As with existing Dune checks, only run trusted consumer code. 

If Cargo fails while resolving declared generated Rust outputs, the source-safety diagnostic is retained and the architecture check is blocked. Clippy may independently complete and report a native compiler error, but the overall result remains blocked (exit 2). Filters and explanations cannot conceal that blocker. A valid Clippy error alone in a workspace without incomplete architecture prerequisites is a violation (exit 1).

Feature map content diagnostics are collected across every Markdown map; a structural/path/I/O failure takes precedence over content violations and blocks completion of the map check. Proven native ORM and Redis mutations use the canonical `write-owner` producer, which carries the exact resource identity. `model-owner` and `redis-owner` represent unresolved native forms; no resource owner is fabricated for those findings.
