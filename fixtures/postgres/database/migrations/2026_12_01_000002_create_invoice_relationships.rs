use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("invoice_lines", |table| {
            table.id();
            table.big_integer("invoice_id");
        })
        .await?;
    tx.schema()
        .create("invoice_links", |table| {
            table.big_integer("invoice_id");
            table.big_integer("related_invoice_id");
            table.unique(["invoice_id", "related_invoice_id"]);
        })
        .await
}
