# Bootstrap and conversion

Dune is development-only architecture governance, not a runtime. Installing the Cargo CLI alone does not adopt a repository.

1. Read the version-matched official Laravel Rust documentation and skills. Classify the repository as a native application, focused/modular package, or Cargo workspace; use the single-crate feature profile unless crate boundaries are independently justified. Record a clean Git baseline and inventory existing features, routes, console commands, models, jobs, workflows, and resources.
2. For an existing Laravel application, capture native route and command snapshots before modifying runtime code (see verification.md). Select the correct application manifest in a workspace.
3. Run `cargo dune scaffold <role>` to preview metadata and source structure, then `cargo dune install --dry-run` and `cargo dune install`. Read the published skill and all references, and inspect `cargo dune rules`, `cargo dune coverage`, `cargo dune inventory`, and `cargo dune doctor`. Preserve existing unrelated agent instructions.
4. Apply the reviewed metadata and native module layout, wire existing Laravel providers normally, and declare each durable resource once with exact authorized writers. Preserve native src/app.rs, handlers, models, migrations, configuration and public behavior. Remove superseded implementations rather than adding compatibility paths. Resolve diagnostics at their cause; do not rewrite native APIs merely to satisfy a checker.
5. Run native rustfmt and fix Clippy findings, then `cargo dune sync`, `cargo dune doctor`, `cargo dune check`, and `cargo dune ci`. Complete applicable snapshot comparisons, feature maps, executable journeys, and production dependency isolation (see verification.md). A successful install, check, or ordinary cargo test is not complete adoption.
6. Commit managed resources and exact-revision evidence. On dependency updates, read the new bundled guidance, preview and execute sync, review scaffold changes, then repeat the full gate.

Install the standalone CLI once for the workspace; never put Dune in normal or build dependencies. Native test-host integration may use the dev-only provider. The reserved dune-development skill directory must contain only Dune-managed files; unrelated skills belong in separate directories. Do not hand-edit managed files or state. Report a native pattern that cannot be proven with a concrete reproduction, not a suppression.

## Managed CI and optional agent targets

The consumer-owned workspace-root `.dune/config.json` selects optional targets and CI ownership. For a custom workflow choose `{"ci":{"mode":"external"}}`; without a config only native AGENTS.md and the native skill are managed. To generate Dune's CI workflow, use the following shape (replace the example revision with an approved full commit SHA):

```json
{
  "agents": ["claude_code", "cursor", "copilot"],
  "ci": {
    "mode": "managed",
    "revision": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    "services": true
  }
}
```

The generated workflow installs Dune from that exact Git revision and runs the canonical gate. The optional services profile provides disposable PostgreSQL 19 and Redis 8; project tests must use the supplied test endpoints and never production data. Use external CI for custom services or deployment profiles, and always run `cargo dune ci` there. `sync` reconciles selected targets and removes only unchanged, previously managed content on deselection, preserving unrelated guidelines and skills. It refuses unexpected files, edited managed files, symlinks and conflicting reserved workflow files. Commit the config, managed state and resources together; never hand-edit the generated workflow or skill.

When diagnostics occur, use cargo dune diagnose and explain to identify the existing Laravel Rust owner, public contract and required verification. Fix catalog and managed drift blockers before trusting Clippy. Do not substitute an architecture-only or filtered report for full acceptance.
