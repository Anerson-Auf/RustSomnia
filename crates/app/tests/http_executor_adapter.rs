use std::{
    fs,
    time::{SystemTime, UNIX_EPOCH},
};

use insomnia_app::adapters::http_executor::HttpExecutorAdapter;

use insomnia_application::{
    contracts::{PreparedHeader, PreparedQueryParam, PreparedRequest},
    ports::HttpExecutor,
};

use insomnia_domain::{
    ApiKeyLocation, Auth, Body, FormField, MultipartField, MultipartValue, SomniaMethod,
};

use insomnia_request_engine::RequestEngine;

fn create_adapter() -> HttpExecutorAdapter {
    HttpExecutorAdapter::new(RequestEngine::new())
}

fn get_request(url: &str) -> PreparedRequest {
    PreparedRequest {
        method: SomniaMethod::Get,
        url: url.to_string(),
        headers: Vec::new(),
        query: Vec::new(),
        body: None,
        auth: None,
    }
}

#[tokio::test]
async fn execute_get_request() {
    let adapter = create_adapter();

    let response = adapter
        .execute(get_request("https://httpbin.org/get"))
        .await
        .expect("GET request failed");

    assert_eq!(response.status, 200);

    let body = String::from_utf8(response.body).unwrap();

    assert!(body.contains("\"url\""));
}

