use laravel::{
    db,
    model::{create, update},
};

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

pub(super) async fn revise(id: i64, cents: i64) -> laravel::Result<()> {
    let mut invoice = Invoice::find_or_fail(id).await?;
    update!(invoice { cents }).await?;
    Ok(())
}

pub(super) async fn remove(id: i64) -> laravel::Result<()> {
    let invoice = Invoice::find_or_fail(id).await?;
    invoice.delete().await?;
    Ok(())
}
