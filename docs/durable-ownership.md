# Logical resource ownership

Declare resources such as table:invoices, store:reports, redis-key:status or redis-prefix:billing under the responsible feature or focused package. Scope is logical deployment ownership, not physical table identity. Only intentional exclusive store claims are appropriate.

Direct literal native DB mutations, bounded literal SQL and direct native model/Redis/store evidence can establish a foreign write when the target and owning domain are known. The same feature may use any idiomatic Laravel Rust implementation. There is no list of approved methods or writer files. No mandatory literal model table declaration, query syntax, transaction location, connection identity, cache configuration or migration shape.

Explicitly selected native connections, explicit query-macro receivers and direct writes inside the inline async block of a recognized using_connection future do not establish default-domain ownership. Known candidate tables remain visible as unknown without inventing a physical connection or owner. Direct default logical writes outside that scope retain the foreign-write gate. Explicit connection table builders and bounded literal raw SQL retain candidate table evidence. Evaluation of arguments before the scoped future, separately declared functions, methods, modules, deferred closures and separately constructed futures do not inherit the selected connection scope. Immediately awaited inline futures retain their execution context. Recognized inline scopes report their actual nested evidence; an opaque future remains an unknown. Arbitrary connection variables, model retargeting and cross-function runtime context are not interpreted.

Unknown targets, indirect calls, dynamic namespaces, SQL fragments, relationships, callbacks and compiler-generated behavior require focused behavioral evidence. An unknown is not a violation or a verified pass. Preserve native ORM and transaction behavior. Test the actual connection, tenant authorization, concurrency, model relationships and rollback. Dune's absence of a finding is not runtime proof.

Confirmed private dependencies and foreign writes must be resolved through the actual owning public API, without duplicating the implementation or changing resource ownership merely to silence a diagnostic.

Direct native connection schema mutation in runtime source belongs at the native migration boundary. Migration contents and runtime connection selection remain native Laravel Rust responsibilities.
