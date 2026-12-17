#![cfg(windows)]
use insomnia_app::bootstrap::AppContainer;
use insomnia_domain::{Headers, Request, SomniaMethod};
use insomnia_ui::bridge::{AppServices, ResponseCapture, Transport};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};
use uuid::Uuid;

#[tokio::test]
async fn shared_grant_is_bound_to_the_initial_server_even_when_the_url_is_edited() {
    let app = AppContainer::in_memory().unwrap();
    let a = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let b = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", a.local_addr().unwrap());
    let other = format!("http://{}", b.local_addr().unwrap());
    let grant = Uuid::new_v4();
    let access = Uuid::new_v4().to_string();
    let data = serde_json::json!({"endpoint":"https://example.test/","client":"sample","access":access,"refresh":null,"expiry":null});
    app.storage
        .write_local(&format!("oauth-v1/{grant}"), data.to_string())
        .unwrap();
    let profile = Transport {
        origin: origin.clone(),
        oauth: Some(grant),
        ..Default::default()
    };
    let ws = Uuid::new_v4();
    let server = tokio::spawn(async move {
        let (client, _) = a.accept().await.unwrap();
        let mut reader = BufReader::new(client);
        let mut head = String::new();
        while !head.ends_with("\r\n\r\n") {
            assert_ne!(reader.read_line(&mut head).await.unwrap(), 0);
        }
        assert!(
            head.to_lowercase()
                .contains(&format!("authorization: bearer {access}\r\n"))
        );
        reader
            .get_mut()
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
            .await
            .unwrap();
    });
    let make = |url| Request {
        id: Uuid::new_v4(),
        method: SomniaMethod::Get,
        name: String::new(),
        url,
        headers: Headers { entries: vec![] },
        body: None,
        auth: None,
        query: vec![],
    };
    let sent = AppServices::execute_request(
        &app,
        ws,
        make(origin),
        None,
        Some(profile.clone()),
        ResponseCapture::Full,
    )
    .await
    .unwrap();
    assert_eq!(sent.status, 200);
    server.await.unwrap();
    assert!(
        AppServices::execute_request(
            &app,
            ws,
            make(other),
            None,
            Some(profile),
            ResponseCapture::Full
        )
        .await
        .is_err()
    );
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(50), b.accept())
            .await
            .is_err()
    );
}
