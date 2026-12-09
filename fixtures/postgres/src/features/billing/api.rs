#[derive(Debug)]
pub struct IssueError;

pub async fn issue(cents: i64) -> Result<i64, IssueError> {
    super::actions::issue(cents).await.map_err(|_| IssueError)
}

pub async fn reject(cents: i64) -> Result<(), IssueError> {
    super::actions::reject(cents).await.map_err(|_| IssueError)
}
