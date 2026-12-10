use laravel::db::{self, Driver};
use std::path::Path;

pub async fn verify(manifest: &Path, schema: &str) -> Result<(), String> {
    if !crate::policy::valid_name(schema) || schema.contains('-') {
        return Err("physical-schema: expected a literal unquoted PostgreSQL schema name".into());
    }
    let (_, catalog, findings) = crate::inspect(manifest, true)?;
    if !findings.is_empty() {
        return Err(format!(
            "physical-schema: source ownership check failed:\n{}",
            findings.join("\n")
        ));
    }
    let connection = db::default_connection().map_err(|error| error.to_string())?;
    if connection.driver() != Driver::Postgres {
        return Err("physical-schema: requires the active native PostgreSQL connection".into());
    }
    let tables = catalog.table_names();
    for table in tables {
        if table.contains('-') {
            return Err(format!(
                "physical-schema: {table} is not an unquoted PostgreSQL table"
            ));
        }
        let name = table.as_str();
        let count = db::query!(connection, "SELECT COUNT(*) FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace WHERE c.relname = {name} AND c.relkind IN ('r', 'p', 'v', 'm', 'f') AND n.nspname <> 'pg_catalog' AND n.nspname <> 'information_schema' AND n.nspname NOT LIKE 'pg_toast%'")
            .scalar::<i64>()
            .await
            .map_err(|error| format!("physical-schema: relation inventory failed: {error}"))?
            .ok_or("physical-schema: missing relation count")?;
        if count != 1 {
            return Err(format!(
                "physical-schema: expected exactly one physical relation named {name}, found {count}"
            ));
        }
        let resolved = db::query!(connection, "SELECT COUNT(*) FROM pg_catalog.pg_class c JOIN pg_catalog.pg_namespace n ON n.oid = c.relnamespace WHERE c.oid = pg_catalog.to_regclass({name}) AND c.relkind IN ('r', 'p') AND n.nspname = {schema}")
            .scalar::<i64>()
            .await
            .map_err(|error| format!("physical-schema: relation resolution failed: {error}"))?
            .ok_or("physical-schema: missing resolution count")?;
        if resolved != 1 {
            return Err(format!(
                "physical-schema: {name} does not resolve to a physical table in schema {schema}"
            ));
        }
        let implicit = db::query!(connection, "WITH RECURSIVE relations(oid) AS (SELECT pg_catalog.to_regclass({name})::oid UNION SELECT i.inhrelid FROM pg_catalog.pg_inherits i JOIN relations r ON i.inhparent = r.oid) SELECT COUNT(*) FROM (SELECT t.oid FROM pg_catalog.pg_trigger t JOIN relations r ON t.tgrelid = r.oid WHERE NOT t.tgisinternal AND t.tgenabled <> 'D' UNION ALL SELECT w.oid FROM pg_catalog.pg_rewrite w JOIN relations r ON w.ev_class = r.oid WHERE w.ev_enabled <> 'D' UNION ALL SELECT c.oid FROM pg_catalog.pg_constraint c JOIN relations r ON c.confrelid = r.oid WHERE c.contype = 'f' AND (c.confdeltype IN ('c', 'n', 'd') OR c.confupdtype IN ('c', 'n', 'd')) UNION ALL SELECT c.oid FROM pg_catalog.pg_class c JOIN relations r ON c.oid = r.oid WHERE c.relkind NOT IN ('r', 'p')) AS hazards")
            .scalar::<i64>()
            .await
            .map_err(|error| format!("physical-schema: implicit mutation inventory failed: {error}"))?
            .ok_or("physical-schema: missing implicit mutation count")?;
        if implicit != 0 {
            return Err(format!(
                "physical-schema: {name} has {implicit} unproven implicit mutation or relation hazards"
            ));
        }
    }
    Ok(())
}
