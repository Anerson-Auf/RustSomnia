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
    command
        .current_dir(dir.path())
        .args(["collection.json", "--origin", origin, "--timeout", "3"])
        .args(extra)
        .output()
        .unwrap()
}

fn fixture(dir: &tempfile::TempDir, items: &str) {
    std::fs::write(
        dir.path().join("collection.json"),
        format!(r#"{{"info":{{"name":"private"}},"item":[{items}]}}"#),
    )
    .unwrap();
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
