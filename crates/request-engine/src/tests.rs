#![cfg(test)]

use crate::{ApiKeyLocation, Auth, Body, MultipartField, MultipartValue, Request, RequestEngine};
use reqwest::{Method, Url, header::HeaderMap};
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::timeout,
};

struct Wire {
    line: String,
    headers: HeaderMap,
    body: Vec<u8>,
}

async fn receive(server: TcpListener) -> Wire {
    let (stream, _) = server.accept().await.unwrap();
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    let mut headers = HeaderMap::new();
    loop {
        let mut h = String::new();
        assert_ne!(reader.read_line(&mut h).await.unwrap(), 0);
        if h == "\r\n" {
            break;
        }
        let (key, value) = h.split_once(':').unwrap();
        headers.append(
            reqwest::header::HeaderName::from_bytes(key.as_bytes()).unwrap(),
            value.trim().parse().unwrap(),
        );
    }
    assert!(!headers.contains_key("transfer-encoding"));
    let size = headers
        .get("content-length")
        .map_or(0, |h| h.to_str().unwrap().parse::<usize>().unwrap());
    assert!(size < 16 * 1024);
    let mut body = vec![0; size];
    reader.read_exact(&mut body).await.unwrap();
    reader
        .get_mut()
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
        .await
        .unwrap();
    Wire {
        line,
        headers,
        body,
    }
}

async fn dispatch(method: Method, setup: impl FnOnce(&mut Request)) -> Wire {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let mut request = Request {
        method: method.clone(),
        base_url: Url::parse(&format!("http://{}/items", server.local_addr().unwrap())).unwrap(),
        headers: None,
        body: None,
        auth: None,
        query: None,
        timeout: Some(Duration::from_secs(5)),
    };
    setup(&mut request);

    let engine = RequestEngine::new();
    let (result, wire) = timeout(Duration::from_secs(5), async {
        tokio::join!(engine.execute(request), receive(server))
    })
    .await
    .unwrap();
    let response = result.unwrap();
    assert_eq!(response.status(), 200);
    assert_eq!(response.body().as_ref(), b"ok");
    assert_eq!(response.body_size(), 2);
    assert_eq!(wire.line.split_whitespace().next(), Some(method.as_str()));
    assert!(!response.details.contains("fixture-value"));
    assert!(!response.details.contains("dXNlcjpwYXNz"));
    wire
}

#[tokio::test]
async fn get_no_headers() {
    let wire = dispatch(Method::GET, |_| {}).await;
    assert_eq!(wire.line, "GET /items HTTP/1.1\r\n");
    assert!(wire.body.is_empty());
    assert!(!wire.headers.contains_key("authorization"));
}

async fn raw(method: Method) {
    let wire = dispatch(method, |r| r.body = Some(Body::Raw("test".into()))).await;
    assert_eq!(wire.body, b"test");
    assert!(!wire.headers.contains_key("content-type"));
}

#[tokio::test]
async fn post_no_headers() {
    raw(Method::POST).await;
}

#[tokio::test]
async fn put_no_headers() {
    raw(Method::PUT).await;
}

#[tokio::test]
async fn patch_no_headers() {
    raw(Method::PATCH).await;
}

#[tokio::test]
async fn delete_no_headers() {
    raw(Method::DELETE).await;
}

#[tokio::test]
async fn get_with_headers() {
    let wire = dispatch(Method::GET, |r| {
        let mut headers = HeaderMap::new();
        headers.insert("accept", "application/json".parse().unwrap());
        headers.insert("x-request-id", "fixture-value".parse().unwrap());
        headers.append("x-tag", "a".parse().unwrap());
        headers.append("x-tag", "b".parse().unwrap());
        r.headers = Some(headers);
    })
    .await;
    assert_eq!(wire.headers["accept"], "application/json");
    assert_eq!(wire.headers["x-request-id"], "fixture-value");
    assert_eq!(
        wire.headers.get_all("x-tag").iter().collect::<Vec<_>>(),
        ["a", "b"]
    );
}

