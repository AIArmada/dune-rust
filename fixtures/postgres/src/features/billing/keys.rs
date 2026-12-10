use laravel::config::Section;

#[derive(Clone, Section)]
struct BillingStorage {
    #[env("BILLING_REDIS_NAMESPACE", default = "billing")]
    namespace: String,
}

fn namespace() -> laravel::Result<&'static str> {
    match laravel::config()
        .section::<BillingStorage>()
        .namespace
        .as_str()
    {
        "billing" => Ok("billing"),
        "billing-local" => Ok("billing-local"),
        _ => Err(laravel::abort(503)),
    }
}

pub(super) fn reservation_key(id: i64) -> laravel::Result<String> {
    Ok(identity(format!("{}:{id}", namespace()?)))
}

fn identity(key: String) -> String {
    key
}
