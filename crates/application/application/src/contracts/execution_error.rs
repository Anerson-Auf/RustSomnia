#[derive(Debug, thiserror::Error)]
pub enum ExecutionError {
    #[error("Connection failed")]
    Connection,

    #[error("Request timed out")]
    Timeout,

    #[error("Failed to read response body")]
    BodyRead,

    #[error("Invalid request: {0}")]
    InvalidRequest(String),

    #[error("Execution failed: {0}")]
    Other(String),
}
