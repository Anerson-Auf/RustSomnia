use crate::contracts::{ExecutionError, ExecutionResponse, PreparedRequest};

pub trait HttpExecutor {
    async fn execute(&self, request: PreparedRequest) -> Result<ExecutionResponse, ExecutionError>;
}
