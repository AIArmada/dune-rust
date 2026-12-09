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
