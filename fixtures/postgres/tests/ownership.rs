use laravel::model::model;
use laravel::testing::prelude::*;

#[model(table = "dune_selected_connection_probe", connection = "alternate")]
struct AlternateProbe {
    id: i64,
    cents: i64,
}

async fn sql_terminals(id: i64, cents: i64) {
    let rows = laravel::db::query!("SELECT id FROM invoices WHERE id = {id}")
        .select()
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert!(
        laravel::db::query!("SELECT id FROM invoices WHERE id = {id}")
            .select_one()
            .await
            .unwrap()
            .is_some()
    );
    let scalar: Option<i64> = laravel::db::query!("SELECT cents FROM invoices WHERE id = {id}")
        .scalar()
        .await
        .unwrap();
    assert_eq!(scalar, Some(cents));
    let sets = laravel::db::query!("SELECT id FROM invoices WHERE id = {id}")
        .select_result_sets()
        .await
        .unwrap();
    assert!(!sets.is_empty());
    let rows =
        laravel::db::query!("UPDATE invoices SET cents = {cents} WHERE id = {id} RETURNING id")
            .select()
            .await
            .unwrap();
    assert_eq!(rows.len(), 1);
    laravel::db::query!("SELECT id FROM invoices")
        .unprepared()
        .await
        .unwrap();
    laravel::db::query!("SELECT id FROM invoices WHERE id = {id}")
        .statement()
        .await
        .unwrap();
}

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
    sql_terminals(id, 775).await;
    app::remove(id).await.unwrap();
    app.assert_database_empty("invoices").await;
    let deleted = app::issue(88).await.unwrap();
    let rows = laravel::db::query!("DELETE FROM invoices WHERE id = {deleted} RETURNING id")
        .select()
        .await
        .unwrap();
    assert_eq!(rows.len(), 1);
    app.assert_database_empty("invoices").await;
    app.assert_database_empty("accounts").await;

    let default = laravel::db::default_connection().unwrap();
    let name = default.name().to_owned();
    laravel::db::manager().add_connection("alternate", default.configuration().clone());
    let alternate = laravel::db::connection("alternate").unwrap();
    alternate
        .schema()
        .create("dune_selected_connection_probe", |table| {
            table.id();
            table.big_integer("cents");
        })
        .await
        .unwrap();
    let probe = laravel::db::query!(
        alternate,
        "INSERT INTO dune_selected_connection_probe (cents) VALUES (321) RETURNING id"
    )
    .insert_returning_id()
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        AlternateProbe::find(probe)
            .await
            .unwrap()
            .map(|probe| probe.cents),
        Some(321)
    );
    laravel::db::query!(
        alternate,
        "DELETE FROM dune_selected_connection_probe WHERE id = {probe}"
    )
    .delete()
    .await
    .unwrap();
    let rejected: laravel::Result<()> = alternate
        .transaction(async |tx| {
            laravel::db::query!(
                tx,
                "INSERT INTO dune_selected_connection_probe (cents) VALUES (77)"
            )
            .insert()
            .await
            .unwrap();
            assert_eq!(
                laravel::db::using_connection("alternate", async {
                    assert_eq!(laravel::db::default_connection()?.name(), "alternate");
                    laravel::db::table("dune_selected_connection_probe")
                        .count()
                        .await
                })
                .await
                .unwrap(),
                1
            );
            Err(laravel::abort(409))
        })
        .await;
    assert!(rejected.is_err());
    assert_eq!(
        alternate
            .table("dune_selected_connection_probe")
            .count()
            .await
            .unwrap(),
        0
    );
    assert_eq!(laravel::db::default_connection().unwrap().name(), name);
    alternate
        .schema()
        .drop("dune_selected_connection_probe")
        .await
        .unwrap();
    laravel::db::manager().remove_connection("alternate");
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
