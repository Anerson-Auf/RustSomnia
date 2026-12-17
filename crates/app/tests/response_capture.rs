use insomnia_app::bootstrap::AppContainer;
use insomnia_domain::{Headers, Request, SomniaMethod};
use insomnia_ui::bridge::{AppServices, ResponseCapture};
use std::io::{Read, Seek};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};
use uuid::Uuid;

#[tokio::test]
async fn preview_drains_large_responses_without_spooling_and_full_capture_still_works() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/data", listener.local_addr().unwrap());
    const SIZE: usize = 1024 * 1024 + 53;
    let server = tokio::spawn(async move {
        let (client, _) = listener.accept().await.unwrap();
        let mut socket = BufReader::new(client);
        for _ in 0..4 {
            let mut s = String::new();
            while !s.ends_with("\r\n\r\n") {
                assert_ne!(socket.read_line(&mut s).await.unwrap(), 0);
            }
            let response = format!("HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\n\r\n");
            socket
                .get_mut()
                .write_all(response.as_bytes())
                .await
                .unwrap();
            socket.get_mut().write_all(&vec![4; SIZE]).await.unwrap();
        }
    });
    let container = AppContainer::in_memory().unwrap();
    let id = Uuid::new_v4();
    let req = Request {
        id,
        name: "Data".into(),
        method: SomniaMethod::Get,
        url,
        headers: Headers { entries: vec![] },
        query: vec![],
        auth: None,
        body: None,
    };
    tokio::time::timeout(std::time::Duration::from_secs(8), async {
        for mode in [
            ResponseCapture::Preview(32768),
            ResponseCapture::Preview(0),
            ResponseCapture::Preview(512 * 1024),
            ResponseCapture::Full,
        ] {
            let res = AppServices::execute_request(&container, id, req.clone(), None, None, mode)
                .await
                .unwrap();
            assert_eq!(res.body_size, SIZE as u64);
            match mode {
                ResponseCapture::Preview(n) => {
                    assert_eq!(res.body, vec![4; n]);
                    assert!(res.full_body.is_none());
                }
                ResponseCapture::Full => {
                    assert_eq!(res.body.len(), 512 * 1024);
                    let file = res.full_body.unwrap();
                    let mut file = file.lock().unwrap();
                    file.rewind().unwrap();
                    let mut bytes = Vec::new();
                    file.read_to_end(&mut bytes).unwrap();
                    assert_eq!(bytes, vec![4; SIZE]);
                }
            }
        }
        server.await.unwrap();
    })
    .await
    .unwrap()
}
