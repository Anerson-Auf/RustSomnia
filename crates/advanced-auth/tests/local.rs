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
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut bytes = Vec::new();
            while !bytes.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                bytes.push(byte[0]);
                assert!(bytes.len() < 8192);
            }
            if scheme == Scheme::Ntlm && try_no == 0 && !bytes.windows(5).any(|p| p == b"NTLM ") {
                socket.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: NTLM\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                continue;
            }
            if scheme == Scheme::Digest && challenge && try_no == 0 {
                socket.write_all(b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Digest realm=\"fixture\", nonce=\"example\", algorithm=MD5, qop=\"auth\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").unwrap();
                continue;
            }
            socket.write_all(b"HTTP/1.1 302 Found\r\nLocation: /other\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
            return String::from_utf8(bytes).unwrap();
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
        .expect(scheme.fields()[0].0);
    assert_eq!((reply.status, reply.text.as_str()), (302, "{}"));
    server.join().unwrap()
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
            && aws.contains("X-Amz-Security-Token: temporary")
    );
    let oauth = send(
        Scheme::OAuth1,
        &["client", "synthetic", "access", "synthetic"],
        false,
    );
    assert!(oauth.contains("Authorization: OAuth ") && oauth.contains("oauth_signature="));
    let digest = send(Scheme::Digest, &["example", "synthetic"], true);
    assert!(digest.contains("Authorization: Digest "));
    for header in [aws, oauth, digest] {
        assert!(!header.contains("synthetic"));
    }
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
