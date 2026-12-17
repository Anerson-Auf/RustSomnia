use crate::request_validation::{RequestValidator, ValidationError};
use crate::{
    contracts::{ExecutionError, ExecutionResponse},
    ports::HttpExecutor,
    request_preparation::{PreparationError, RequestPreparation},
};
use insomnia_domain::{Environment, Request};

#[derive(Debug, thiserror::Error)]
pub enum ExecuteRequestError {
    #[error("Request preparation failed: {0}")]
    Preparation(#[from] PreparationError),

    #[error("Request execution failed: {0}")]
    Execution(#[from] ExecutionError),

    #[error("Request validation failed: {0}")]
    Validation(#[from] ValidationError),
}

pub struct ExecuteRequest<E> {
    executor: E,
}

impl<E: HttpExecutor> ExecuteRequest<E> {
    pub fn new(executor: E) -> Self {
        Self { executor }
    }

    pub async fn execute(
        &self,
        request: &Request,
        environment: Option<&Environment>,
    ) -> Result<ExecutionResponse, ExecuteRequestError> {
        let prepared = RequestPreparation::prepare(request, environment)?;
        let validated = RequestValidator::for_execution(prepared)?;
        let response = self.executor.execute_validated(validated).await?;

        Ok(response)
    }
}
