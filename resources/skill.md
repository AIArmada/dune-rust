---
name: dune-development
description: Laravel Rust modular governance, ownership navigation and verification.
---

1. Read references/bootstrap.md. Use Cargo workspace metadata and exact feature locality. Run install --dry-run, install and doctor.
2. Run inventory, feature:context <workspace-relative-path>, diagnose --json and explain <id>. Follow references/remediation.md.
3. Keep native Laravel Rust models, providers, dependencies, events, routes, migrations and transactions. Public api.rs/api/ or explicit native exports; no mandatory implementation shape. Known foreign mutations and private dependencies block; unknowns require focused behavioral evidence. Explicitly selected connection candidates do not prove default logical ownership; retain distinct native analysis contexts.
4. No compatibility, legacy, backfills, leftovers or suppression. Independently review all source comments, remove unnecessary narrative comments and justify required exceptions.
5. Run consumer-owned formatting and quality tools, cargo dune sync, doctor and ci. Read references/verification.md. Report unverified gates and unknown behavior evidence.
