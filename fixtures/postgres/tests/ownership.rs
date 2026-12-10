use laravel::testing::prelude::*;

fn database_app() -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env(
            "DATABASE_URL",
            "postgres://postgres:password@127.0.0.1:5432/dune_fixture",
        )
        .with_env("REDIS_URL", "redis://127.0.0.1:6379")
        .with_env("BILLING_REDIS_NAMESPACE", "billing")
        .refresh_database()
        .create()
}

#[laravel::test(app = database_app)]
async fn owned_native_model_write_and_transaction_rollback(app: Application) {
    let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml");
    aiarmada_dune::verify_postgres(&manifest, "public")
        .await
        .unwrap();
    laravel::db::query!("CREATE SCHEMA dune_shadow")
        .statement()
        .await
        .unwrap();
    laravel::db::query!("CREATE TABLE dune_shadow.invoices (id bigint)")
        .statement()
        .await
        .unwrap();
    let duplicate = aiarmada_dune::verify_postgres(&manifest, "public")
        .await
        .unwrap_err();
    assert!(duplicate.contains("exactly one physical relation named invoices"));
    laravel::db::query!("DROP SCHEMA dune_shadow CASCADE")
        .statement()
        .await
        .unwrap();
    assert!(
        aiarmada_dune::verify_postgres(&manifest, "wrong_schema")
            .await
            .is_err()
    );
    laravel::db::query!("ALTER TABLE accounts ADD COLUMN invoice_id bigint REFERENCES invoices(id) ON DELETE CASCADE")
        .statement()
        .await
        .unwrap();
    let implicit = aiarmada_dune::verify_postgres(&manifest, "public")
        .await
        .unwrap_err();
    assert!(implicit.contains("invoices has") && implicit.contains("implicit mutation"));
    laravel::db::query!("ALTER TABLE accounts DROP COLUMN invoice_id")
        .statement()
        .await
        .unwrap();
    laravel::db::query!("CREATE FUNCTION dune_fixture_trigger() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RETURN NEW; END;'")
        .statement()
        .await
        .unwrap();
    laravel::db::query!("CREATE TRIGGER dune_fixture_trigger BEFORE UPDATE ON invoices FOR EACH ROW EXECUTE FUNCTION dune_fixture_trigger()")
        .statement()
        .await
        .unwrap();
    let implicit = aiarmada_dune::verify_postgres(&manifest, "public")
        .await
        .unwrap_err();
    assert!(implicit.contains("invoices has") && implicit.contains("implicit mutation"));
    laravel::db::query!("DROP TRIGGER dune_fixture_trigger ON invoices")
        .statement()
        .await
        .unwrap();
    laravel::db::query!("DROP FUNCTION dune_fixture_trigger()")
        .statement()
        .await
        .unwrap();
    aiarmada_dune::verify_postgres(&manifest, "public")
        .await
        .unwrap();
    let id = app::issue(500).await.unwrap();
    app.assert_database_has("invoices", json!({ "id": id, "cents": 500 }))
        .await;
    assert!(app::reject(900).await.is_err());
    app.assert_database_count("invoices", 1).await;
    let key = format!("billing:{id}");
    laravel::redis::del(&key).await.unwrap();
    assert!(app::reserve(id).await.unwrap());
    assert!(!app::reserve(id).await.unwrap());
    let value: Option<String> = laravel::redis::get(&key).await.unwrap();
    assert_eq!(value.as_deref(), Some("reserved"));
    laravel::redis::del(&key).await.unwrap();
    let related = app::issue(100).await.unwrap();
    app::link(id, related).await.unwrap();
    app.assert_database_has(
        "invoice_links",
        json!({ "invoice_id": id, "related_invoice_id": related }),
    )
    .await;
    app::unlink(id, related).await.unwrap();
    app.assert_database_empty("invoice_links").await;
    app::remove(related).await.unwrap();
    laravel::db::query!("INSERT INTO invoice_lines (invoice_id) VALUES ({id})")
        .insert()
        .await
        .unwrap();
    app.assert_database_count("invoice_lines", 1).await;
    app::clear(id).await.unwrap();
    app.assert_database_empty("invoice_lines").await;
    let linked = app::create_linked(id, 125).await.unwrap();
    app.assert_database_has("invoices", json!({ "id": linked, "cents": 125 }))
        .await;
    app.assert_database_has(
        "invoice_links",
        json!({ "invoice_id": id, "related_invoice_id": linked }),
    )
    .await;
    app::unlink(id, linked).await.unwrap();
    app::remove(linked).await.unwrap();
    app::revise(id, 750).await.unwrap();
    app::increase(id, 25).await.unwrap();
    app.assert_database_has("invoices", json!({ "id": id, "cents": 775 }))
        .await;
    app::remove(id).await.unwrap();
    app.assert_database_empty("invoices").await;
    app.assert_database_empty("accounts").await;
}

fn local_namespace_app() -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("REDIS_URL", "redis://127.0.0.1:6379")
        .with_env("BILLING_REDIS_NAMESPACE", "billing-local")
        .create()
}

fn invalid_namespace_app() -> Application {
    app::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_env("REDIS_URL", "redis://127.0.0.1:6379")
        .with_env("BILLING_REDIS_NAMESPACE", "foreign")
        .create()
}

#[laravel::test(app = local_namespace_app)]
async fn configured_redis_alternative_reserves_only_the_owned_namespace() {
    let id = 920_001;
    let key = format!("billing-local:{id}");
    let default = format!("billing:{id}");
    laravel::redis::del(&key).await.unwrap();
    laravel::redis::del(&default).await.unwrap();
    assert!(app::reserve(id).await.unwrap());
    assert!(!app::reserve(id).await.unwrap());
    let value: Option<String> = laravel::redis::get(&key).await.unwrap();
    assert_eq!(value.as_deref(), Some("reserved"));
    let value: Option<String> = laravel::redis::get(&default).await.unwrap();
    assert!(value.is_none());
    laravel::redis::del(&key).await.unwrap();
}

#[laravel::test(app = invalid_namespace_app)]
async fn configured_redis_foreign_namespace_is_rejected_before_write() {
    let id = 920_002;
    let key = format!("foreign:{id}");
    laravel::redis::del(&key).await.unwrap();
    assert!(app::reserve(id).await.is_err());
    let value: Option<String> = laravel::redis::get(&key).await.unwrap();
    assert!(value.is_none());
}
