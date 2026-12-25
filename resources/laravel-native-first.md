# Laravel-Native First

Default to Laravel Rust's native APIs and idioms. Introduce a custom helper, abstraction, crate or module only when Laravel Rust lacks an equivalent or cannot express an application or package invariant.

- Confirm the API against the installed `laravel-rust` version and enabled Cargo features before relying on it; never assume signatures or behavior from another release or feature set.
- Do not reimplement Laravel Rust facilities with raw SQL, manual routing, hand-rolled session or auth handling, a bespoke container or custom registries.
- Keep wrappers thin: delegate to Laravel Rust and add only application semantics.
- If a non-native path is genuinely required, state the missing native capability in the change description rather than excusing it in a code comment.
- Preserve native behavior and verify it with tests instead of rewriting valid Laravel Rust just to satisfy a diagnostic.
