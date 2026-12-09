use laravel::{db, model::create};

use super::models::Invoice;

pub(super) async fn issue(cents: i64) -> laravel::Result<i64> {
    db::transaction(async |_| {
        let invoice = create!(Invoice { cents }).await?;
        Ok(invoice.id)
    })
    .await
}

pub(super) async fn reject(cents: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        db::query!("INSERT INTO invoices (cents) VALUES ({cents})")
            .insert()
            .await?;
        Err(laravel::abort(409))
    })
    .await
}
