use laravel::testing::prelude::*;

fn create() -> Application {
    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_providers(|providers| {
            providers.add(aiarmada_dune::service_provider());
        })
        .create()
}

#[laravel::test(app = create)]
async fn checks_package_through_native_command(app: Application) {
    app.command("dune:check")
        .await
        .assert_successful()
        .assert_output_contains("Dune architecture checks passed.");
}

#[laravel::test(app = create)]
async fn invalid_manifest_fails_native_command(app: Application) {
    app.command("dune:check --manifest-path missing-dune-manifest.toml")
        .await
        .assert_failed();
}