#[tokio::test]
async fn get_with_query() {
    let wire = dispatch(Method::GET, |r| {
        r.query = Some(vec![
            ("tag".into(), "rust".into()),
            ("tag".into(), "test & more".into()),
        ])
    })
    .await;
    assert_eq!(
        wire.line,
        "GET /items?tag=rust&tag=test+%26+more HTTP/1.1\r\n"
    );
}

async fn authenticated(auth: Auth) -> Wire {
    dispatch(Method::GET, |r| r.auth = Some(auth)).await
}

#[tokio::test]
async fn get_with_basic_auth() {
    let wire = authenticated(Auth::Basic {
        username: "user".into(),
        password: "pass".into(),
    })
    .await;
    assert_eq!(wire.headers["authorization"], "Basic dXNlcjpwYXNz");
}

#[tokio::test]
async fn get_with_bearer_auth() {
    let wire = authenticated(Auth::Bearer {
        token: "fixture-value".into(),
    })
    .await;
    assert_eq!(wire.headers["authorization"], "Bearer fixture-value");
}

#[tokio::test]
async fn get_with_api_key_header() {
    let wire = authenticated(Auth::ApiKey {
        key: "X-Api-Key".into(),
        value: "fixture-value".into(),
        location: ApiKeyLocation::Header,
    })
    .await;
    assert_eq!(wire.headers["x-api-key"], "fixture-value");
    assert_eq!(wire.line, "GET /items HTTP/1.1\r\n");
}

#[tokio::test]
async fn get_with_api_key_query() {
    let wire = authenticated(Auth::ApiKey {
        key: "api_key".into(),
        value: "fixture-value".into(),
        location: ApiKeyLocation::Query,
    })
    .await;
    assert_eq!(wire.line, "GET /items?api_key=fixture-value HTTP/1.1\r\n");
    assert!(!wire.headers.contains_key("api_key"));
}

#[tokio::test]
async fn post_json_body() {
    let data = serde_json::json!({"name":"Rust","version":2024});
    let wire = dispatch(Method::POST, |r| r.body = Some(Body::Json(data.clone()))).await;
    assert_eq!(wire.headers["content-type"], "application/json");
    assert_eq!(
        serde_json::from_slice::<serde_json::Value>(&wire.body).unwrap(),
        data
    );
}

#[tokio::test]
async fn post_form_body() {
    let wire = dispatch(Method::POST, |r| {
        r.body = Some(Body::Form(vec![
            ("username".into(), "rust user".into()),
            ("value".into(), "a+b&c".into()),
        ]))
    })
    .await;
    assert_eq!(
        wire.headers["content-type"],
        "application/x-www-form-urlencoded"
    );
    assert_eq!(wire.body, b"username=rust+user&value=a%2Bb%26c");
}

#[tokio::test]
async fn post_binary_body() {
    let data = vec![0, 1, 2, 3, 255, 128];
    let wire = dispatch(Method::POST, |r| r.body = Some(Body::Binary(data.clone()))).await;
    assert_eq!(wire.body, data);
}

#[tokio::test]
async fn post_multipart_body() {
    let wire = dispatch(Method::POST, |r| {
        r.body = Some(Body::Multipart(vec![MultipartField {
            name: "username".into(),
            value: MultipartValue::Text("rust_user".into()),
        }]))
    })
    .await;
    let boundary = wire.headers["content-type"]
        .to_str()
        .unwrap()
        .strip_prefix("multipart/form-data; boundary=")
        .unwrap();
    let body = String::from_utf8(wire.body).unwrap();
    assert!(body.starts_with(&format!("--{boundary}\r\n")));
    assert!(body.contains("name=\"username\"\r\n\r\nrust_user\r\n"));
    assert!(body.ends_with(&format!("--{boundary}--\r\n")));
}
