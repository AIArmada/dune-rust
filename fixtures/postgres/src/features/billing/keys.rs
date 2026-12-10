fn namespace() -> &'static str {
    if laravel::config().app.env.is_local() {
        "billing-local"
    } else {
        "billing"
    }
}

pub(super) fn reservation_key(id: i64) -> String {
    identity(format!("{}:{id}", namespace()))
}

fn identity(key: String) -> String {
    key
}
