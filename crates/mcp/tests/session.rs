use insomnia_mcp::Session;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

async fn server(listener: TcpListener, oauth: bool) {
    for step in 1..=6 {
        let (mut client, _) = listener.accept().await.unwrap();
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            bytes.push(client.read_u8().await.unwrap());
            assert!(bytes.len() < 8192);
        }
        let headers = String::from_utf8(bytes).unwrap().to_ascii_lowercase();
        let mut body = vec![
            0;
            headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .map(|s| s.parse().unwrap())
                .unwrap_or(0)
        ];
        client.read_exact(&mut body).await.unwrap();
        let input: Value = serde_json::from_slice(&body).unwrap_or_default();
        assert!(!headers.contains("cookie:"));
        assert_eq!(headers.contains("authorization: bearer test-only"), oauth);
        assert_eq!(headers.contains("authorization:"), oauth);
        if step != 1 {
            assert!(
                headers.contains("mcp-session-id: fixture")
                    && headers.contains("mcp-protocol-version: 2025-06-18")
            );
        }
        let mut code = 200;
        let mut kind = "application/json";
        let mut extra = "";
        let reply = match step {
            1 => {
                assert_eq!(input["method"], "initialize");
                extra = "Mcp-Session-Id: fixture\r\n";
                json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"Store","version":"1"}}}).to_string()
            }
            2 => {
                assert_eq!(input["method"], "notifications/initialized");
                assert!(input.get("id").is_none());
                code = 202;
                String::new()
            }
            3 => {
                assert_eq!(input["method"], "tools/list");
                json!({"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"stock","inputSchema":{"type":"object","properties":{"sku":{"type":"string"}}}}],"nextCursor":"p2"}}).to_string()
            }
            4 => {
                assert_eq!(input["params"]["cursor"], "p2");
                json!({"jsonrpc":"2.0","id":3,"result":{"tools":[{"name":"order","inputSchema":{"type":"object"}}]}}).to_string()
            }
            5 => {
                assert_eq!(input["method"], "tools/call");
                assert_eq!(
                    input["params"],
                    json!({"name":"stock","arguments":{"sku":"PEN"}})
                );
                kind = "text/event-stream";
                format!(
                    "event: message\ndata: {}\n\n",
                    json!({"id":4,"jsonrpc":"2.0","result":{"content":[{"type":"text","text":"42 units"}]}})
                )
            }
            _ => {
                assert!(headers.starts_with("delete /mcp "));
                code = 204;
                String::new()
            }
        };
        let res = format!(
            "HTTP/1.1 {code} OK\r\n{extra}Content-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{reply}",
            reply.len()
        );
        client.write_all(res.as_bytes()).await.unwrap();
    }
}

#[tokio::test]
async fn oauth_is_opt_in_origin_pinned_and_hidden_from_activity() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let addr = format!("{origin}/mcp");
    let limit = Duration::from_secs(5);
    assert!(
        Session::connect_oauth(&addr, limit, "https://other.invalid", || async {
            panic!("invalid origin reached token provider")
        })
        .await
        .is_err()
    );
    let fixture = tokio::spawn(server(listener, true));
    let session =
        Session::connect_oauth(&addr, limit, &origin, || async { Ok("test-only".into()) })
            .await
            .unwrap();
    session.call("stock", r#"{"sku":"PEN"}"#).await.unwrap();
    let log = session.activity();
    assert!(log.contains("tools/call") && !log.contains("PEN") && !log.contains("test-only"));
    session.close().await;
    tokio::time::timeout(limit, fixture).await.unwrap().unwrap();
}

#[tokio::test]
async fn initialize_page_inspect_call_and_close() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}/mcp", listener.local_addr().unwrap());
    let fixture = tokio::spawn(server(listener, false));
    let session = Session::connect(&addr, Duration::from_secs(5))
        .await
        .unwrap();
    assert_eq!(session.tools().collect::<Vec<_>>(), ["order", "stock"]);
    assert!(session.definition("stock").unwrap().contains("sku"));
    assert!(session.call("missing", "{}").await.is_err());
    assert!(session.call("stock", "[]").await.is_err());
    assert!(
        session
            .call("stock", r#"{"sku":"PEN"}"#)
            .await
            .unwrap()
            .contains("42 units")
    );
    session.close().await;
    tokio::time::timeout(Duration::from_secs(3), fixture)
        .await
        .unwrap()
        .unwrap();
}
