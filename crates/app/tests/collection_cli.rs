use std::{
    io::{Read, Write},
    net::TcpListener,
    process::{Command, Output},
    time::Duration,
};

fn run(dir: &tempfile::TempDir, origin: &str, extra: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_rustsomnia-run"));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    if !extra.contains(&"--scenario") {
        command.current_dir(dir.path()).args([
            "collection.json",
            "--origin",
            origin,
            "--timeout",
            "3",
        ]);
    } else {
        command
            .current_dir(dir.path())
            .args(["collection.json", "--origin", origin]);
    }
    command.args(extra).output().unwrap()
}

fn fixture(dir: &tempfile::TempDir, items: &str) {
    std::fs::write(
        dir.path().join("collection.json"),
        format!(r#"{{"info":{{"name":"private"}},"item":[{items}]}}"#),
    )
    .unwrap();
}

#[test]
fn javascript_requires_consent_orders_scopes_and_propagates_only_successful_values() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    let event = |phase: &str, src: &str| json!({"listen":phase,"script":{"type":"text/javascript","exec":[src]}});
    let mut doc = json!({"info":{"name":"private"},"event":[event("prerequest","pm.environment.set('stage','root')")],
        "item":[{"event":[event("prerequest","pm.environment.set('stage',pm.variables.get('stage')+'-folder')")],
        "item":[{"name":"first","request":{"method":"GET","url":"{{base_url}}/open/{{stage}}"},
            "event":[event("prerequest","pm.request.headers.upsert({key:'X-Stage',value:pm.variables.get('stage')});"),
                event("test",r#"pm.test('check private',async()=>{await Promise.resolve();pm.response.to.have.status(200);pm.expect(pm.response.json()).to.have.property('id',42);});
                pm.collectionVariables.set('order',pm.response.json().id);"#)]},
        {"name":"read","request":{"method":"GET","url":"{{base_url}}/read/{{order}}"}}]}]});
    let save = |doc: &serde_json::Value| {
        std::fs::write(dir.path().join("collection.json"), doc.to_string()).unwrap()
    };
    save(&doc);
    for args in [
        vec![],
        vec!["--allow-scripts", "--skip-postman-scripts"],
        vec!["--allow-scripts", "--concurrency", "2"],
    ] {
        assert_eq!(run(&dir, &origin, &args).status.code(), Some(2));
    }
    let mut broken = doc.clone();
    broken["item"][0]["item"][1]["event"] = json!([event("test", "const x = ;")]);
    save(&broken);
    assert_eq!(
        run(&dir, &origin, &["--allow-scripts"]).status.code(),
        Some(2)
    );
    assert!(socket.accept().is_err());
    let server = std::thread::spawn(move || {
        let deadline = std::time::Instant::now() + Duration::from_secs(25);
        let mut paths = Vec::new();
        while std::time::Instant::now() < deadline && paths.len() < 3 {
            let Ok((mut stream, _)) = socket.accept() else {
                std::thread::sleep(Duration::from_millis(10));
                continue;
            };
            // Windows can inherit the nonblocking listener mode on accept.
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = std::io::BufReader::new(&stream);
            let mut raw = String::new();
            while !raw.ends_with("\r\n\r\n") {
                if std::io::BufRead::read_line(&mut reader, &mut raw).unwrap() == 0 {
                    break;
                }
            }
            if raw.starts_with("GET /open/") {
                assert!(raw.to_lowercase().contains("x-stage: root-folder"));
            }
            paths.push(raw.split_whitespace().nth(1).unwrap().to_string());
            stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\nConnection: close\r\n\r\n{\"id\":42}",
                )
                .unwrap();
        }
        paths
    });
    save(&doc);
    let pass = run(&dir, &origin, &["--allow-scripts", "--junit", "pass.xml"]);
    assert_eq!(pass.status.code(), Some(0), "{pass:?}");
    doc["item"][0]["item"][0]["event"][1] = event(
        "test",
        "pm.test('private',()=>pm.response.to.have.status(418));",
    );
    save(&doc);
    let fail = run(&dir, &origin, &["--allow-scripts", "--junit", "fail.xml"]);
    assert_eq!(fail.status.code(), Some(1), "{fail:?}");
    assert_eq!(
        server.join().unwrap(),
        ["/open/root-folder", "/read/42", "/open/root-folder"]
    );
    let xml = std::fs::read_to_string(dir.path().join("fail.xml")).unwrap();
    assert!(
        xml.contains("After-response JavaScript failed")
            && xml.contains("skipped=\"1\"")
            && !xml.contains("private"),
        "{xml}"
    );
}

#[test]
fn scripts_cannot_override_the_origin_or_run_disallowed_code_before_dispatch() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    fixture(
        &dir,
        r#"{"request":{"method":"GET","url":"{{base_url}}/orders"}}"#,
    );
    for before in [
        "pm.environment.set('base_url','http://other.invalid')",
        "pm.request.headers.upsert({key:'Host',value:'other.invalid'})",
        "while(true){}",
        "require('fs')",
        "await import('std')",
        "throw Error('private')",
    ] {
        std::fs::write(
            dir.path().join("js.json"),
            json!([{"javascript":{"before":before}}]).to_string(),
        )
        .unwrap();
        assert_eq!(
            run(&dir, &origin, &["--checks", "js.json"]).status.code(),
            Some(2)
        );
        let out = run(&dir, &origin, &["--checks", "js.json", "--allow-scripts"]);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert!(!String::from_utf8_lossy(&out.stderr).contains("private"));
        assert!(socket.accept().is_err());
    }
}

#[test]
fn command_checks_origin_and_writes_before_the_first_send() {
    let dir = tempfile::tempdir().unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    socket.set_nonblocking(true).unwrap();
    for invalid in [
        r#"{"method":"POST","url":"{{base_url}}/update"}"#,
        r#"{"method":"GET","url":"https://other.invalid/private"}"#,
        r#"{"method":"GET","url":"{{base_url}}","header":[{"key":"Host","value":"other.invalid"}]}"#,
    ] {
        fixture(
            &dir,
            &format!(
                r#"{{"request":{{"method":"GET","url":"{{{{base_url}}}}/first"}}}},{{"request":{invalid}}}"#
            ),
        );
        let out = run(&dir, &origin, &[]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert_eq!(
            socket.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[test]
fn postman_scripts_require_consent_and_remain_visible_in_junit() {
    let dir = tempfile::tempdir().unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    socket.set_nonblocking(true).unwrap();
    let request = serde_json::json!({"request":{"method":"GET","url":"{{base_url}}/status"}});
    let mut collection = serde_json::json!({"info":{"name":"private"},"item":[{"item":[request]}]});
    for path in ["", "/item/0", "/item/0/item/0"] {
        collection.pointer_mut(path).unwrap()["event"] = serde_json::json!([
            {"listen":"test","script":{"exec":["pm.response.to.have.status(418); /* private */"]}},
            {"listen":"prerequest","script":{"exec":"private"}},
            {"disabled":true,"script":{"exec":"private"}},
            {"script":{"exec":[" "]}}
        ]);
        std::fs::write(dir.path().join("collection.json"), collection.to_string()).unwrap();
        let out = run(&dir, &origin, &[]);
        assert_eq!(out.status.code(), Some(2));
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(error.contains("--skip-postman-scripts") && !error.contains("private"));
        assert_eq!(
            socket.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        if path != "/item/0/item/0" {
            collection.pointer_mut(path).unwrap()["event"] = serde_json::json!([]);
        }
    }
    socket.set_nonblocking(false).unwrap();
    let server = std::thread::spawn(move || {
        let (mut client, _) = socket.accept().unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        client.read(&mut [0; 4096]).unwrap();
        client
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .unwrap();
    });
    let out = run(
        &dir,
        &origin,
        &["--skip-postman-scripts", "--junit", "result.xml"],
    );
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    server.join().unwrap();
    let xml = std::fs::read_to_string(dir.path().join("result.xml")).unwrap();
    assert!(xml.contains("tests=\"3\" failures=\"0\" skipped=\"2\""));
    assert_eq!(xml.matches("<skipped ").count(), 2);
    assert!(xml.contains("request test /item/0/item/0/event/0"));
    assert!(xml.contains("request prerequest /item/0/item/0/event/1"));
    assert!(!xml.contains("private"));
    assert!(String::from_utf8_lossy(&out.stderr).contains("Skipped 2"));
}

#[test]
fn actions_require_opt_in_and_only_publish_successful_responses() {
    let dir = tempfile::tempdir().unwrap();
    fixture(
        &dir,
        r#"{"request":{"method":"GET","url":"{{base_url}}/job/{{hook_key}}"}},{"request":{"method":"GET","url":"{{base_url}}/poll/{{hook_trace}}"}}"#,
    );
    std::fs::write(dir.path().join("checks.json"),r#"[{"rules":{"actions":{"before":{"hook_key":"uuid"},"after":{"hook_trace":"request_id"}}}},{}]"#).unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    socket.set_nonblocking(true).unwrap();
    let denied = run(&dir, &origin, &["--checks", "checks.json"]);
    assert_eq!(denied.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&denied.stderr).contains("--allow-actions"));
    assert_eq!(
        socket.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    let server = std::thread::spawn(move || {
        for i in 0..2 {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            let mut s = loop {
                if let Ok((s, _)) = socket.accept() {
                    break s;
                }
                assert!(std::time::Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5))
            };
            s.set_nonblocking(false).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut line = String::new();
            while !line.ends_with("\r\n\r\n") {
                let mut byte = [0];
                s.read_exact(&mut byte).unwrap();
                line.push(byte[0] as char);
                assert!(line.len() < 8192)
            }
            if i == 0 {
                let key = line
                    .strip_prefix("GET /job/")
                    .unwrap()
                    .split(' ')
                    .next()
                    .unwrap();
                assert_eq!(key.len(), 36);
            } else {
                assert!(line.starts_with("GET /poll/mock-private "));
            }
            s.write_all(b"HTTP/1.1 200 OK\r\nX-Request-ID: mock-private\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
        }
    });
    let ok = run(
        &dir,
        &origin,
        &[
            "--allow-actions",
            "--checks",
            "checks.json",
            "--junit",
            "result.xml",
        ],
    );
    assert!(ok.status.success(), "{ok:?}");
    server.join().unwrap();
    assert!(
        !std::fs::read_to_string(dir.path().join("result.xml"))
            .unwrap()
            .contains("mock-private")
    );
}

#[test]
fn portable_scenario_uses_paths_in_file_order_for_every_row() {
    let dir = tempfile::tempdir().unwrap();
    let a =
        r#"{"name":"first","request":{"method":"GET","url":"{{base_url}}/one/{{row.region}}"}}"#;
    let b =
        r#"{"name":"second","request":{"method":"GET","url":"{{base_url}}/two/{{row.region}}"}}"#;
    let path = dir.path().join("scenario.json");
    std::fs::write(
        &path,
        r#"{
      "name":"regional","timeout_seconds":3,
      "steps":[
        {"request":{"path":["private","second"],"method":"GET"},"checks":{"status":201}},
        {"request":{"path":["private","first"],"method":"GET"},"checks":{"status":200}}
      ],
      "data":{"columns":["region"],"rows":[["a"],["b"]]}
    }"#,
    )
    .unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    socket.set_nonblocking(true).unwrap();
    let args = ["--scenario", "scenario.json", "--junit", "result.xml"];
    for invalid in [a.to_owned(), format!("{a},{b},{b}")] {
        fixture(&dir, &invalid);
        let result = run(&dir, &origin, &args);
        assert_eq!(result.status.code(), Some(2), "{result:?}");
        assert_eq!(
            socket.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        )
    }
    let server = std::thread::spawn(move || {
        for expected in ["/two/a", "/one/a", "/two/b", "/one/b"]
            .into_iter()
            .cycle()
            .take(8)
        {
            let start = std::time::Instant::now();
            let mut s = loop {
                if let Ok((s, _)) = socket.accept() {
                    break s;
                }
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(5))
            };
            s.set_nonblocking(false).unwrap();
            s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                s.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
                assert!(request.len() < 8192)
            }
            assert!(request.starts_with(format!("GET {expected} ").as_bytes()));
            let status = if expected.starts_with("/two") {
                201
            } else {
                200
            };
            write!(
                s,
                "HTTP/1.1 {status} OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        }
    });
    for (i, items) in [format!("{a},{b}"), format!("{b},{a}")]
        .into_iter()
        .enumerate()
    {
        let file = format!("case-{i}.xml");
        let args = ["--scenario", "scenario.json", "--junit", &file];
        fixture(&dir, &items);
        let out = run(&dir, &origin, &args);
        assert!(out.status.success(), "{out:?}");
        let xml = std::fs::read_to_string(dir.path().join(file)).unwrap();
        assert!(xml.contains("tests=\"4\""));
    }
    server.join().unwrap()
}

#[test]
fn actual_http_success_failure_and_redacted_junit() {
    let dir = tempfile::tempdir().unwrap();
    fixture(
        &dir,
        r#"{"name":"private","request":{"method":"POST","url":"{{base_url}}/item/{{id}}","header":[{"key":"X-Input","value":"{{key}}"}]}}"#,
    );
    std::fs::write(
        dir.path().join("vars.json"),
        r#"{"key":"private","id":"42"}"#,
    )
    .unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for code in [201, 409] {
            let (mut client, _) = socket.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = std::io::BufReader::new(&mut client);
            let mut req = vec![];
            while !req.ends_with(b"\r\n\r\n") {
                let mut b = [0];
                reader.read_exact(&mut b).unwrap();
                req.push(b[0]);
                assert!(req.len() < 8192);
            }
            let req = String::from_utf8(req).unwrap().to_lowercase();
            assert!(req.starts_with("post /item/42 "));
            assert!(req.contains("x-input: private"));
            write!(client,"HTTP/1.1 {code} Test\r\nContent-Type: application/json\r\nContent-Length: 9\r\nConnection: close\r\n\r\n\"private\"").unwrap();
        }
    });
    for (name, expected) in [("ok.xml", 0), ("failure.xml", 1)] {
        let out = run(
            &dir,
            &origin,
            &[
                "--allow-writes",
                "--status",
                "201",
                "--content-type",
                "application/json",
                "--env-file",
                "vars.json",
                "--junit",
                name,
            ],
        );
        assert_eq!(out.status.code(), Some(expected), "{out:?}");
        let xml = std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert!(xml.contains(&format!("failures=\"{expected}\"")));
        assert_eq!(xml.contains("HTTP 409"), expected == 1);
        for s in [
            &xml,
            String::from_utf8_lossy(&out.stdout).as_ref(),
            String::from_utf8_lossy(&out.stderr).as_ref(),
        ] {
            assert!(!s.contains("private") && !s.contains("/item") && !s.contains(&origin));
        }
    }
    server.join().unwrap();
}
#[test]
fn cli_passes_output_and_skips_failed_dependencies() {
    let dir = tempfile::tempdir().unwrap();
    fixture(
        &dir,
        r#"{"request":{"method":"POST","url":"{{base_url}}/orders"}},{"request":{"method":"GET","url":"{{base_url}}/orders/{{order_id}}?n={{count}}"}}"#,
    );
    std::fs::write(dir.path().join("checks.json"),r#"[{"status":201,"rules":{"schema":{"type":"object","required":["count"]},"numbers":[{"pointer":"/count","min":1,"max":5}],"captures":{"order_id":"/id","count":"/count"}}},{"status":200,"pointer":"/id","expected":"{{order_id}}"}]"#).unwrap();
    std::fs::write(dir.path().join("vars.json"), r#"{"order_id":"stale"}"#).unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    socket.set_nonblocking(true).unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for (verb, status, body) in [
            ("POST /orders ", 201, r#"{"id":"sample-123","count":3}"#),
            ("GET /orders/sample-123?n=3 ", 200, r#"{"id":"sample-123"}"#),
            ("POST /orders ", 201, "{}"),
            ("POST /orders ", 201, r#"{"count":2}"#),
            ("POST /orders ", 409, r#"{"id":"sample-123","count":3}"#),
        ] {
            let start = std::time::Instant::now();
            let mut socket = loop {
                match socket.accept() {
                    Ok((c, _)) => break c,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && start.elapsed() < Duration::from_secs(12) =>
                    {
                        std::thread::sleep(Duration::from_millis(10))
                    }
                    _ => panic!("Missing step"),
                }
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut buf = Vec::new();
            while !buf.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                buf.push(byte[0]);
                assert!(buf.len() < 8192);
            }
            assert!(buf.starts_with(verb.as_bytes()));
            write!(socket,"HTTP/1.1 {status} Test\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    for (name, expected) in [
        ("ok.xml", 0),
        ("schema.xml", 1),
        ("skip.xml", 1),
        ("status.xml", 1),
    ] {
        let out = run(
            &dir,
            &origin,
            &[
                "--allow-writes",
                "--checks",
                "checks.json",
                "--env-file",
                "vars.json",
                "--junit",
                name,
            ],
        );
        assert_eq!(out.status.code(), Some(expected), "{out:?}");
        let xml = std::fs::read_to_string(dir.path().join(name)).unwrap();
        assert_eq!(xml.contains("<skipped "), expected == 1);
        assert_eq!(xml.contains("JSON Schema mismatch"), name == "schema.xml");
        assert_eq!(xml.contains("JSON field missing"), name == "skip.xml");
        assert_eq!(
            xml.contains("Expected HTTP 201, received HTTP 409"),
            name == "status.xml"
        );
        assert!(!xml.contains("sample-123") && !xml.contains("stale"));
    }
    server.join().unwrap();
}

#[test]
fn checks_use_the_complete_document_beyond_the_runner_preview() {
    let dir = tempfile::tempdir().unwrap();
    fixture(
        &dir,
        r#"{"request":{"method":"GET","url":"{{base_url}}/data"}}"#,
    );
    std::fs::write(
        dir.path().join("checks.json"),
        r#"[{"pointer":"/id","expected":"ok"}]"#,
    )
    .unwrap();
    for size in [32768, 32769, 131072, 524288, 524289] {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", socket.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut client, _) = socket.accept().unwrap();
            client
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let n = client.read(&mut [0; 4096]).unwrap();
            assert!(n > 0);
            let mut body = br#"{"id":"ok"}"#.to_vec();
            body.resize(size, b' ');
            write!(client, "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\n\r\n").unwrap();
            client.write_all(&body).unwrap();
        });
        let file = format!("{size}.xml");
        let out = run(
            &dir,
            &origin,
            &["--checks", "checks.json", "--junit", &file],
        );
        assert_eq!(out.status.code(), Some(i32::from(size > 524288)), "{out:?}");
        server.join().unwrap();
        let xml = std::fs::read_to_string(dir.path().join(file)).unwrap();
        assert_eq!(
            xml.contains("JSON check blocked by body limit"),
            size > 524288
        );
    }
}

#[test]
fn cli_checks_are_validated_before_the_first_request() {
    let dir = tempfile::tempdir().unwrap();
    let socket = TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", socket.local_addr().unwrap());
    socket.set_nonblocking(true).unwrap();
    for (second, rules) in [
        ("{{base_url}}/orders", r#"[{"bad":1},{}]"#),
        ("{{base_url}}/orders", r#"[{}]"#),
        (
            "{{base_url}}/orders",
            r#"[{"pointer":"/id","capture":"base_url"},{}]"#,
        ),
        (
            "{{base_url}}.{{server}}/orders",
            r#"[{"pointer":"/id","capture":"server"},{}]"#,
        ),
        (
            "{{base_url}}/orders",
            r#"[{"pointer":"/id","expected":"{{id}}"},{"pointer":"/id","capture":"id"}]"#,
        ),
    ] {
        fixture(
            &dir,
            &format!(
                r#"{{"request":{{"method":"GET","url":"{{{{base_url}}}}/first"}}}},{{"request":{{"method":"GET","url":"{second}"}}}}"#
            ),
        );
        std::fs::write(dir.path().join("rules.json"), rules).unwrap();
        let out = run(&dir, &origin, &["--checks", "rules.json"]);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert_eq!(
            socket.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}
