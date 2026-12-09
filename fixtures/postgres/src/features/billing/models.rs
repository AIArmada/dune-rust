use laravel::model::model;

#[model(table = "invoices")]
pub(super) struct Invoice {
    pub id: i64,
    pub cents: i64,
}
