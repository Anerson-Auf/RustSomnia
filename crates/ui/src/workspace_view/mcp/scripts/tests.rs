use super::*;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

const LIMIT: Duration = Duration::from_secs(5);

async fn fixture(listener: TcpListener) {
    for (method, result) in [
        (
            "initialize",
            json!({"protocolVersion":"2025-11-25","serverInfo":{"name":"Store","version":"1"},"capabilities":{"tools":{},"resources":{}}}),
        ),
        ("notifications/initialized", Value::Null),
        (
            "tools/list",
            json!({"tools":[{"name":"stock","inputSchema":{"type":"object"}}]}),
        ),
        (
            "resources/list",
            json!({"resources":[{"uri":"inventory://items"}]}),
        ),
        (
            "resources/templates/list",
            json!({"resourceTemplates":[{"uriTemplate":"inventory://{id}"}]}),
        ),
        (
            "tools/call",
            json!({"structuredContent":{"count":42},"isError":false}),
        ),
        ("delete", Value::Null),
    ] {
        let (mut client, _) = listener.accept().await.unwrap();
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            bytes.push(client.read_u8().await.unwrap());
            assert!(bytes.len() < 8192);
        }
        let headers = String::from_utf8(bytes).unwrap().to_ascii_lowercase();
        assert!(headers.contains(" /selected "));
        assert!(headers.contains("x-run: checked"));
        let mut body = vec![
            0;
            headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .map(|s| s.parse().unwrap())
                .unwrap_or(0)
        ];
        client.read_exact(&mut body).await.unwrap();
        let (code, body) = if method == "delete" {
            assert!(headers.starts_with("delete "));
            (204, String::new())
        } else {
            let rpc: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(rpc["method"], method);
            if method == "tools/call" {
                assert_eq!(rpc["params"]["arguments"]["sku"], "pen");
            }
            if result.is_null() {
                (202, String::new())
            } else {
                (
                    200,
                    json!({"jsonrpc":"2.0","id":rpc["id"],"result":result}).to_string(),
                )
            }
        };
        let res = format!(
            "HTTP/1.1 {code} OK\r\nMcp-Session-Id: hidden\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        client.write_all(res.as_bytes()).await.unwrap();
    }
}

#[tokio::test]
#[ignore = "Requires the verified Postman archive and RUSTSOMNIA_TEST_RUNNER"]
async fn four_hooks_share_variables_across_a_real_mcp_session() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/mcp", listener.local_addr().unwrap());
    let server = tokio::spawn(fixture(listener));
    let hooks = Hooks {
        context: ScriptContext::new(None, Some(&url), LIMIT),
        request: json!({"url":url,"headers":[],"transport":"sse"}),
        sources: [
            r#"pm.expect(pm.info.eventName).to.eql("beforeConnect")
            pm.expect(pm.response).to.be.undefined
            pm.request.url = pm.request.url.replace("/mcp","/selected")
            pm.request.headers.push({key:"X-Run",value:"checked"})
            pm.environment.set("step","before")"#
                .into(),
            r#"pm.test("catalog",()=>{
                pm.expect(pm.info.eventName).to.eql("afterConnect")
                pm.expect(pm.request.headers).to.have.lengthOf(1)
                pm.expect(pm.environment.get("step")).to.eql("before")
                pm.expect(pm.response.server.name).to.eql("Store")
                pm.expect(pm.response.tools[0].name).to.eql("stock")
                pm.expect(pm.response.resources[0].uri).to.eql("inventory://items")
                pm.expect(pm.response.resourceTemplates[0].uriTemplate).to.eql("inventory://{id}")
                pm.expect(pm.response.responseTime).to.be.at.least(0)
            })
            pm.environment.set("step","ready")"#
                .into(),
            r#"pm.expect(pm.info.eventName).to.eql("afterResponse")
            pm.expect(pm.request.method).to.eql("tools/call")
            pm.expect(pm.request.params.arguments.sku).to.eql("pen")
            pm.expect(pm.environment.get("step")).to.eql("ready")
            pm.environment.set("count",String(pm.response.result.structuredContent.count))"#
                .into(),
            r#"pm.expect(pm.info.eventName).to.eql("afterDisconnect")
            pm.expect(pm.request.url).to.match(/\/selected$/)
            pm.expect(pm.response).to.be.undefined
            pm.expect(pm.environment.get("count")).to.eql("42")"#
                .into(),
        ],
    };
    let (result, hooks, error) = execute(Some(hooks), Phase::Connect, LIMIT, |target| async move {
        target.unwrap().connect(LIMIT).await.map(Data::Connected)
    })
    .await;
    assert_eq!(error, None);
    let Data::Connected(session) = result.unwrap() else {
        panic!()
    };
    let args = r#"{"sku":"pen"}"#;
    let (result, hooks, error) = execute(
        hooks,
        Phase::Call("stock".into(), args.into()),
        LIMIT,
        |_| async { session.inspect("stock", args).await.map(Data::Reply) },
    )
    .await;
    assert!(matches!(result, Ok(Data::Reply(_))));
    assert_eq!(error, None);
    let (result, hooks, error) = execute(hooks, Phase::Disconnect, LIMIT, |_| async {
        session.close().await;
        Ok(Data::Disconnected)
    })
    .await;
    assert!(result.is_ok() && hooks.is_none());
    assert_eq!(error, None);
    tokio::time::timeout(LIMIT, server).await.unwrap().unwrap();
}

