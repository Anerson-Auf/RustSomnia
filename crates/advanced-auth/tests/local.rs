use insomnia_advanced_auth::{Call, Cancel, Scheme};
use insomnia_application::contracts::PreparedRequest;
use insomnia_domain::SomniaMethod;
use std::{
    io::{Read, Write},
    net::TcpListener,
    time::Duration,
};

fn request(url: &str) -> PreparedRequest {
    PreparedRequest {
        method: SomniaMethod::Get,
        url: url.into(),
        headers: vec![],
        query: vec![],
        body: None,
        auth: None,
    }
}
fn fields(names: &[&str]) -> Vec<String> {
    names.iter().map(|s| s.to_string()).collect()
}
fn send(scheme: Scheme, creds: &[&str], challenge: bool) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let local = listener.local_addr().unwrap();
    let request = Call::prepare(request(&format!("http://{local}/items?x=a%20b"))).unwrap();
    assert_eq!(request.destination(), format!("GET http://{local}"));
    let server = std::thread::spawn(move || {
        for try_no in 0..=u8::from(challenge) {
            let (mut socket, bytes) = receive(&listener);
            if scheme == Scheme::Ntlm && try_no == 0 && !bytes.contains("NTLM ") {
                socket.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: NTLM\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                continue;
            }
            if scheme == Scheme::Digest && challenge && try_no == 0 {
                socket.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"fixture\", nonce=\"example\", algorithm=MD5, qop=\"auth\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                continue;
            }
            socket.write_all(b"HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
            return bytes;
        }
        unreachable!()
    });
    let reply = request
        .send(
            scheme,
            fields(creds),
            Duration::from_secs(5),
            Cancel::default(),
        )
        .expect("fixture should complete authentication");
    assert_eq!((reply.status, reply.text.as_str()), (302, "{}"));
    server.join().unwrap()
}

