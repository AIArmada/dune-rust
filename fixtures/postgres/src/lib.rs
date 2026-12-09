#![forbid(unsafe_code)]

mod features;

use laravel::{Application, foundation::ApplicationBuilder};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure().with_migrations(migrations())
}

pub fn create() -> Application {
    configure().create()
}

pub async fn issue(cents: i64) -> Result<i64, features::billing::api::IssueError> {
    features::billing::api::issue(cents).await
}

pub async fn reject(cents: i64) -> Result<(), features::billing::api::IssueError> {
    features::billing::api::reject(cents).await
}

pub use features::billing::api::IssueError;

pub async fn revise(id: i64, cents: i64) -> Result<(), IssueError> {
    features::billing::api::revise(id, cents).await
}

pub async fn remove(id: i64) -> Result<(), IssueError> {
    features::billing::api::remove(id).await
}

pub async fn reserve(id: i64) -> Result<bool, IssueError> {
    features::billing::api::reserve(id).await
}
