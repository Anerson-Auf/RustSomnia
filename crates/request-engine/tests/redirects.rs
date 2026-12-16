use insomnia_request_engine::{ApiKeyLocation, Auth, Body, Request, RequestEngine};
use reqwest::{Method, Url, header::LOCATION};
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};

const PAYLOAD: &str = "payload";
const FOUND: &str =
    "HTTP/1.1 302 Found\r\nLocation: /next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

async fn server() -> (TcpListener, Url) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = Url::parse(&format!("http://{}/start", listener.local_addr().unwrap())).unwrap();
    (listener, url)
}

fn request(url: Url) -> Request {
    Request {
        method: Method::GET,
        base_url: url,
        headers: None,
        body: None,
        timeout: Some(Duration::from_secs(5)),
        query: None,
        auth: None,
    }
}

async fn reply(listener: &TcpListener, response: &str) -> String {
    let (socket, _) = listener.accept().await.unwrap();
    let mut stream = BufReader::new(socket);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert_ne!(stream.read_line(&mut headers).await.unwrap(), 0);
    }
    if headers.starts_with("POST ") {
        let mut body = [0; PAYLOAD.len()];
        stream.read_exact(&mut body).await.unwrap();
        assert_eq!(&body, PAYLOAD.as_bytes());
    }
    stream
        .get_mut()
        .write_all(response.as_bytes())
        .await
        .unwrap();
    headers.to_ascii_lowercase()
}

#[tokio::test]
async fn cookies_follow_same_origin_redirects_without_overriding_explicit_headers() {
    let (listener, url) = server().await;
    let server = tokio::spawn(async move {
        let redirect = FOUND.replace(
            "Location:",
            "Set-Cookie: sid=abc; HttpOnly; Path=/\r\nLocation:",
        );
        let ok = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        reply(&listener, &redirect).await;
        let redirected = reply(&listener, ok).await;
        let explicit = reply(&listener, ok).await;
        (redirected, explicit)
    });
    let engine = RequestEngine::new();
    let response = engine.execute(request(url.clone())).await.unwrap();
    assert!(response.details.contains("302 →") && response.details.contains("/next"));
    assert!(response.connect > Duration::ZERO);
    let mut req = request(url);
    let mut headers = reqwest::header::HeaderMap::new();
    headers.insert(reqwest::header::COOKIE, "manual=yes".parse().unwrap());
    req.headers = Some(headers);
    engine.execute(req).await.unwrap();
    let (redirected, explicit) = server.await.unwrap();
    assert!(redirected.contains("\r\ncookie: sid=abc\r\n"));
    assert!(explicit.contains("\r\ncookie: manual=yes\r\n"));
    assert!(!explicit.contains("sid=abc"));
}

#[tokio::test]
async fn stops_before_posting_to_another_port() {
    let (source, url) = server().await;
    let (destination, target) = server().await;
    let response = format!(
        "HTTP/1.1 307 Temporary Redirect\r\nLocation: {target}\r\nContent-Length: 5\r\nConnection: close\r\n\r\nmoved"
    );
    let origin = tokio::spawn(async move { reply(&source, &response).await });
    let mut req = request(url);
    req.method = Method::POST;
    req.body = Some(Body::Raw(PAYLOAD.into()));
    req.auth = Some(Auth::ApiKey {
        key: "X-API-Key".into(),
        value: "test-key".into(),
        location: ApiKeyLocation::Header,
    });
    let engine = RequestEngine::new();
    let res = tokio::select! {
        _ = destination.accept() => panic!("unexpected connection to redirect target"),
        result = engine.execute(req) => result.unwrap(),
    };
    let first = origin.await.unwrap();
    assert!(first.contains("\r\nx-api-key: test-key\r\n"));
    assert_eq!(res.status(), 307);
    assert_eq!(res.headers()[LOCATION], target.as_str());
    assert_eq!(res.body().as_ref(), b"moved");
}

#[tokio::test]
async fn checks_scheme_and_host_after_a_relative_redirect() {
    for authority in ["https://127.0.0.1", "http://localhost"] {
        let (source, url) = server().await;
        let target = format!("{authority}:{}/other", url.port().unwrap());
        let response = format!(
            "HTTP/1.1 302 Found\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        );
        let origin = tokio::spawn(async move {
            reply(&source, FOUND).await;
            reply(&source, &response).await
        });
        let res = RequestEngine::new().execute(request(url)).await.unwrap();
        assert_eq!(res.status(), 302);
        assert_eq!(res.headers()[LOCATION], target);
        assert!(origin.await.unwrap().starts_with("get /next "));
    }
}

#[tokio::test]
async fn relative_redirect_does_not_copy_the_query_into_referer() {
    let (source, url) = server().await;
    let origin = tokio::spawn(async move {
        let first = reply(&source, FOUND).await;
        assert!(first.starts_with("get /start?key=test-key "));
        reply(
            &source,
            "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        )
        .await
    });
    let mut req = request(url);
    req.auth = Some(Auth::ApiKey {
        key: "key".into(),
        value: "test-key".into(),
        location: ApiKeyLocation::Query,
    });
    let res = RequestEngine::new().execute(req).await.unwrap();
    assert_eq!(res.status(), 200);
    let next = origin.await.unwrap();
    assert!(next.starts_with("get /next "));
    assert!(!next.contains("test-key"));
    assert!(!next.contains("\r\nreferer:"));
}

#[tokio::test]
async fn redirect_limit_error_omits_the_query() {
    let (source, url) = server().await;
    let origin = tokio::spawn(async move {
        let redirect = FOUND.replace("/next", "/loop?key=test-key");
        for _ in 0..=10 {
            reply(&source, &redirect).await;
        }
    });
    let result = RequestEngine::new().execute(request(url)).await;
    let err = result.err().expect("expected redirect limit");
    let cause = err.downcast_ref::<reqwest::Error>().unwrap();
    assert!(cause.is_redirect());
    assert!(cause.url().is_none());
    assert!(!format!("{err:?}").contains("test-key"));
    tokio::time::timeout(Duration::from_secs(5), origin)
        .await
        .unwrap()
        .unwrap();
}
