use crate::contracts::{ExecutionError, ExecutionResponse, PreparedRequest};
use crate::request_validation::ValidatedRequest;

/// Implementations may run on a local executor, so the futures need not be Send.
pub trait HttpExecutor {
    fn execute(
        &self,
        request: PreparedRequest,
    ) -> impl Future<Output = Result<ExecutionResponse, ExecutionError>>;

    /// Executors that use parsed HTTP types can consume them without parsing the input again.
    fn execute_validated(
        &self,
        request: ValidatedRequest,
    ) -> impl Future<Output = Result<ExecutionResponse, ExecutionError>> {
        async move { self.execute(request.into_original()).await }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::request_validation::RequestValidator;
    use insomnia_domain::SomniaMethod;
    use std::cell::Cell;

    struct LocalExecutor(Cell<bool>);

    impl HttpExecutor for LocalExecutor {
        fn execute(
            &self,
            request: PreparedRequest,
        ) -> impl Future<Output = Result<ExecutionResponse, ExecutionError>> {
            self.0.set(true);
            async move { Err(ExecutionError::Other(request.url)) }
        }
    }

    #[tokio::test]
    async fn validation_adapter_stays_lazy_on_a_local_executor() {
        let executor = LocalExecutor(Cell::new(false));
        let url = "https://example.test/items";
        let request = RequestValidator::for_execution(PreparedRequest {
            method: SomniaMethod::Get,
            url: url.into(),
            headers: vec![],
            query: vec![],
            body: None,
            auth: None,
        })
        .unwrap();
        let pending = executor.execute_validated(request);
        assert!(!executor.0.get());
        assert!(matches!(pending.await, Err(ExecutionError::Other(value)) if value == url));
        assert!(executor.0.get());
    }
}
