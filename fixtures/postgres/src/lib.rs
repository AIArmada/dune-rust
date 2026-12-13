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

pub async fn link(id: i64, related: i64) -> Result<(), IssueError> {
    features::billing::api::link(id, related).await
}

pub async fn unlink(id: i64, related: i64) -> Result<(), IssueError> {
    features::billing::api::unlink(id, related).await
}

pub async fn clear(id: i64) -> Result<(), IssueError> {
    features::billing::api::clear(id).await
}

pub async fn create_linked(id: i64, cents: i64) -> Result<i64, IssueError> {
    features::billing::api::create_linked(id, cents).await
}

pub async fn increase(id: i64, cents: i64) -> Result<(), IssueError> {
    features::billing::api::increase(id, cents).await
}

pub async fn query_terminals(id: i64, cents: i64) -> Result<(), IssueError> {
    features::billing::api::query_terminals(id, cents).await
}

pub async fn delete_using_select(id: i64) -> Result<(), IssueError> {
    features::billing::api::delete_using_select(id).await
}

pub async fn alternate_cents(id: i64) -> Result<Option<i64>, IssueError> {
    features::billing::api::alternate_cents(id).await
}
