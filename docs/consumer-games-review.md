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

## Practical counterpart continuation

The read-only baseline at Dune revision `7155ab3` (CI 48488123586) passed and confirmed the pinned Games checkout has no Dune manifest. That initial diagnostic stops at the manifest; it is not proof of Games compatibility. The workflow now also copies the pinned tree with git archive and appends a candidate metadata inventory to the disposable copy only. Source files, the original checkout and the Games repository remain unchanged. The second diagnostic must reach non-manifest rules and expose actual architecture, dependency, generated-source and ownership findings. Its output is acceptance evidence, not an automatically approved adoption.

The native fixture now exercises explicit ORM related and pivot ownership, canonical model reexports, cross-file Redis constructors, closed direct writer-parameter calls, generic/internal forwarding, and finite native environment-configured namespace alternatives with explicit error branches. These are checker capabilities, not permission to change Games runtime behavior. The exact Games configuration field `RoomStorage.namespace` is an unconstrained String sourced from `ROOM_REDIS_NAMESPACE`; its default is not an upper bound. A native validated finite namespace contract can preserve the configuration feature while avoiding ownership overlap. Until that contract or an equally sound logical/physical namespace proof is present, the unbounded string must be diagnosed rather than silently authorized. Games' existing storage functions also need explicit native action/persistence writer placement under the counterpart's rule, not a waiver.

The overlay is intentionally not a conversion: dependencies are provisional classifications, ownership is a diagnostic seed, and model tables and action/persistence writer placement must be reviewed from findings. No claim of unchanged Games passing Dune, runtime integration or production certification is made.

The first metadata-overlay diagnostic completed successfully at `dd7fb3c` (core run 48489150928). It identified missing canonical APIs/private internals in both features and a real Dune defect: Games uses Cargo's configured shared intermediate build directory, while Dune incorrectly required OUT_DIR to live below the final target directory. Dune now uses Cargo's own build_directory metadata field and continues to require exact Cargo package identity, declared relative generated filenames, contained paths and symlink rejection. This follows Cargo 1.99+ native metadata (https://doc.rust-lang.org/stable/nightly-rustc/src/cargo/ops/cargo_metadata.rs.html), not a local workaround or Games edit. The next overlay must get beyond generated output discovery and expose actual native writer findings.
