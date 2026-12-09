use laravel::{
    console::{Console, clap},
    container::Registrar,
    foundation::ServiceProvider,
};
use std::path::PathBuf;

#[derive(clap::Parser)]
#[command(name = "dune:check")]
struct Check {
    #[arg(long, default_value = "Cargo.toml")]
    manifest_path: PathBuf,
}

#[laravel::console::command]
impl Check {
    async fn handle(self, console: &mut Console) -> u8 {
        match crate::check(&self.manifest_path) {
            Ok(()) => {
                console.line("Dune architecture checks passed.");
                0
            }
            Err(message) => {
                console.error(message);
                1
            }
        }
    }
}

#[cfg(feature = "postgres")]
#[derive(clap::Parser)]
#[command(name = "dune:postgres")]
struct Postgres {
    #[arg(long, default_value = "Cargo.toml")]
    manifest_path: PathBuf,
    #[arg(long)]
    schema: String,
}

#[cfg(feature = "postgres")]
#[laravel::console::command]
impl Postgres {
    async fn handle(self, console: &mut Console) -> u8 {
        match crate::verify_postgres(&self.manifest_path, &self.schema).await {
            Ok(()) => {
                console.line("Dune PostgreSQL physical relation check passed.");
                0
            }
            Err(message) => {
                console.error(message);
                1
            }
        }
    }
}

struct DuneServiceProvider;

impl ServiceProvider for DuneServiceProvider {
    fn register(&self, app: &mut Registrar) {
        app.commands().add::<Check>();
        #[cfg(feature = "postgres")]
        app.commands().add::<Postgres>();
    }
}

/// Register Dune commands in a development-only Laravel Rust host.
/// Never register this provider in a deployed application binary.
pub fn service_provider() -> impl ServiceProvider {
    DuneServiceProvider
}
