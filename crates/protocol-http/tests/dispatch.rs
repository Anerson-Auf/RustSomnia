use insomnia_application::{
    contracts::{ExecutionError, PreparedHeader, PreparedQueryParam, PreparedRequest},
    ports::HttpExecutor,
};
use insomnia_domain::{
    ApiKeyLocation, Auth, Body, FormField, MultipartField, MultipartValue, SomniaMethod,
};
use insomnia_protocol_http::HttpExecutorAdapter;
use insomnia_request_engine::RequestEngine;
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
    time::timeout,
};

fn request(body: Option<Body>) -> PreparedRequest {
    PreparedRequest {
        method: if body.is_some() {
            SomniaMethod::Post
        } else {
            SomniaMethod::Get
        },
        url: String::new(),
        headers: vec![],
        query: vec![],
        body,
        auth: None,
    }
}

async fn dispatch(mut request: PreparedRequest) -> (String, Vec<u8>) {
    let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
    request.url = format!("http://{}/items", server.local_addr().unwrap());
    let capture = async {
        let (socket, _) = server.accept().await.unwrap();
        let mut input = BufReader::new(socket);
        let mut headers = String::new();
        while !headers.ends_with("\r\n\r\n") {
            assert_ne!(input.read_line(&mut headers).await.unwrap(), 0);
        }
        let length = headers
            .lines()
            .filter_map(|line| line.split_once(':'))
            .find(|(k, _)| k.eq_ignore_ascii_case("content-length"))
            .map_or(0, |(_, v)| v.trim().parse::<usize>().unwrap());
        let mut body = vec![0; length];
        input.read_exact(&mut body).await.unwrap();
        input.get_mut().write_all(
            b"HTTP/1.1 201 Created\r\nContent-Length: 2\r\nX-Reply: one\r\nX-Reply: two\r\nConnection: close\r\n\r\nok"
        ).await.unwrap();
        (headers, body)
    };
    let adapter = HttpExecutorAdapter::new(RequestEngine::new());
    let (result, wire) = timeout(Duration::from_secs(5), async {
        tokio::join!(adapter.execute(request), capture)
    })
    .await
    .unwrap();
    let response = result.unwrap();
    assert_eq!(response.status, 201);
    assert_eq!(response.body, b"ok");
    assert_eq!(response.body_size, 2);
    assert_eq!(
        response
            .headers
            .iter()
            .filter(|h| h.name == "x-reply")
            .count(),
        2
    );
    assert!(!response.details.contains("test-value"));
    if wire.1.len() > 1024 * 1024 {
        assert!(response.details.contains("Streamed body"));
    }
    wire
}

#[tokio::test]
async fn sends_headers_query_and_auth() {
    let mut get = request(None);
    get.headers.push(PreparedHeader {
        name: "X-Client".into(),
        value: "test-value".into(),
    });
    get.query.push(PreparedQueryParam {
        name: "q".into(),
        value: "a b".into(),
    });
    get.auth = Some(Auth::ApiKey {
        key: "key".into(),
        value: "test-value".into(),
        location: ApiKeyLocation::Query,
    });
    let (headers, _) = dispatch(get).await;
    assert!(headers.starts_with("GET /items?q=a+b&key=test-value HTTP/1.1\r\n"));
    assert!(headers.contains("\r\nx-client: test-value\r\n"));
    for (auth, expected) in [
        (
            Auth::Basic {
                username: "u".into(),
                password: "p".into(),
            },
            "authorization: Basic dTpw",
        ),
        (
            Auth::Bearer {
                token: "test-value".into(),
            },
            "authorization: Bearer test-value",
        ),
        (
            Auth::ApiKey {
                key: "X-Key".into(),
                value: "test-value".into(),
                location: ApiKeyLocation::Header,
            },
            "x-key: test-value",
        ),
    ] {
        let mut get = request(None);
        get.auth = Some(auth);
        assert!(dispatch(get).await.0.lines().any(|line| line == expected));
    }
}

#[tokio::test]
async fn sends_raw_json_form_and_multipart() {
    let raw = dispatch(request(Some(Body::Raw("hello".into())))).await;
    assert_eq!(raw.1, b"hello");
    let json = dispatch(request(Some(Body::Json(r#"{"value":42}"#.into())))).await;
    assert!(json.0.contains("content-type: application/json"));
    assert_eq!(json.1, br#"{"value":42}"#);
    let form = dispatch(request(Some(Body::Form(vec![
        FormField {
            name: "q".into(),
            value: "a b".into(),
            enabled: true,
        },
        FormField {
            name: "off".into(),
            value: "skip".into(),
            enabled: false,
        },
    ]))))
    .await;
    assert_eq!(form.1, b"q=a+b");
    let multipart = dispatch(request(Some(Body::Multipart(vec![
        MultipartField {
            name: "name".into(),
            value: MultipartValue::Text("sample".into()),
            enabled: true,
        },
        MultipartField {
            name: "off".into(),
            value: MultipartValue::File("missing".into()),
            enabled: false,
        },
    ]))))
    .await;
    assert!(multipart.0.contains("multipart/form-data; boundary="));
    assert!(
        String::from_utf8(multipart.1)
            .unwrap()
            .contains("\r\n\r\nsample\r\n")
    );
}

#[tokio::test]
async fn streams_binary_files_with_their_actual_length() {
    let file = tempfile::NamedTempFile::new().unwrap();
    for data in [vec![], vec![0xa5; 2 * 1024 * 1024 + 17]] {
        std::fs::write(file.path(), &data).unwrap();
        let mut upload = request(Some(Body::Binary(file.path().into())));
        upload.headers.push(PreparedHeader {
            name: "Content-Length".into(),
            value: "1".into(),
        });
        let (headers, received) = dispatch(upload).await;
        assert!(headers.contains(&format!("content-length: {}\r\n", data.len())));
        assert_eq!(received.len(), data.len());
        assert!(received == data);
    }
}

#[tokio::test]
async fn rejects_invalid_input_before_dispatch() {
    let adapter = HttpExecutorAdapter::new(RequestEngine::new());
    let invalid = request(None);
    let mut stream = request(None);
    stream.method = SomniaMethod::Sse;
    stream.url = "http://127.0.0.1/".into();
    let mut missing = request(Some(Body::Binary("".into())));
    missing.url = stream.url.clone();
    for req in [invalid, stream, missing] {
        assert!(matches!(
            adapter.execute(req).await,
            Err(ExecutionError::InvalidRequest(_))
        ));
    }
}
