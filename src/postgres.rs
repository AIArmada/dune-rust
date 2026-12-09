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
    }
    Ok(())
}
