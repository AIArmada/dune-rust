#![forbid(unsafe_code)]

mod features;

use laravel::{container::Registrar, foundation::ServiceProvider};

struct ReportingProvider;

impl ServiceProvider for ReportingProvider {
    fn register(&self, app: &mut Registrar) {
        app.routing().web(|route| {
            route.get("/reports", reports);
        });
    }
}

pub async fn reports() -> String {
    features::reports::api::summary().to_owned()
}

pub fn service_provider() -> impl ServiceProvider {
    ReportingProvider
}

include!(concat!(env!("OUT_DIR"), "/generated.rs"));

pub fn generated_value() -> u32 {
    generated_source::value()
}