#[tokio::test]
async fn execute_post_with_body() {
    let adapter = create_adapter();

    let request = PreparedRequest {
        method: SomniaMethod::Post,
        url: "https://httpbin.org/post".into(),
        headers: vec![PreparedHeader {
            name: "Content-Type".into(),
            value: "application/json".into(),
        }],
        query: Vec::new(),
        body: Some(Body::Raw(r#"{"message":"hello","value":42}"#.into())),
        auth: None,
    };

    let response = adapter.execute(request).await.unwrap();

    assert_eq!(response.status, 200);

    let body = String::from_utf8(response.body).unwrap();

    assert!(body.contains("\"message\""));
    assert!(body.contains("\"hello\""));
}

#[tokio::test]
async fn execute_with_headers_and_query() {
    let adapter = create_adapter();

    let mut request = get_request("https://httpbin.org/get");

    request.headers.push(PreparedHeader {
        name: "X-Custom-Header".into(),
        value: "test-value".into(),
    });

    request.query.push(PreparedQueryParam {
        name: "search".into(),
        value: "rust".into(),
    });

    let response = adapter.execute(request).await.unwrap();

    assert_eq!(response.status, 200);

    let body = String::from_utf8(response.body).unwrap();

    assert!(body.contains("\"search\": \"rust\""));
    assert!(body.contains("\"X-Custom-Header\""));
    assert!(body.contains("\"test-value\""));
}

#[tokio::test]
async fn execute_with_invalid_url_returns_error() {
    let adapter = create_adapter();

    let result = adapter.execute(get_request("not-a-valid-url")).await;

    assert!(result.is_err());
}

#[tokio::test]
async fn execute_with_basic_auth() {
    let adapter = create_adapter();

    let mut request = get_request("https://httpbin.org/basic-auth/user/password");

    request.auth = Some(Auth::Basic {
        username: "user".into(),
        password: "password".into(),
    });

    let response = adapter.execute(request).await.unwrap();

    assert_eq!(response.status, 200);

    let body = String::from_utf8(response.body).unwrap();

    assert!(body.contains("\"authenticated\": true"));
    assert!(body.contains("\"user\": \"user\""));
}

#[tokio::test]
async fn execute_with_bearer_auth() {
    let adapter = create_adapter();

    let mut request = get_request("https://httpbin.org/bearer");

    request.auth = Some(Auth::Bearer {
        token: "my-secret-token".into(),
    });

    let response = adapter.execute(request).await.unwrap();

    assert_eq!(response.status, 200);

    let body = String::from_utf8(response.body).unwrap();

    assert!(body.contains("\"authenticated\": true"));
    assert!(body.contains("my-secret-token"));
}

#[tokio::test]
async fn execute_with_api_key_header() {
    let adapter = create_adapter();

    let mut request = get_request("https://httpbin.org/get");

    request.auth = Some(Auth::ApiKey {
        key: "X-API-Key".into(),
        value: "secret123".into(),
        location: ApiKeyLocation::Header,
    });

    let response = adapter.execute(request).await.unwrap();

    assert_eq!(response.status, 200);

    let body = String::from_utf8(response.body).unwrap();

    assert!(body.contains("secret123"));
}

#[tokio::test]
async fn execute_with_api_key_query() {
    let adapter = create_adapter();

    let mut request = get_request("https://httpbin.org/get");

    request.auth = Some(Auth::ApiKey {
        key: "api_key".into(),
        value: "secret123".into(),
        location: ApiKeyLocation::Query,
    });

    let response = adapter.execute(request).await.unwrap();

    assert_eq!(response.status, 200);

    let body = String::from_utf8(response.body).unwrap();

    assert!(body.contains("\"api_key\""));
    assert!(body.contains("secret123"));
}

#[tokio::test]
async fn execute_with_json_body() {
    let adapter = create_adapter();

    let request = PreparedRequest {
        method: SomniaMethod::Post,
        url: "https://httpbin.org/post".into(),
        headers: Vec::new(),
        query: Vec::new(),
        body: Some(Body::Json(r#"{"name":"Rust","version":1}"#.into())),
        auth: None,
    };

    let response = adapter.execute(request).await.unwrap();

    assert_eq!(response.status, 200);

    let body = String::from_utf8(response.body).unwrap();

    assert!(body.contains("\"name\": \"Rust\""));
    assert!(body.contains("\"version\": 1"));
}

#[tokio::test]
async fn execute_with_form_body() {
    let adapter = create_adapter();

    let request = PreparedRequest {
        method: SomniaMethod::Post,
        url: "https://httpbin.org/post".into(),
        headers: Vec::new(),
        query: Vec::new(),
        body: Some(Body::Form(vec![
            FormField {
                name: "username".into(),
                value: "developer".into(),
                enabled: true,
            },
            FormField {
                name: "disabled".into(),
                value: "should_not_exist".into(),
                enabled: false,
            },
        ])),
        auth: None,
    };

    let response = adapter.execute(request).await.unwrap();

    assert_eq!(response.status, 200);

    let body = String::from_utf8(response.body).unwrap();

    assert!(body.contains("developer"));
    assert!(!body.contains("should_not_exist"));
}

#[tokio::test]
async fn execute_with_multipart_body() {
    let adapter = create_adapter();

    let request = PreparedRequest {
        method: SomniaMethod::Post,
        url: "https://httpbin.org/post".into(),
        headers: Vec::new(),
        query: Vec::new(),
        body: Some(Body::Multipart(vec![MultipartField {
            name: "username".into(),
            value: MultipartValue::Text("developer".into()),
            enabled: true,
        }])),
        auth: None,
    };

    let response = adapter.execute(request).await.unwrap();

    assert_eq!(response.status, 200);

    let body = String::from_utf8(response.body).unwrap();

    assert!(body.contains("developer"));
}

#[tokio::test]
async fn execute_with_binary_body() {
    let adapter = create_adapter();

    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();

    let path = std::env::temp_dir().join(format!("rustsomnia_test_{unique}.bin"));

    fs::write(&path, b"hello binary world").unwrap();

    let request = PreparedRequest {
        method: SomniaMethod::Post,
        url: "https://httpbin.org/post".into(),
        headers: Vec::new(),
        query: Vec::new(),
        body: Some(Body::Binary(path.clone())),
        auth: None,
    };

    let result = adapter.execute(request).await;

    let _ = fs::remove_file(&path);

    let response = result.unwrap();

    assert_eq!(response.status, 200);

    let body = String::from_utf8(response.body).unwrap();

    assert!(body.contains("hello binary world"));
}
