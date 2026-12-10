# Native durable ownership

Declare resources once. The optional writers map identifies exact top-level functions, not a feature-wide permission:

    [package.metadata.dune.features.receipts]
    owns = ["table:receipts", "store:receipts"]

    [package.metadata.dune.features.receipts.writers]
    "table:receipts" = ["src/features/receipts/actions.rs#issue"]
    "store:receipts" = ["src/features/receipts/persistence.rs#cache_receipt"]

For a feature crate, use the crate-level writers table and src/actions.rs or src/persistence.rs paths. A missing writer list authorizes no recognized writes. Writer files must exist and contain exactly one matching top-level function.

The supported check recognizes direct Laravel 0.3 db::table("literal"), cache::store("literal"), storage::disk("literal") and single-literal db::query! chains. Known mutation methods require an exact owner/writer match; unknown terminal operations, handle escapes and retargeting are rejected. Direct db::transaction requires a visible closure in a declared owning action. The SQL grammar intentionally accepts only simple single-table SELECT/INSERT/UPDATE/DELETE, bound variable/field captures, basic predicates, and limited RETURNING. It rejects comments, quoted/qualified identifiers, functions, stacked statements, CTEs, DDL and operation/terminal mismatches. Native migrations are the intended schema location; supported literal schema operations are enforced separately.

This is not full semantic Rust or PostgreSQL proof. In particular, arbitrary model-generated methods, ORM relationships and instance writes outside the explicit local-origin subset, indirect/renamed paths beyond the recognized forms, raw drivers, custom macros, builder arguments containing opaque macro tokens, physical connection identity, server-side functions, triggers and arbitrary external code require further analysis and integration proof. Do not describe the rule as a complete write firewall. Do not rewrite legitimate Laravel model semantics into lower-level SQL just to satisfy a diagnostic.

References: https://github.com/laravel/rust-framework/tree/main/docs (database.md, queries.md, models.md, cache.md, filesystem.md, migrations.md).

## Initial native ORM proof

Explicit top-level Laravel model declarations with a unique simple identifier and literal owned table are inventoried from the existing source scan. Direct model query writes and explicit create! struct expressions (including visible nested model targets) use the same writer authorization as the query builder. Named connection declarations and retargeted query chains are rejected. Explicit instance update macros and delete/increment/decrement on unique local bindings originating from direct native create! or find_or_fail use the same writer catalog. Typed model parameters with no local origin, reassigned/shadowed/mutably borrowed bindings, opaque update fields, unsupported builders and unresolved relationships fail closed in this subset. This is bounded syntax evidence, not Rust type or connection propagation proof. Do not replace legitimate model operations with raw SQL simply to satisfy a diagnostic; extend the supported native form instead.

## Native migration ownership

Dune scans conventional database/migrations/*.rs and literal directories registered by the native migrations! macro and checks native migrate functions with an explicit Transaction or Connection reference. Supported direct schema create, alter, drop, drop_if_exists, and rename operations must name literal tables owned by the package. Both rename endpoints are checked. Connection escapes and opaque migration macros are rejected. Raw migration SQL, opaque macro-generated registrations, physical schema/connection identity and arbitrary nested blueprint expressions are not proven. Explicit supported blueprint references are checked against owned targets. Direct durable import aliases in migrations and migration/schema registration macro aliases are rejected. Native schema dumps require separate physical schema proof. These limits are deliberate, not a claim that all valid Laravel migrations can already pass.

## Native Redis and stream subset

Recognized Redis writes on the default connection use one exact resource namespace: redis-key:<name> for unqualified literal names, redis-prefix:<name> for keys with a fixed top-level prefix followed by a colon. The same ownership identity covers Redis streams and publish channels conservatively. Existing store resources are only named cache/storage stores. Prefix names cannot contain colons, so distinct top-level prefixes do not overlap. A native format! expression must begin with a fixed literal prefix; arbitrary configured prefixes remain unresolved.

Native eval accepts a directly visible literal script and ordered key/arg calls. The bounded Lua parser accepts simple locals, branches, expressions and a restricted command catalog. Every recognized command key must be KEYS[n], including all DEL/EXISTS keys; the entire source must parse, every declared key must be used, and all referenced indices must exist. Write indices resolve to exact manifest writers. Unknown commands, global/KEYS assignments, indirect calls, functions, loops, arbitrary macros, scripts stored in indirect expressions, named connections and pipelines fail closed in this subset. Do not claim this is a general Lua interpreter or physical Redis connection proof. Games still requires proof for its configurable namespace and cross-function key origins; its atomic operations must not be replaced by non-atomic calls.

## PostgreSQL physical relation snapshot

Enable Dune's optional postgres Cargo feature in the development/test host. The native development/test service provider exposes `dune:postgres --schema public --manifest-path Cargo.toml`, with the schema explicitly chosen by the caller. It runs the architecture checker, then uses Laravel's active native PostgreSQL connection for read-only catalog queries. Every declared table must resolve through the active search path to one ordinary/partitioned physical relation in the expected schema; duplicate names across non-system schemas (including views and foreign tables) are rejected. Known direct default-connection and scoped-connection escape APIs are rejected by static write governance. This is a point-in-time observation, including recognized trigger and rewrite hazards, not proof of all extension behavior, later configuration changes or arbitrary dynamic connection paths. The default standalone CLI requires no PostgreSQL driver feature. The optional feature activates the official Laravel PostgreSQL driver only when explicitly selected.

Native migration blueprints are checked against explicit operation and modifier inventories. Foreign key references require an explicit table owned by the same package; inferred targets and cascading/setting actions are rejected because they can produce implicit mutations. This conservative rule is not a complete SQL constraint or trigger proof. Direct Redis DEL inventories accept literal arrays of keys and authorize every element; indirect collections fail closed. Lua locals do not escape their branch scope.

Redis inputs also support same-file, unconditionally declared literal `&str` script constants and unique immutable top-level function-local literal/fixed-prefix key bindings after their declaration. Shadowed/imported names, glob imports, local item macros, mutable bindings, indirect calls and configured namespaces remain unresolved. This is bounded source provenance, not compiler-level expansion or arbitrary cross-function analysis.

The physical relation snapshot additionally inspects each declared relation and its inheritance/partition descendants for enabled non-internal triggers, enabled rewrite rules, foreign-key actions that cascade or set values in referencing relations, and non-table descendants. These are rejected as unproven implicit mutation paths, including same-owner paths. The read-only snapshot does not prove all extension functions, defaults, policy expressions, external server identity, or later catalog/session changes. The integration fixture introduces and removes a cascading foreign key and a user-defined trigger and requires rejection followed by recovery.

Blueprint builder results must remain in direct statement chains; storing or passing a builder for later mutation is rejected. Direct formatted Redis keys also require no visible format macro shadowing/import ambiguity in the enclosing source/function; arbitrary macro expansion remains unproven.

Canonical direct native imports are required: Laravel root globs, renamed Laravel extern crates, and imports of recognized write or connection-escape operations fail closed. Known raw SQL/Redis driver packages are rejected as direct production dependencies of governed non-tooling members even when renamed or classified as pure. Laravel's own transitive driver dependencies remain native and permitted. This is an explicit dependency boundary for recognized packages, not proof against arbitrary third-party code or custom drivers.
