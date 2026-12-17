use crate::contracts::{ExecutionError, ExecutionResponse, PreparedRequest};
use crate::request_validation::ValidatedRequest;

pub trait HttpExecutor {
    async fn execute(&self, request: PreparedRequest) -> Result<ExecutionResponse, ExecutionError>;

    /// Executors that use parsed HTTP types can consume them without parsing the input again.
    async fn execute_validated(
        &self,
        request: ValidatedRequest,
    ) -> Result<ExecutionResponse, ExecutionError> {
        self.execute(request.into_original()).await
    }
}
