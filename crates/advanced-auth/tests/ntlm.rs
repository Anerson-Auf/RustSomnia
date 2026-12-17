#![cfg(windows)]

use insomnia_advanced_auth::{Call, Cancel, Scheme};
use insomnia_application::contracts::PreparedRequest;
use insomnia_domain::{Body, SomniaMethod};
use std::{
    io::{BufRead, BufReader},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::Duration,
};

#[test]
#[ignore = "requires Python with pyspnego in a virtual environment"]
fn winhttp_authenticates_the_explicit_user_and_rejects_a_wrong_password() {
    let python = std::env::var_os("RUSTSOMNIA_TEST_PYTHON").unwrap_or_else(|| "python".into());
    let mut peer = Command::new(python)
        .args(["-I", "tests/fixtures/ntlm_http.py"])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("start the local NTLM test peer");
    let mut output = BufReader::new(peer.stdout.take().unwrap());
    let mut ready = String::new();
    output.read_line(&mut ready).unwrap();
    let (port, password) = ready
        .trim()
        .split_once(' ')
        .expect("install pyspnego for the NTLM test");
    let port = port.parse::<u16>().unwrap();
    let check = |path: &str, secret: &str, write: bool, expected: u32, body: &str| {
        let req = PreparedRequest {
            method: if write {
                SomniaMethod::Post
            } else {
                SomniaMethod::Get
            },
            url: format!("http://127.0.0.1:{port}{path}"),
            headers: vec![],
            query: vec![],
            auth: None,
            body: write.then(|| Body::Json(r#"{"one":1}"#.into())),
        };
        let reply = Call::prepare(req)
            .unwrap()
            .send(
                Scheme::Ntlm,
                vec![r"EXAMPLE\fixture".into(), secret.into()],
                Duration::from_secs(5),
                Cancel::default(),
            )
            .unwrap();
        assert_eq!((reply.status, reply.text.as_str()), (expected, body));
    };
    check("/check", password, false, 200, "verified");
    check("/check", "intentionally-invalid", false, 401, "denied");
    check("/redirect", password, false, 302, "stay");
    check("/orders?q=a%20b", password, true, 201, "saved");
    drop(peer.stdin.take());
    let mut counts = String::new();
    output.read_line(&mut counts).unwrap();
    assert!(peer.wait().unwrap().success());
    assert_eq!(counts.trim(), "3 1");
}
