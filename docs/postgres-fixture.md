# Native Laravel Rust integration

fixtures/postgres is an actual Laravel Rust consumer, not a static simulator. Tests exercise native creation, query lookup/update, chained deletion, related creation, pivot attachment/detachment, atomic bulk update, transaction rollback and configured Redis namespace isolation. PostgreSQL 19 and Redis 8 run in disposable CI services. Diagnostic regressions establish known foreign writes, visible unknown targets, preserved native behavior, filters, explanation IDs, malformed Cargo output and feature-map blockers.
