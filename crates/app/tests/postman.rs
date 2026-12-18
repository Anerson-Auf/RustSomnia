use serde_json::{Value, json};
use std::io::{BufRead, Write};
use std::net::TcpListener;
use std::process::Command;
use std::time::{Duration, Instant};

fn event(phase: &str, src: &str) -> Value {
    json!({"listen":phase,"script":{"exec":[src]}})
}

#[test]
fn runs_a_mirror_offline_and_rejects_mismatched_bindings() {
    let run = Run::new();
    let server = run.server(1);
    let mut doc = json!({"binding":{"collection":"c","environment":"e","globals":null,"region":"us","packages":{}},
        "resources":{"collection":{"info":{"name":"Store","_postman_id":"c"},"item":[
            {"id":"a","name":"read","request":{"method":"GET","url":"{{base_url}}/{{tier}}"}}]},
            "environment":{"name":"Dev","values":[{"key":"tier","value":"demo"}]}}});
    for expected in [0, 2] {
        std::fs::write(run.dir.path().join("mirror.json"), doc.to_string()).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustsomnia-run"));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let output = cmd
            .current_dir(run.dir.path())
            .env_remove("POSTMAN_API_KEY")
            .args(["--postman-local", "mirror.json", "--origin", &run.origin])
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(expected), "{output:?}");
        doc["binding"]["collection"] = json!("other");
    }
    assert!(server.join().unwrap()[0].starts_with("GET /demo "));
}

struct Run {
    dir: tempfile::TempDir,
    listener: TcpListener,
    origin: String,
}

impl Run {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        Self {
            dir: tempfile::tempdir().unwrap(),
            listener,
            origin,
        }
    }
    fn run(&self, doc: Value, args: &[&str], expected: i32) -> String {
        std::fs::write(self.dir.path().join("collection.json"), doc.to_string()).unwrap();
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustsomnia-run"));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let output = cmd
            .env("RUSTSOMNIA_TEST_VAULT_VALUE", "fixture-only")
            .current_dir(self.dir.path())
            .args([
                "collection.json",
                "--origin",
                &self.origin,
                "--allow-scripts",
                "--timeout",
                "3",
            ])
            .args(args)
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(expected), "{output:?}");
        String::from_utf8(output.stdout).unwrap()
    }
    fn server(&self, count: usize) -> std::thread::JoinHandle<Vec<String>> {
        let listener = self.listener.try_clone().unwrap();
        std::thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(25);
            let mut requests = vec![];
            while requests.len() < count && Instant::now() < deadline {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = std::io::BufReader::new(&stream);
                let mut raw = String::new();
                while !raw.ends_with("\r\n\r\n") {
                    assert!(reader.read_line(&mut raw).unwrap() > 0);
                }
                requests.push(raw);
                stream
                    .write_all(
                        concat!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n",
                            "Set-Cookie: id=cookie; Path=/\r\nContent-Length: 9\r\n",
                            "Connection: close\r\n\r\n{\"id\":42}"
                        )
                        .as_bytes(),
                    )
                    .unwrap();
            }
            requests
        })
    }
}

#[test]
#[ignore = "Requires the pinned sandbox and visualizer bundles. See docs/javascript.md"]
fn visualizer_renders_templates_and_local_scripts_without_active_content() {
    let run = Run::new();
    let server = run.server(2);
    let after = r#"
        const tpl = '<table>{{#each rows}}<tr><td>{{name}}</td></tr>{{/each}}</table>' +
            '<p id="result" onclick="bad()">pending</p><img src="https://invalid/">' +
            '<script>pm.getData((err,data)=>{document.getElementById("result").textContent="Order "+data.id})</script>' +
            '{{{untrusted}}}';
        pm.visualizer.set(tpl, {
            id: pm.response.json().id, rows: [{name:"Tea & coffee"}],
            untrusted:'<script>throw Error("data became code")</script>'
        });
    "#;
    let doc = json!({"info":{"name":"Store"},"item":[
        {"name":"Inspect","request":{"method":"GET","url":"{{base_url}}/one"},
            "event":[event("test",after)]},
        {"name":"Clear","request":{"method":"GET","url":"{{base_url}}/two"},
            "event":[event("test","pm.visualizer.set('<b>gone</b>', {});pm.visualizer.clear()")]}
    ]});
    run.run(
        doc.clone(),
        &["--visualizer", "view.html", "--junit", "result.xml"],
        0,
    );
    assert_eq!(server.join().unwrap().len(), 2);
    let path = run.dir.path().join("view.html");
    let file = std::fs::read_to_string(&path).unwrap();
    assert!(
        file.contains("default-src 'none'") && file.contains("<td>Tea &amp; coffee</td>"),
        "{file}"
    );
    assert!(file.contains("<p>Order 42</p>"), "{file}");
    for blocked in [
        "gone",
        "<script",
        "<img",
        "onclick",
        "pending",
        "https://invalid",
    ] {
        assert!(!file.contains(blocked), "{file}");
    }
    assert!(
        !std::fs::read_to_string(run.dir.path().join("result.xml"))
            .unwrap()
            .contains("Order 42")
    );
    run.run(doc, &["--visualizer", "view.html"], 2);
    assert_eq!(file, std::fs::read_to_string(path).unwrap());
}