fn receive(listener: &TcpListener) -> (std::net::TcpStream, String) {
    listener.set_nonblocking(true).unwrap();
    let start = std::time::Instant::now();
    let mut socket = loop {
        match listener.accept() {
            Ok((c, _)) => break c,
            Err(e)
                if e.kind() == std::io::ErrorKind::WouldBlock
                    && start.elapsed() < Duration::from_secs(5) =>
            {
                std::thread::sleep(Duration::from_millis(5));
            }
            _ => panic!("Missing authenticated request"),
        }
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut header = Vec::new();
    while !header.ends_with(b"\r\n\r\n") {
        let mut b = [0];
        socket.read_exact(&mut b).unwrap();
        header.push(b[0]);
        assert!(header.len() < 8192);
    }
    (socket, String::from_utf8(header).unwrap())
}

fn send_post(listener: &TcpListener) -> std::thread::JoinHandle<Result<u32, &'static str>> {
    let mut req = request(&format!(
        "http://{}/items?x=a%20b",
        listener.local_addr().unwrap()
    ));
    req.method = SomniaMethod::Post;
    req.body = Some(insomnia_domain::Body::Json(r#"{"one":1}"#.into()));
    let call = Call::prepare(req).unwrap();
    std::thread::spawn(move || {
        call.send(
            Scheme::Digest,
            fields(&["example", "synthetic"]),
            Duration::from_secs(5),
            Cancel::default(),
        )
        .map(|r| r.status)
    })
}

#[test]
fn digest_prefers_sha256_and_sends_a_write_only_after_the_challenge() {
    use sha2::{Digest, Sha256};
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let task = send_post(&listener);
    let (mut probe, head) = receive(&listener);
    assert!(head.starts_with("HEAD /items?x=a%20b "));
    assert!(!head.to_ascii_lowercase().contains("authorization:"));
    assert!(!head.to_ascii_lowercase().contains("content-type:"));
    probe.write_all(concat!(
        "HTTP/1.1 401 Unauthorized\r\n",
        "WWW-Authenticate: Digest realm=\"fixture\", nonce=\"example\", algorithm=MD5, qop=\"auth\"\r\n",
        "WWW-Authenticate: Digest realm=\"fixture\", nonce=\"example\", algorithm=SHA-256, qop=\"auth\"\r\n",
        "Connection: close\r\nContent-Length: 0\r\n\r\n"
    ).as_bytes()).unwrap();
    drop(probe);

    let (mut socket, post) = receive(&listener);
    assert!(post.starts_with("POST /items?x=a%20b "));
    assert!(!post.contains("synthetic"));
    let auth = post
        .lines()
        .filter_map(|s| s.split_once(": "))
        .find(|(k, _)| k.eq_ignore_ascii_case("authorization"))
        .and_then(|(_, v)| v.strip_prefix("Digest "))
        .unwrap();
    assert!(auth.contains("algorithm=SHA-256"));
    assert!(auth.contains("uri=\"/items?x=a%20b\""));
    let cnonce = auth
        .split_once("cnonce=\"")
        .unwrap()
        .1
        .split('"')
        .next()
        .unwrap();
    let hash = |s: &str| format!("{:x}", Sha256::digest(s.as_bytes()));
    let user = hash("example:fixture:synthetic");
    let path = hash("POST:/items?x=a%20b");
    let expected = hash(&format!("{user}:example:00000001:{cnonce}:auth:{path}"));
    assert!(auth.contains(&format!("response=\"{expected}\"")));
    let mut body = [0; 9];
    socket.read_exact(&mut body).unwrap();
    assert_eq!(&body, br#"{"one":1}"#);
    socket.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"fixture\", nonce=\"different\", algorithm=SHA-256\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
    drop(socket);
    assert_eq!(task.join().unwrap(), Ok(401));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[test]
fn cancels_a_stalled_response_and_bounds_the_bytes_read() {
    for cancel in [true, false] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let call = Call::prepare(request(&format!(
            "http://{}/",
            listener.local_addr().unwrap()
        )))
        .unwrap();
        let token = Cancel::default();
        let worker = token.clone();
        let task = std::thread::spawn(move || {
            call.send(
                Scheme::OAuth1,
                fields(&["client", "synthetic", "access", "synthetic"]),
                Duration::from_secs(4),
                worker,
            )
            .err()
        });
        let (mut socket, _) = receive(&listener);
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
            .unwrap();
        if cancel {
            token.stop();
            assert_eq!(task.join().unwrap(), Some("Cancelled"));
        } else {
            socket.write_all(&vec![b'x'; 1024 * 1024 + 1]).unwrap();
            drop(socket);
            assert_eq!(task.join().unwrap(), Some("Response exceeds 1 MiB"));
        }
    }
}

#[test]
fn digest_never_falls_back_to_basic_or_submits_an_unprotected_write() {
    for first in [
        "200 OK",
        "401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"fixture\"",
    ] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let task = send_post(&listener);
        let (mut probe, head) = receive(&listener);
        assert!(head.starts_with("HEAD "));
        write!(
            probe,
            "HTTP/1.1 {first}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
        )
        .unwrap();
        drop(probe);
        assert!(task.join().unwrap().is_err());
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
}

#[test]
fn signs_only_the_chosen_request() {
    let aws = send(
        Scheme::Aws,
        &[
            "example",
            "synthetic",
            "us-east-1",
            "execute-api",
            "temporary",
        ],
        false,
    );
    assert!(
        aws.contains("AWS4-HMAC-SHA256 Credential=example/")
            && aws.contains("us-east-1/execute-api/aws4_request")
            && aws
                .to_ascii_lowercase()
                .contains("x-amz-security-token: temporary")
    );
    let oauth = send(
        Scheme::OAuth1,
        &["client", "synthetic", "access", "synthetic"],
        false,
    );
    assert!(
        oauth.to_ascii_lowercase().contains("authorization: oauth ")
            && oauth.contains("oauth_signature=")
    );
    let digest = send(Scheme::Digest, &["example", "synthetic"], true);
    assert!(
        digest
            .to_ascii_lowercase()
            .contains("authorization: digest ")
    );
    for header in [aws, oauth, digest] {
        assert!(!header.contains("synthetic"));
    }
}

#[cfg(windows)]
#[test]
fn ntlm_returns_a_final_401_without_resubmitting_credentials() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let call = Call::prepare(request(&format!(
        "http://{}/check",
        listener.local_addr().unwrap()
    )))
    .unwrap();
    let task = std::thread::spawn(move || {
        call.send(
            Scheme::Ntlm,
            fields(&[r"EXAMPLE\fixture", "synthetic"]),
            Duration::from_secs(3),
            Cancel::default(),
        )
    });
    let (mut socket, headers) = receive(&listener);
    assert!(headers.contains("Authorization: NTLM "));
    socket
        .write_all(
            concat!(
                "HTTP/1.1 401 Unauthorized\r\n",
                "WWW-Authenticate: NTLM\r\n",
                "Connection: close\r\nContent-Length: 6\r\n\r\ndenied"
            )
            .as_bytes(),
        )
        .unwrap();
    drop(socket);
    let reply = task.join().unwrap().unwrap();
    assert_eq!((reply.status, reply.text.as_str()), (401, "denied"));
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
}

#[cfg(windows)]
#[test]
fn ntlm_negotiate_uses_only_an_explicit_account() {
    let ntlm = send(Scheme::Ntlm, &["EXAMPLE\\fixture", "synthetic"], true);
    assert!(ntlm.contains("Authorization: NTLM "));
    assert!(!ntlm.contains("synthetic"));
}

#[test]
fn refuses_ambient_credentials_and_cancellation_before_send() {
    for url in [
        "http://example.org/",
        "https://u:p@example.org/",
        "file:///tmp/sample",
        "https://example.org/#path",
    ] {
        assert!(Call::prepare(request(url)).is_err());
    }
    let call = Call::prepare(request("https://example.invalid/")).unwrap();
    for creds in [["", ""], ["sample", ""], ["sample", "a\nb"]] {
        assert_eq!(
            call.send(
                Scheme::Ntlm,
                fields(&creds),
                Duration::from_secs(1),
                Cancel::default()
            )
            .err(),
            Some("Check all credential fields")
        );
    }
    let token = Cancel::default();
    token.stop();
    assert_eq!(
        call.send(
            Scheme::Digest,
            fields(&["sample", "synthetic"]),
            Duration::from_secs(1),
            token
        )
        .err(),
        Some("Cancelled")
    );
}
