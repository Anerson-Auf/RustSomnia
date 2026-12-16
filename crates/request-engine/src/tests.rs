#[cfg(test)]
mod tests {
    use crate::{
        Body, MultipartField, MultipartValue, Request, RequestEngine,
        auth::{ApiKeyLocation, Auth},
    };
    use reqwest::{
        Method, Url,
        header::{HeaderMap, HeaderName, HeaderValue},
    };
    use std::sync::LazyLock;

    static HEADERS: LazyLock<HeaderMap> = LazyLock::new(|| {
        HeaderMap::from_iter([
            (
                HeaderName::from_static("content-type"),
                HeaderValue::from_static("application/json"),
            ),
            (
                HeaderName::from_static("accept"),
                HeaderValue::from_static("application/json"),
            ),
            (
                HeaderName::from_static("authorization"),
                HeaderValue::from_static("Bearer test_token_123"),
            ),
            (
                HeaderName::from_static("user-agent"),
                HeaderValue::from_static("Insomnia-Native/0.1.0"),
            ),
            (
                HeaderName::from_static("x-request-id"),
                HeaderValue::from_static("123456789"),
            ),
            (
                HeaderName::from_static("x-custom-header"),
                HeaderValue::from_static("hello-world"),
            ),
            (
                HeaderName::from_static("cache-control"),
                HeaderValue::from_static("no-cache"),
            ),
            (
                HeaderName::from_static("accept-language"),
                HeaderValue::from_static("ru-RU,ru;q=0.9"),
            ),
        ])
    });
    #[tokio::test]
    async fn get_no_headers() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::GET,
            body: None,
            headers: None,
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
            auth: None,
        };
        let request_engine = RequestEngine::default();
        let res = request_engine.execute(req).await.unwrap();
        assert_eq!(res.status(), reqwest::StatusCode::OK);
        println!("Status: {}", res.status());
        println!("Headers: {:#?}", res.headers());

        let body = String::from_utf8_lossy(res.body());
        println!("Body:\n{}", body);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    #[tokio::test]
    async fn post_no_headers() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::POST,
            body: Some(Body::Raw("test".into())),
            headers: None,
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
            auth: None,
        };
        let request_engine = RequestEngine::default();
        let res = request_engine.execute(req).await.unwrap();
        assert_eq!(res.status(), reqwest::StatusCode::OK);
        println!("Status: {}", res.status());
        println!("Headers: {:#?}", res.headers());

        let body = String::from_utf8_lossy(res.body());
        println!("Body:\n{}", body);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    #[tokio::test]
    async fn put_no_headers() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::PUT,
            body: Some(Body::Raw("test".into())),
            headers: None,
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
            auth: None,
        };
        let request_engine = RequestEngine::default();
        let res = request_engine.execute(req).await.unwrap();
        assert_eq!(res.status(), reqwest::StatusCode::OK);
        println!("Status: {}", res.status());
        println!("Headers: {:#?}", res.headers());

        let body = String::from_utf8_lossy(res.body());
        println!("Body:\n{}", body);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    #[tokio::test]
    async fn patch_no_headers() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::PATCH,
            body: Some(Body::Raw("test".into())),
            headers: None,
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
            auth: None,
        };
        let request_engine = RequestEngine::default();
        let res = request_engine.execute(req).await.unwrap();
        assert_eq!(res.status(), reqwest::StatusCode::OK);
        println!("Status: {}", res.status());
        println!("Headers: {:#?}", res.headers());

        let body = String::from_utf8_lossy(res.body());
        println!("Body:\n{}", body);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    #[tokio::test]
    async fn delete_no_headers() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::DELETE,
            body: Some(Body::Raw("test".into())),
            headers: None,
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
            auth: None,
        };
        let request_engine = RequestEngine::default();
        let res = request_engine.execute(req).await.unwrap();
        assert_eq!(res.status(), reqwest::StatusCode::OK);
        println!("Status: {}", res.status());
        println!("Headers: {:#?}", res.headers());

        let body = String::from_utf8_lossy(res.body());
        println!("Body:\n{}", body);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    #[tokio::test]
    async fn get_with_headers() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/headers").unwrap(),
            method: Method::GET,
            body: None,
            headers: Some(HEADERS.clone()),
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
            auth: None,
        };
        let request_engine = RequestEngine::default();
        let res = request_engine.execute(req).await.unwrap();
        assert_eq!(res.status(), reqwest::StatusCode::OK);
        println!("Status: {}", res.status());
        println!("Headers: {:#?}", res.headers());

        let body = String::from_utf8_lossy(res.body());
        println!("Body:\n{}", body);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    #[tokio::test]
    async fn get_with_query() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::GET,
            body: None,
            headers: None,
            timeout: Some(std::time::Duration::from_secs(5)),
            query: Some(vec![
                ("tag".into(), "rust".into()),
                ("tag".into(), "test".into()),
            ]),
            auth: None,
        };
        let request_engine = RequestEngine::default();
        let res = request_engine.execute(req).await.unwrap();
        assert_eq!(res.status(), reqwest::StatusCode::OK);
        println!("Status: {}", res.status());
        println!("Headers: {:#?}", res.headers());

        let body = String::from_utf8_lossy(res.body());
        println!("Body:\n{}", body);
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    }
    #[tokio::test]
    async fn get_with_basic_auth() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/basic-auth/user/pass").unwrap(),
            method: Method::GET,
            body: None,
            headers: None,
            auth: Some(Auth::Basic {
                username: "user".into(),
                password: "pass".into(),
            }),
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
        };

        let engine = RequestEngine::default();
        let res = engine.execute(req).await.unwrap();

        assert_eq!(res.status(), reqwest::StatusCode::OK);

        let body: serde_json::Value = serde_json::from_slice(res.body()).unwrap();

        assert_eq!(body["authenticated"], true);
        assert_eq!(body["user"], "user");
    }

    #[tokio::test]
    async fn get_with_bearer_auth() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::GET,
            body: None,
            headers: None,
            auth: Some(Auth::Bearer {
                token: "test_token_123".into(),
            }),
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
        };

        let engine = RequestEngine::default();
        let res = engine.execute(req).await.unwrap();

        assert_eq!(res.status(), reqwest::StatusCode::OK);

        let body: serde_json::Value = serde_json::from_slice(res.body()).unwrap();

        assert_eq!(body["headers"]["Authorization"], "Bearer test_token_123");
    }

    #[tokio::test]
    async fn get_with_api_key_header() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::GET,
            body: None,
            headers: None,
            auth: Some(Auth::ApiKey {
                key: "X-API-Key".into(),
                value: "secret123".into(),
                location: ApiKeyLocation::Header,
            }),
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
        };

        let engine = RequestEngine::default();
        let res = engine.execute(req).await.unwrap();

        assert_eq!(res.status(), reqwest::StatusCode::OK);

        let body: serde_json::Value = serde_json::from_slice(res.body()).unwrap();

        assert_eq!(body["headers"]["X-Api-Key"], "secret123");
    }

    #[tokio::test]
    async fn get_with_api_key_query() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::GET,
            body: None,
            headers: None,
            auth: Some(Auth::ApiKey {
                key: "api_key".into(),
                value: "secret123".into(),
                location: ApiKeyLocation::Query,
            }),
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
        };

        let engine = RequestEngine::default();
        let res = engine.execute(req).await.unwrap();

        assert_eq!(res.status(), reqwest::StatusCode::OK);

        let body: serde_json::Value = serde_json::from_slice(res.body()).unwrap();

        assert_eq!(body["args"]["api_key"], "secret123");
    }
    #[tokio::test]
    async fn post_json_body() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::POST,
            body: Some(Body::Json(serde_json::json!({
                "name": "Rust",
                "version": 2024,
            }))),
            headers: None,
            auth: None,
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
        };

        let engine = RequestEngine::default();
        let res = engine.execute(req).await.unwrap();

        assert_eq!(res.status(), reqwest::StatusCode::OK);

        let body: serde_json::Value = serde_json::from_slice(res.body()).unwrap();

        assert_eq!(body["json"]["name"], "Rust");
        assert_eq!(body["json"]["version"], 2024);
    }
    #[tokio::test]
    async fn post_form_body() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::POST,
            body: Some(Body::Form(vec![
                ("username".into(), "rust_user".into()),
                ("password".into(), "123456".into()),
            ])),
            headers: None,
            auth: None,
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
        };

        let engine = RequestEngine::default();
        let res = engine.execute(req).await.unwrap();

        assert_eq!(res.status(), reqwest::StatusCode::OK);

        let body: serde_json::Value = serde_json::from_slice(res.body()).unwrap();

        assert_eq!(body["form"]["username"], "rust_user");
        assert_eq!(body["form"]["password"], "123456");
    }
    #[tokio::test]
    async fn post_binary_body() {
        let data = vec![0, 1, 2, 3, 255, 128];

        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::POST,
            body: Some(Body::Binary(data.clone())),
            headers: None,
            auth: None,
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
        };

        let engine = RequestEngine::default();
        let res = engine.execute(req).await.unwrap();

        assert_eq!(res.status(), reqwest::StatusCode::OK);

        let body: serde_json::Value = serde_json::from_slice(res.body()).unwrap();

        let encoded = body["data"]
            .as_str()
            .unwrap()
            .strip_prefix("data:application/octet-stream;base64,")
            .unwrap();

        let decoded =
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, encoded).unwrap();

        assert_eq!(decoded, data);
    }
    #[tokio::test]
    async fn post_multipart_body() {
        let req = Request {
            base_url: Url::parse("https://httpbin.org/anything").unwrap(),
            method: Method::POST,
            body: Some(Body::Multipart(vec![MultipartField {
                name: "username".into(),
                value: MultipartValue::Text("rust_user".into()),
            }])),
            headers: None,
            auth: None,
            timeout: Some(std::time::Duration::from_secs(5)),
            query: None,
        };

        let engine = RequestEngine::default();
        let res = engine.execute(req).await.unwrap();

        assert_eq!(res.status(), reqwest::StatusCode::OK);

        let body: serde_json::Value = serde_json::from_slice(res.body()).unwrap();

        assert_eq!(body["form"]["username"], "rust_user");
    }
}

