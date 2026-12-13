use laravel::model::{BelongsToMany, HasMany, model};

#[model(table = "invoices")]
pub(super) struct Invoice {
    pub id: i64,
    pub cents: i64,
    #[has_many]
    pub lines: HasMany<InvoiceLine>,
    #[belongs_to_many(
        table = "invoice_links",
        foreign_join_key = "invoice_id",
        related_join_key = "related_invoice_id"
    )]
    pub related: BelongsToMany<Invoice>,
}

#[model(table = "dune_selected_connection_probe", connection = "alternate")]
pub(super) struct AlternateProbe {
    pub id: i64,
    pub cents: i64,
}

#[model(table = "invoice_lines")]
pub(super) struct InvoiceLine {
    pub id: i64,
    pub invoice_id: i64,
}