#[tokio::test]
#[ignore = "Requires the verified Postman archive and RUSTSOMNIA_TEST_RUNNER"]
async fn skip_launch_changes_and_failed_checks_stop_before_start() {
    for (script, expected) in [
        ("pm.execution.skipRequest()", "MCP connection skipped"),
        ("pm.request.command='other'", INVALID),
        ("pm.request.args.push('new')", INVALID),
        (
            "pm.test('reject',()=>pm.expect(false).to.be.true)",
            "MCP script failed",
        ),
    ] {
        let hooks = Hooks {
            context: ScriptContext::default(),
            request: json!({"transport":"stdio","command":"example","args":[],"env":{}}),
            sources: [script.into(), String::new(), String::new(), String::new()],
        };
        let (result, _, _) = execute(Some(hooks), Phase::Connect, LIMIT, |_| async {
            panic!("unexpected launch")
        })
        .await;
        assert_eq!(result.err(), Some(expected));
    }
}

#[tokio::test]
#[ignore = "Requires the verified Postman archive and RUSTSOMNIA_TEST_RUNNER"]
async fn response_hooks_observe_errors_and_keep_failed_check_replies() {
    let mut hooks = Hooks {
        context: ScriptContext::default(),
        request: json!({"transport":"stdio"}),
        sources: Default::default(),
    };
    hooks.sources[2] = r#"pm.expect(pm.response.error.kind).to.eql("timeout")
    pm.expect(pm.request.method).to.eql("prompts/get")"#
        .into();
    let (result, hooks, error) = execute(
        Some(hooks),
        Phase::Call("Prompt report".into(), "{}".into()),
        LIMIT,
        |_| async { Err("MCP timeout") },
    )
    .await;
    assert_eq!(error, None);
    assert_eq!(result.err(), Some("MCP timeout"));
    let mut hooks = hooks.unwrap();
    hooks.sources[2] = "pm.test('bad',()=>pm.expect(false).to.be.true)".into();
    let (result, _, error) = execute(
        Some(hooks),
        Phase::Call("item".into(), "{}".into()),
        LIMIT,
        |_| async { Ok(Data::Reply("{}".into())) },
    )
    .await;
    assert_eq!(error, Some("MCP script failed"));
    assert!(matches!(result, Ok(Data::Reply(_))));
}

#[test]
fn prompts_and_resources_expose_the_sent_parameters() {
    assert_eq!(
        call_request("Prompt demo", r#"{"key":"a"}"#).unwrap(),
        json!({"method":"prompts/get","params":{"name":"demo","arguments":{"key":"a"}}})
    );
    assert_eq!(
        call_request("Resource x://a", "ignored").unwrap(),
        json!({"method":"resources/read","params":{"uri":"x://a"}})
    );
}
