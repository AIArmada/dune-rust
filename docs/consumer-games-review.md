# Read-only consumer review: AIArmada/games

Pinned source revision: 1f5d2b31c2fb4741358bf2971c4c6818d5bf197b. No changes were made to the consumer.

The Cargo manifest targets Laravel Rust 0.3 with PostgreSQL, Redis, SQS and Reverb. It uses native src/app.rs, routes, handlers, models and an existing src/features layout. The single-crate application profile is the appropriate adoption target; no per-feature crate split is required.

Observed adoption gaps:
- Cargo metadata currently has no Dune role/resource catalog. The existing features/catalog and features/rooms public surfaces must be mapped to explicit APIs without changing gameplay or route identities.
- build.rs discovers cartridges and generates party.rs and cartridge_rules.rs, with deliberate #[path] declarations and include! references. A blanket generated-source prohibition is too restrictive; support a precise Cargo build-output inventory and contained source references rather than allowing opaque code.
- rooms/storage.rs and rooms/stream.rs use native Redis default_connection().eval with literal Lua and dynamically constructed namespace-bound keys. This is an important unsupported ownership case. Do not replace atomic Lua with non-atomic read/write sequences or claim the current checker proves it.
- src/models/user.rs uses native model/factory/create macros. ORM support must preserve the framework's model hooks and typed fields.
- The existing native Laravel, game and product agent skills should remain intact when Dune publishes its managed block.

This is a source-level consumer review only. A pinned runtime/checker trial and full adoption remain open; no game tests or production build were executed as part of this review.

Generated-source support is being added using the explicit generated_sources metadata field and actual Cargo build-script-executed output directories. Direct literal module/include paths inside the package are recursively scanned with the same rules. Generated Rust may reference an absolute source path only when contained in that package. Dynamic include expressions, nested/conditional path attributes, and ambiguous build outputs fail closed. The fixture uses a real build script and generated absolute module reference. This does not itself establish full Games adoption.
