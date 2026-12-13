use laravel::{
    db,
    model::{create, update},
    redis,
};

use super::{
    keys::reservation_key,
    models::{AlternateInvoice, Invoice},
};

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
    let mut invoice = Invoice::query()
        .filter(Invoice::id.eq(id))
        .first_or_fail()
        .await?;
    update!(invoice { cents }).await?;
    Ok(())
}

pub(super) async fn remove(id: i64) -> laravel::Result<()> {
    Invoice::find_or_fail(id).await?.delete().await?;
    Ok(())
}

pub(super) async fn link(id: i64, related: i64) -> laravel::Result<()> {
    let invoice = Invoice::find_or_fail(id).await?;
    invoice.related().attach(related).await?;
    Ok(())
}

pub(super) async fn create_linked(id: i64, cents: i64) -> laravel::Result<i64> {
    let invoice = Invoice::find_or_fail(id).await?;
    let related = create!(invoice.related() { cents }).await?;
    Ok(related.id)
}

pub(super) async fn increase(id: i64, cents: i64) -> laravel::Result<()> {
    update!(Invoice::query().filter(Invoice::id.eq(id)) { cents += cents }).await?;
    Ok(())
}

pub(super) async fn unlink(id: i64, related: i64) -> laravel::Result<()> {
    let invoice = Invoice::find_or_fail(id).await?;
    invoice.related().detach(related).await?;
    Ok(())
}

async fn clear_lines(invoice: &Invoice) -> laravel::Result<()> {
    invoice.lines().delete().await?;
    Ok(())
}

pub(super) async fn clear(id: i64) -> laravel::Result<()> {
    let invoice = Invoice::find_or_fail(id).await?;
    clear_lines(&invoice).await
}

const RESERVE: &str = "if redis.call('EXISTS', KEYS[1]) == 1 then return 0 end redis.call('SET', KEYS[1], ARGV[1]) return 1";

pub(super) async fn reserve(id: i64) -> laravel::Result<bool> {
    let key = reservation_key(id)?;
    reserve_key(&key).await
}

async fn reserve_key(key: &str) -> laravel::Result<bool> {
    let reserved: i64 = redis::default_connection()?
        .eval(RESERVE)
        .key(key)
        .arg("reserved")
        .await?;
    Ok(reserved == 1)
}

pub(super) async fn query_terminals(id: i64, cents: i64) -> laravel::Result<()> {
    let rows = db::query!("SELECT id FROM invoices WHERE id = {id}")
        .select()
        .await?;
    assert_eq!(rows.len(), 1);
    assert!(
        db::query!("SELECT id FROM invoices WHERE id = {id}")
            .select_one()
            .await?
            .is_some()
    );
    let scalar: Option<i64> = db::query!("SELECT cents FROM invoices WHERE id = {id}")
        .scalar()
        .await?;
    assert_eq!(scalar, Some(cents));
    let sets = db::query!("SELECT id FROM invoices WHERE id = {id}")
        .select_result_sets()
        .await?;
    assert!(!sets.is_empty());
    let rows = db::query!("UPDATE invoices SET cents = {cents} WHERE id = {id} RETURNING id")
        .select()
        .await?;
    assert_eq!(rows.len(), 1);
    db::query!("SELECT id FROM invoices WHERE id = {id}")
        .unprepared()
        .await?;
    db::query!("SELECT id FROM invoices WHERE id = {id}")
        .statement()
        .await?;
    Ok(())
}

pub(super) async fn delete_using_select(id: i64) -> laravel::Result<()> {
    let rows = db::query!("DELETE FROM invoices WHERE id = {id} RETURNING id")
        .select()
        .await?;
    assert_eq!(rows.len(), 1);
    Ok(())
}

pub(super) async fn alternate_cents(id: i64) -> laravel::Result<Option<i64>> {
    let invoice = AlternateInvoice::find(id).await?;
    match invoice {
        Some(invoice) => Ok(Some(invoice.cents)),
        None => Ok(None),
    }
}