#[tokio::test]
#[ignore = "Requires the verified Postman and HTML archives"]
async fn live_html_requires_the_private_link_and_preserves_handler_state() {
    use std::process::Stdio;
    use tokio::{
        io::{AsyncBufReadExt, BufReader},
        time::timeout,
    };
    let run = Run::new();
    let server = run.server(2);
    let script = r#"pm.visualizer.set('<p id="count"></p><button>Increment</button><script>pm.getData((err,data)=>{let n=data.n;const p=document.querySelector("p");p.textContent=n;document.querySelector("button").addEventListener("click",()=>p.textContent=++n)})</script>', {n:pm.response.json().id})"#;
    let doc = json!({"info":{"name":"Store"},"item":[
        {"name":"live","request":{"method":"GET","url":"{{base_url}}/one"},"event":[event("test",script)]},
        {"name":"static","request":{"method":"GET","url":"{{base_url}}/two"},"event":[event("test","pm.visualizer.set('<b>snapshot</b>',{})")]}
    ]});
    std::fs::write(run.dir.path().join("live.json"), doc.to_string()).unwrap();
    let mut cmd = tokio::process::Command::new(env!("CARGO_BIN_EXE_rustsomnia-run"));
    #[cfg(windows)]
    cmd.creation_flags(0x08000000);
    let mut child = cmd
        .current_dir(run.dir.path())
        .args([
            "live.json",
            "--origin",
            &run.origin,
            "--allow-scripts",
            "--live-html",
        ])
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let link = timeout(Duration::from_secs(30), async {
        while let Some(line) = lines.next_line().await.unwrap() {
            if let Some(link) = line.strip_prefix("Private preview  ") {
                return link.to_owned();
            }
        }
        panic!("no private link");
    })
    .await
    .unwrap();
    let (url, key) = link.split_once("/#").unwrap();
    assert!(url.starts_with("http://127.0.0.1:"));
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(8))
        .build()
        .unwrap();
    let page = client.get(url).send().await.unwrap();
    assert!(
        page.headers()["content-security-policy"]
            .to_str()
            .unwrap()
            .contains("script-src 'sha256-")
    );
    let page = page.text().await.unwrap();
    assert!(!page.contains(key) && !page.contains("Increment") && !page.contains("pm.getData"));
    let post = |data: Value| {
        client
            .post(url)
            .header("content-type", "application/json")
            .body(data.to_string())
    };
    let first = json!({"index":0});
    for denied in [
        post(first.clone()).header("origin", url),
        post(first.clone())
            .header("origin", "http://example.invalid")
            .header("x-rustsomnia", key),
        post(first.clone())
            .header("origin", url)
            .header("x-rustsomnia", key)
            .header("Host", "example.invalid"),
    ] {
        assert_eq!(denied.send().await.unwrap().status(), 403);
    }
    let request = |body: Value| post(body).header("origin", url).header("x-rustsomnia", key);
    for (body, expected) in [
        (first, "42"),
        (json!({"index":0,"id":1}), "43"),
        (json!({"index":0,"id":1}), "44"),
        (json!({"index":1}), "snapshot"),
        (json!({"index":0}), "42"),
    ] {
        let reply = request(body).send().await.unwrap();
        assert_eq!(reply.status(), 200);
        let value: Value = serde_json::from_slice(&reply.bytes().await.unwrap()).unwrap();
        assert_eq!(value["total"], 2);
        let html = value["frame"]["html"].as_str().unwrap();
        assert!(
            html.contains(expected) && !html.contains("<script"),
            "{html}"
        );
    }
    assert_eq!(
        request(json!({"index":0,"close":true}))
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert!(
        timeout(Duration::from_secs(3), child.wait())
            .await
            .unwrap()
            .unwrap()
            .success()
    );
    assert_eq!(server.join().unwrap().len(), 2);
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn global_precedence_team_packages_and_vault_are_scoped() {
    let run = Run::new();
    let server = run.server(1);
    for (name, file) in [
        (
            "globals.json",
            json!({"values":[{"key":"tier","value":"global"},{"key":"shop","value":"42"}]}),
        ),
        ("environment.json", json!({"tier":"local"})),
        (
            "packages.json",
            json!({"@shop/price":"exports.total=n=>n+1"}),
        ),
    ] {
        std::fs::write(run.dir.path().join(name), file.to_string()).unwrap();
    }
    let doc = json!({"info":{"name":"Store"},"item":[
        {"name":"Inspect","request":{"method":"GET","url":"{{base_url}}/{{shop}}/{{tier}}"},
            "event":[event("prerequest",r#"
                pm.expect(pm.globals.get("tier")).to.eql("global")
                pm.expect(pm.environment.has("shop")).to.be.false
                pm.expect(pm.variables.get("tier")).to.eql("local")
                pm.expect(pm.require("@shop/price").total(3)).to.eql(4)
                pm.expect(await pm.vault.get("demo")).to.eql("fixture-only")
                await pm.vault.unset("demo")
            "#),event("test","pm.expect(await pm.vault.get('demo')).to.be.undefined")]}
    ]});
    run.run(
        doc,
        &[
            "--env-file",
            "environment.json",
            "--postman-globals",
            "globals.json",
            "--vault-env",
            "demo=RUSTSOMNIA_TEST_VAULT_VALUE",
            "--postman-packages",
            "packages.json",
        ],
        0,
    );
    let req = &server.join().unwrap()[0];
    assert!(req.starts_with("GET /42/local "));
    assert!(!req.contains("fixture-only"));
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn cookies_are_shared_by_the_script_jar_and_http_client() {
    let run = Run::new();
    let server = run.server(4);
    let doc = json!({"info":{"name":"Store"},"item":[
        {"name":"Start","request":{"method":"GET","url":"{{base_url}}/one"},
         "event":[event("prerequest",r#"
            const jar=pm.cookies.jar(), url=pm.variables.get('base_url')
            await new Promise((ok,fail)=>jar.set(url,'session','local',err=>err?fail(err):ok()))
            await pm.sendRequest(url+'/aux')
            await new Promise((ok,fail)=>jar.get(url,'id',(err,value)=>err||value!=='cookie'?fail(Error()):ok()))
         "#),event("test",r#"
            pm.expect(pm.cookies.get('session')).to.equal('local')
            pm.expect(pm.cookies.get('id')).to.equal('cookie')
         "#)]},
        {"name":"Read","request":{"method":"GET","url":"{{base_url}}/two"},
         "event":[event("prerequest",r#"
            const jar=pm.cookies.jar(), url=pm.variables.get('base_url')
            pm.expect(pm.cookies.has('session')).to.be.true
            await new Promise((ok,fail)=>jar.unset(url,'session',err=>err?fail(err):ok()))
         "#),event("test",r#"
            pm.expect(pm.cookies.has('session')).to.be.false
            const jar=pm.cookies.jar(), url=pm.variables.get('base_url')
            await new Promise((ok,fail)=>jar.clear(url,err=>err?fail(err):ok()))
         "#)]},
        {"name":"End","request":{"method":"GET","url":"{{base_url}}/three"}}
    ]});
    run.run(doc, &[], 0);
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 4);
    assert!(requests[0].contains("session=local"));
    assert!(requests[1].contains("session=local") && requests[1].contains("id=cookie"));
    assert!(!requests[2].contains("session=local") && requests[2].contains("id=cookie"));
    assert!(!requests[3].to_ascii_lowercase().contains("cookie:"));
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn exposes_the_exact_bytes_on_direct_and_scripted_responses() {
    let run = Run::new();
    let listener = run.listener.try_clone().unwrap();
    let server = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(15);
        for _ in 0..3 {
            let mut socket = loop {
                assert!(Instant::now() < deadline);
                if let Ok((socket, _)) = listener.accept() {
                    break socket;
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = std::io::BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0)
            }
            socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: 4\r\nConnection: close\r\n\r\n\0\xffA\x02").unwrap();
        }
    });
    let doc = json!({"info":{"name":"Files"},"item":[
        {"name":"Direct","request":{"method":"GET","url":"{{base_url}}/raw"},"event":[
            event("prerequest",r#"
                const first = await pm.sendRequest('{{base_url}}/inline')
                pm.expect(first.stream[1]).to.eql(255)
                const second = await pm.execution.runRequest('nested')
                pm.expect(second.stream.toString('hex')).to.eql('00ff4102')
            "#),
            event("test",r#"
                pm.expect(pm.response.stream.toString('hex')).to.eql('00ff4102')
                pm.expect(pm.response.responseSize).to.eql(4)
                pm.execution.setNextRequest(null)
            "#)
        ]},
        {"id":"nested","name":"Nested","request":{"method":"GET","url":"{{base_url}}/nested"},
            "event":[event("test","pm.expect(pm.response.stream.length).to.eql(4)")]}
    ]});
    run.run(doc, &[], 0);
    server.join().unwrap();
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn edits_structured_parameters_and_auth_once_without_sending_disabled_values() {
    let run = Run::new();
    let server = run.server(1);
    let doc = json!({"info":{"name":"Browse"},"item":[{"name":"Page","request":{
        "method":"GET",
        "url":{"raw":"{{base_url}}/find?term=old&remove=yes","query":[
            {"key":"term","value":"old"},{"key":"remove","value":"yes"},
            {"key":"omit","value":"disabled","disabled":true},
            {"key":"repeat","value":"one"},{"key":"repeat","value":"two"}
        ]},
        "auth":{"type":"bearer","bearer":[{"key":"token","value":"first"}]}
    },"event":[event("prerequest",r#"
        pm.expect(pm.request.url.query.get('term')).to.eql('old')
        pm.request.url.query.upsert({key:'term',value:'a+b & c'})
        pm.request.url.query.remove('remove')
        pm.request.url.addQueryParams('page=3')
        pm.request.auth.parameters().upsert({key:'token',value:'second'})
    "#),event("test",r#"
        pm.expect(pm.request.url.query.get('term')).to.eql('a+b & c')
        pm.expect(pm.request.url.query.get('page')).to.eql('3')
        pm.expect(pm.request.auth.parameters().get('token')).to.eql('second')
    "#)]}]});
    run.run(doc, &[], 0);
    let requests = server.join().unwrap();
    assert!(
        requests[0].starts_with("GET /find?term=a%2Bb+%26+c&repeat=one&repeat=two&page=3 "),
        "{}",
        requests[0]
    );
    assert!(
        requests[0]
            .to_ascii_lowercase()
            .contains("authorization: bearer second")
    );
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn auth_edits_cannot_override_the_destination_or_framing() {
    let run = Run::new();
    for header in ["Host", "Content-Length", "Transfer-Encoding", "{{name}}"] {
        let doc = json!({"info":{"name":"Browse"},"item":[{"name":"Page","request":{
            "method":"GET","url":"{{base_url}}/items",
            "auth":{"type":"apikey","apikey":[{"key":"key","value":"X-Test"},{"key":"value","value":"example"},{"key":"in","value":"header"}]}
        },"event":[event("prerequest",&format!("pm.request.auth.parameters().upsert({{key:'key',value:'{header}'}})"))]}]});
        run.run(doc, &[], 1);
        assert!(run.listener.accept().is_err());
    }
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn imports_graphql_variables_and_exposes_the_transport_and_errors() {
    use std::io::Read;
    let run = Run::new();
    let listener = run.listener.try_clone().unwrap();
    let server = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(20);
        for response in [
            r#"{"data":{"id":42}}"#,
            r#"{"data":null,"errors":[{"message":"missing"}]}"#,
        ] {
            let mut socket = loop {
                assert!(Instant::now() < deadline);
                if let Ok((socket, _)) = listener.accept() {
                    break socket;
                }
                std::thread::sleep(Duration::from_millis(10));
            };
            socket.set_nonblocking(false).unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = std::io::BufReader::new(&socket);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            let headers = headers.to_ascii_lowercase();
            assert!(headers.contains("authorization: bearer fixture"));
            let len = headers
                .lines()
                .find_map(|s| s.strip_prefix("content-length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            let doc: Value = serde_json::from_slice(&body).unwrap();
            assert_eq!(doc["operationName"], "Find");
            assert_eq!(doc["variables"]["id"], 42);
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{response}",response.len()).unwrap();
        }
    });
    let item = |after: &str| {
        json!({"name":"Graph","request":{"method":"POST","url":"{{base_url}}/graphql",
        "auth":{"type":"bearer","bearer":[{"key":"token","value":"{{key}}"}]},
        "body":{"mode":"graphql","graphql":{"query":"query Find($id: ID!) { item(id: $id) { id } }",
            "variables":"{\"id\":42}","operationName":"Find"}}},
        "event":[event("prerequest",r#"
            pm.expect(pm.info.eventName).to.equal('beforeQuery')
            pm.expect(pm.request.auth.type).to.equal('bearer')
            pm.expect(pm.request.auth.parameters().get('token')).to.equal('{{key}}')
            pm.expect(pm.request.query).to.include('query Find')
            pm.expect(JSON.parse(pm.request.variables).id).to.equal(42)
        "#),event("test",after)]})
    };
    let doc = json!({"info":{"name":"GraphQL"},"variable":[{"key":"key","value":"fixture"}],"item":[
        item(r#"pm.expect(pm.info.eventName).to.equal('afterResponse')
            pm.response.to.have.statusCode(200)
            pm.response.to.have.header('Content-Type')
            pm.response.to.be.ok
            pm.expect(pm.response.data.id).to.equal(42)
            pm.expect(pm.response.errors).to.be.undefined"#),
        item(r#"pm.expect(pm.response.transport.http.statusCode).to.equal(200)
            pm.expect(pm.response.errors[0].message).to.equal('missing')
            pm.expect(()=>pm.response.to.be.ok).to.throw()"#)
    ]});
    run.run(doc, &["--allow-writes"], 0);
    server.join().unwrap();
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn queries_a_local_dataset_and_a_named_view_without_allowing_writes() {
    let run = Run::new();
    let data = json!({"shop":{"tables":{"items":[{"name":"lime","price":3},{"name":"kiwi","price":4}]},
        "views":{"one":"SELECT price FROM items WHERE name=?"}}});
    std::fs::write(run.dir.path().join("data.json"), data.to_string()).unwrap();
    let doc = json!({"info":{"name":"Shop"},"item":[
        {"name":"List","request":{"method":"GET","url":"{{base_url}}/one"},
        "event":[event("prerequest",r#"
            const dataset = pm.datasets('shop')
            const names = []
            const result = await dataset.executeQuery('SELECT name FROM items WHERE price > ? ORDER BY name',[2])
            for await (const row of result.rows) names.push(row.name)
            pm.expect(names).to.deep.equal(['kiwi','lime'])
            let blocked = false
            try { await dataset.executeQuery('DELETE FROM items') } catch {blocked = true}
            pm.expect(blocked).to.equal(true)
            const view = await dataset.executeView('one',['kiwi'])
            const prices = []
            for await (const row of view.rows) prices.push(row.price)
            pm.expect(prices).to.deep.equal([4])
            pm.execution.skipRequest()
        "#)]}]});
    assert!(
        run.run(doc, &["--postman-datasets", "data.json"], 0)
            .contains("1 skipped")
    );
    assert!(run.listener.accept().is_err());
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn calls_same_origin_requests_and_runs_referenced_hooks_with_overrides() {
    let run = Run::new();
    let server = run.server(4);
    let doc = json!({"info":{"name":"Parent"},"item":[
        {"name":"Root","request":{"method":"GET","url":"{{base_url}}/root"},
        "event":[event("prerequest",r#"
            pm.environment.set('mode','promise')
            const reply=await pm.sendRequest('{{base_url}}/{{mode}}')
            pm.expect(reply.json().id).to.equal(42)
            pm.sendRequest({url:'{{base_url}}/callback',header:[{key:'X-Test',value:'child'}]},
                (err,res)=>{pm.expect(err).to.not.exist;pm.expect(res.code).to.equal(200)})
            const nested=await pm.execution.runRequest('child-id',{variables:{item:'selected'}})
            pm.expect(nested.json().id).to.equal(42)
            pm.expect(pm.environment.get('returned')).to.equal('ok')
            pm.execution.setNextRequest(null)
        "#)]},
        {"name":"Child","id":"child-id","request":{"method":"GET","url":"{{base_url}}/child"},
        "event":[event("prerequest","pm.request.headers.add({key:'X-Override',value:pm.variables.get('item')})"),
            event("test","pm.response.to.have.status(200);pm.environment.set('returned','ok')")]}
    ]});
    run.run(doc, &[], 0);
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 4);
    assert!(requests[0].starts_with("GET /promise "));
    assert!(requests[1].starts_with("GET /callback "));
    assert!(requests[1].to_lowercase().contains("x-test: child"));
    assert!(requests[2].starts_with("GET /child "));
    assert!(requests[2].to_lowercase().contains("x-override: selected"));
    assert!(requests[3].starts_with("GET /root "));
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn script_requests_enforce_destination_method_and_header_permissions() {
    let run = Run::new();
    let other = Run::new();
    let before = format!(
        r#"
        const url=pm.variables.get('base_url')+'/private'
        const blocked=[
            {{url:'{}/other'}},{{url,method:'POST'}},
            {{url,header:[{{key:'Host',value:'other.invalid'}}]}},
            {{url,body:{{mode:'file',file:{{src:'private'}}}}}}
        ]
        for (const req of blocked) {{
            let denied=false
            try {{ await pm.sendRequest(req) }} catch {{ denied=true }}
            pm.expect(denied).to.equal(true)
        }}
        let missing=false
        try {{await pm.execution.runRequest('outside')}} catch {{missing=true}}
        pm.expect(missing).to.equal(true)
        pm.execution.skipRequest()
    "#,
        other.origin
    );
    let doc = json!({"info":{"name":"Permissions"},"item":[
        {"name":"Root","request":{"method":"GET","url":"{{base_url}}/root"},
        "event":[event("prerequest",&before)]}]});
    assert!(run.run(doc, &[], 0).contains("1 skipped"));
    assert!(run.listener.accept().is_err());
    assert!(other.listener.accept().is_err());
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn explicitly_permitted_script_writes_and_skipped_references() {
    let run = Run::new();
    let server = run.server(2);
    let doc = json!({"info":{"name":"Parent"},"item":[
        {"name":"Root","request":{"method":"GET","url":"{{base_url}}/root"},
        "event":[event("prerequest",r#"
            pm.request.method='HEAD'
            const none=await pm.execution.runRequest('child-id')
            pm.expect(none).to.be.null
            const reply=await pm.sendRequest({url:'{{base_url}}/write',method:'POST'})
            pm.expect(reply.code).to.equal(200)
            pm.execution.setNextRequest(null)
        "#)]},
        {"name":"Child","id":"child-id","request":{"method":"GET","url":"{{base_url}}/child"},
        "event":[event("prerequest","pm.execution.skipRequest()")]}
    ]});
    run.run(doc, &["--allow-writes"], 0);
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].starts_with("POST /write "));
    assert!(requests[1].starts_with("HEAD /root "));
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn follows_ids_names_and_loops_and_marks_every_skipped_request() {
    let run = Run::new();
    let server = run.server(3);
    let item = |id: &str, phase: &str, src: &str| {
        json!({
            "name":id.to_uppercase(),"id":id,
            "request":{"method":"GET","url":format!("{{{{base_url}}}}/{id}")},
            "event":[event(phase,src)]
        })
    };
    let doc = json!({"info":{"name":"Flow"},"item":[
        item("start","test",r#"
            if (!pm.variables.has('again')) {
                pm.variables.set('again','true')
                pm.execution.setNextRequest('start')
            } else pm.execution.setNextRequest('jump')
        "#),
        item("unused","prerequest","throw Error()"),
        item("jump","prerequest","pm.execution.skipRequest(); pm.variables.set('late','bad')"),
        item("finish","prerequest","pm.expect(pm.variables.has('late')).to.be.false; pm.execution.setNextRequest(null)"),
        item("end","prerequest","throw Error()")
    ]});
    let stdout = run.run(doc, &["--junit", "result.xml"], 0);
    assert!(stdout.contains("6 requests, 0 failed, 3 skipped"));
    let junit = std::fs::read_to_string(run.dir.path().join("result.xml")).unwrap();
    assert_eq!(junit.matches("Skipped by script").count(), 3);
    for n in 1..=6 {
        assert_eq!(junit.matches(&format!("name=\"request-{n}\"")).count(), 1);
    }
    let requests = server.join().unwrap();
    assert_eq!(
        requests
            .iter()
            .map(|s| s.split_ascii_whitespace().nth(1).unwrap())
            .collect::<Vec<_>>(),
        ["/start", "/start", "/finish"]
    );
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn rejects_ambiguous_names_before_dispatch() {
    let run = Run::new();
    let item = json!({"name":"A","request":{"method":"GET","url":"{{base_url}}/one"},
        "event":[event("prerequest","pm.execution.setNextRequest('A')")]});
    let doc = json!({"info":{"name":"Flow"},"item":[item,item]});
    run.run(doc, &[], 1);
    assert!(run.listener.accept().is_err());
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn official_sdk_persists_scopes_and_checks_responses_without_changing_the_server() {
    let run = Run::new();
    let server = run.server(2);
    std::fs::write(
        run.dir.path().join("packages.json"),
        r#"{"npm:fixture":"exports.next=n=>n+1"}"#,
    )
    .unwrap();
    let before = r#"
        pm.expect(pm.info.eventName).to.equal('prerequest')
        pm.expect(pm.info.iterationCount).to.equal(1)
        pm.expect(pm.info.requestId).to.equal('first')
        pm.expect(Array.from(pm.execution.location)).to.eql(['Shop','Items','One'])
        pm.expect(pm.collectionVariables.get('name')).to.equal('base')
        pm.globals.set('name','global')
        pm.environment.set('name','environment')
        pm.variables.set('name','local')
        pm.expect(pm.variables.replaceIn('{{name}}')).to.equal('local')
        pm.request.url.addQueryParams('page=2')
        pm.request.headers.upsert({key:'X-Test',value:require('lodash').upperFirst('hello')})
        await pm.vault.set('temp','local-only')
        pm.cookies.jar().set(pm.variables.get('base_url'),'session','fixture',err=>{if(err)throw err})
    "#;
    let after = r#"
        pm.expect(pm.info.eventName).to.equal('test')
        pm.test('schema',()=>pm.response.to.have.jsonSchema({type:'object',required:['id']}))
        pm.test('timer',done=>setTimeout(done,5))
        pm.test.skip('pending')
        pm.expect(pm.response.responseSize).to.equal(9)
        pm.expect(pm.response.stream.toString('utf8')).to.equal(pm.response.text())
        pm.expect(pm.response.status).to.equal('OK')
        pm.expect(pm.cookies.get('id')).to.equal('cookie')
        pm.expect(await pm.vault.get('temp')).to.equal('local-only')
        await pm.vault.unset('temp')
        pm.cookies.jar().get(pm.variables.get('base_url'),'session',(err,v)=>pm.expect(v).to.equal('fixture'))
        pm.variables.unset('name')
        pm.expect(pm.variables.get('name')).to.equal('environment')
        pm.expect(pm.globals.get('name')).to.equal('global')
        pm.collectionVariables.set('next',pm.require('npm:fixture').next(pm.response.json().id))
        pm.visualizer.set('<span>{{id}}</span>',pm.response.json())
    "#;
    let doc = json!({"info":{"name":"Shop"},"variable":[{"key":"name","value":"base"}],
        "item":[{"name":"Items","item":[{"id":"first","name":"One",
            "request":{"method":"GET","url":"{{base_url}}/one/{{name}}"},
            "event":[event("prerequest",before),event("test",after)]},
            {"name":"Two","request":{"method":"GET","url":"{{base_url}}/two/{{next}}/{{name}}"}}]}]});
    run.run(doc, &["--postman-packages", "packages.json"], 0);
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].starts_with("GET /one/local?page=2 "));
    assert!(requests[0].to_ascii_lowercase().contains("x-test: hello"));
    assert!(requests[1].starts_with("GET /two/43/environment "));
}

#[test]
#[ignore = "Requires the pinned sandbox. See docs/javascript.md"]
fn sdk_refuses_foreign_origins_and_failed_callback_tests_before_dispatch() {
    let run = Run::new();
    for before in [
        "pm.request.url.update('https://other.invalid/private')",
        "pm.test('bad',done=>setTimeout(()=>done(Error('fail')),5))",
        "pm.require('npm:missing')",
        "pm.request.method='DELETE'",
        "require('fs')",
    ] {
        let doc = json!({"info":{"name":"Shop"},"item":[{"name":"One",
            "request":{"method":"GET","url":"{{base_url}}/one"},
            "event":[event("prerequest",before)]}]});
        run.run(doc, &[], 1);
        assert!(run.listener.accept().is_err(), "{before}");
    }
}
