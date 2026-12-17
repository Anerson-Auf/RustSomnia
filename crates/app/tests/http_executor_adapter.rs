use insomnia_app::{adapters::http_executor::HttpExecutorAdapter, bootstrap::AppContainer};
use insomnia_application::use_cases::ExecuteRequestError;
use insomnia_domain::{Body, Headers, Request, SomniaMethod};
use uuid::Uuid;

#[tokio::test]
async fn container_validates_requests_before_dispatch() {
    let app = AppContainer::in_memory().unwrap();
    let _: &HttpExecutorAdapter = &app.http_executor;
    let request = Request {
        id: Uuid::new_v4(),
        name: "Invalid JSON".into(),
        method: SomniaMethod::Post,
        url: "http://127.0.0.1/".into(),
        headers: Headers { entries: vec![] },
        query: vec![],
        body: Some(Body::Json("{".into())),
        auth: None,
    };
    assert!(matches!(
        app.execute_request().execute(&request, None).await,
        Err(ExecuteRequestError::Validation(_))
    ));
}
