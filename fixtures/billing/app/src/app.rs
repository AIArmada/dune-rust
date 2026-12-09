use billing::Billing;
use billing_api::IssueInvoice;
use laravel::{Application, foundation::ApplicationBuilder};

pub fn configure() -> ApplicationBuilder {
    let builder = Application::configure();
    #[cfg(feature = "reports")]
    let builder = builder.with_providers(|providers| {
        providers.add(reporting::service_provider());
    });
    builder.with_routing(|routing, _| {
        routing.api(|route| {
            route.get("/invoice", invoice);
        });
    })
}

async fn invoice() -> String {
    crate::features::receipts::api::total(Billing.issue(500).cents).to_string()
}

pub fn create() -> Application {
    configure().create()
}
