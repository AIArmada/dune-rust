#[derive(Debug)]
pub struct IssueError;

pub async fn issue(cents: i64) -> Result<i64, IssueError> {
    super::actions::issue(cents).await.map_err(|_| IssueError)
}

pub async fn reject(cents: i64) -> Result<(), IssueError> {
    super::actions::reject(cents).await.map_err(|_| IssueError)
}

pub async fn revise(id: i64, cents: i64) -> Result<(), IssueError> {
    super::actions::revise(id, cents)
        .await
        .map_err(|_| IssueError)
}

pub async fn remove(id: i64) -> Result<(), IssueError> {
    super::actions::remove(id).await.map_err(|_| IssueError)
}

pub async fn reserve(id: i64) -> Result<bool, IssueError> {
    super::actions::reserve(id).await.map_err(|_| IssueError)
}

pub async fn link(id: i64, related: i64) -> Result<(), IssueError> {
    super::actions::link(id, related)
        .await
        .map_err(|_| IssueError)
}

pub async fn unlink(id: i64, related: i64) -> Result<(), IssueError> {
    super::actions::unlink(id, related)
        .await
        .map_err(|_| IssueError)
}

pub async fn clear(id: i64) -> Result<(), IssueError> {
    super::actions::clear(id).await.map_err(|_| IssueError)
}

pub async fn create_linked(id: i64, cents: i64) -> Result<i64, IssueError> {
    super::actions::create_linked(id, cents)
        .await
        .map_err(|_| IssueError)
}

pub async fn increase(id: i64, cents: i64) -> Result<(), IssueError> {
    super::actions::increase(id, cents)
        .await
        .map_err(|_| IssueError)
}

pub async fn query_terminals(id: i64, cents: i64) -> Result<(), IssueError> {
    super::actions::query_terminals(id, cents)
        .await
        .map_err(|_| IssueError)
}

pub async fn delete_using_select(id: i64) -> Result<(), IssueError> {
    super::actions::delete_using_select(id)
        .await
        .map_err(|_| IssueError)
}

pub async fn alternate_cents(id: i64) -> Result<Option<i64>, IssueError> {
    super::actions::alternate_cents(id)
        .await
        .map_err(|_| IssueError)
}
