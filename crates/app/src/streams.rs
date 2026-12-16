use futures_util::{SinkExt, StreamExt};
use insomnia_application::request_preparation::RequestPreparation;
use insomnia_domain::{ApiKeyLocation, Auth, Environment, Request, SomniaMethod};
use insomnia_request_engine::RequestEngine;
use insomnia_ui::bridge::{StreamChannels, StreamEvent};
use reqwest::{Url, cookie::CookieStore, header};
use std::sync::Arc;
use tokio::time::timeout;
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{Message, client::IntoClientRequest, protocol::WebSocketConfig},
};

const LIMIT: usize = 1024 * 1024;
const CLOSED: &str = "Stream closed";

pub async fn run(
    engine: Arc<RequestEngine>,
    mut request: Request,
    env: Option<Environment>,
    channels: StreamChannels,
) -> Result<(), String> {
    let websocket = request.method == SomniaMethod::WebSocket;
    request.body = None;
    let prepared =
        RequestPreparation::prepare(&request, env.as_ref()).map_err(|e| e.to_string())?;
    let mut url = Url::parse(&prepared.url).map_err(|_| "Enter a valid stream URL")?;
    if !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err("Use a host without credentials or URL fragments".into());
    }
    let scheme = match (websocket, url.scheme()) {
        (true, "ws") | (false, "http") => "http",
        (true, "wss") | (false, "https") => "https",
        (true, _) => return Err("WebSocket requires ws:// or wss://".into()),
        _ => return Err("SSE requires http:// or https://".into()),
    };
    url.set_scheme(scheme).map_err(|_| "Invalid URL scheme")?;
    for pair in prepared.query {
        url.query_pairs_mut().append_pair(&pair.name, &pair.value);
    }
    let mut builder = engine.client().get(url);
    for h in prepared.headers {
        builder = builder.header(h.name, h.value);
    }
    builder = match prepared.auth {
        None => builder,
        Some(Auth::Bearer { token }) => builder.bearer_auth(token),
        Some(Auth::Basic { username, password }) => builder.basic_auth(username, Some(password)),
        Some(Auth::ApiKey {
            key,
            value,
            location: ApiKeyLocation::Query,
        }) => builder.query(&[(key, value)]),
        Some(Auth::ApiKey {
            key,
            value,
            location: ApiKeyLocation::Header,
        }) => builder.header(key, value),
    };
    let mut req = builder
        .build()
        .map_err(|_| "Check stream headers and authentication")?;
    for reserved in [
        "host",
        "connection",
        "upgrade",
        "content-length",
        "transfer-encoding",
        "sec-websocket-key",
        "sec-websocket-version",
        "sec-websocket-extensions",
    ] {
        req.headers_mut().remove(reserved);
    }
    if websocket {
        return socket(&engine, req, channels).await;
    }
    req.headers_mut().insert(
        header::ACCEPT,
        header::HeaderValue::from_static("text/event-stream"),
    );
    let mut response = timeout(channels.timeout, engine.client().execute(req))
        .await
        .map_err(|_| "SSE connection timed out")?
        .map_err(|_| "SSE connection failed")?;
    if !response.status().is_success() {
        return Err(format!("SSE returned HTTP {}", response.status()));
    }
    let content_type = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .unwrap_or_default()
        .trim();
    if !content_type.eq_ignore_ascii_case("text/event-stream") {
        return Err("Expected Content-Type text/event-stream".into());
    }
    channels
        .events
        .send(StreamEvent::Connected(format!(
            "HTTP {}",
            response.status()
        )))
        .await
        .map_err(|_| CLOSED)?;
    let mut decoder = Sse::default();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Event stream interrupted")?
    {
        for &byte in chunk.iter() {
            if let Some(event) = decoder.push(byte)? {
                channels
                    .events
                    .send(StreamEvent::Incoming(event))
                    .await
                    .map_err(|_| CLOSED)?;
            }
        }
    }
    Ok(())
}

async fn socket(
    engine: &RequestEngine,
    request: reqwest::Request,
    mut channels: StreamChannels,
) -> Result<(), String> {
    let mut url = request.url().clone();
    let scheme = if url.scheme() == "https" { "wss" } else { "ws" };
    url.set_scheme(scheme)
        .map_err(|_| "Invalid WebSocket URL")?;
    let mut handshake = url
        .as_str()
        .into_client_request()
        .map_err(|_| "Invalid WebSocket URL")?;
    handshake.headers_mut().extend(request.headers().clone());
    if !handshake.headers().contains_key(header::COOKIE)
        && let Some(value) = engine.cookies().cookies(request.url())
    {
        handshake.headers_mut().insert(header::COOKIE, value);
    }
    if rustls::crypto::CryptoProvider::get_default().is_none() {
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    }
    let config = WebSocketConfig::default()
        .max_message_size(Some(LIMIT))
        .max_frame_size(Some(LIMIT));
    let (mut socket, response) = timeout(
        channels.timeout,
        connect_async_with_config(handshake, Some(config), true),
    )
    .await
    .map_err(|_| "WebSocket connection timed out")?
    .map_err(|e| match e {
        tokio_tungstenite::tungstenite::Error::Http(r) => {
            format!("WebSocket handshake returned HTTP {}", r.status())
        }
        _ => "WebSocket connection failed. Check the URL and TLS certificate.".into(),
    })?;
    engine.cookies().set_cookies(
        &mut response.headers().get_all(header::SET_COOKIE).iter(),
        request.url(),
    );
    channels
        .events
        .send(StreamEvent::Connected("101 Switching Protocols".into()))
        .await
        .map_err(|_| CLOSED)?;
    loop {
        let event = tokio::select! {
            outgoing = channels.messages.recv() => {
                let Some(text) = outgoing else {
                    let _ = timeout(std::time::Duration::from_secs(2), socket.close(None)).await;
                    break;
                };
                timeout(channels.timeout, socket.send(Message::Text(text.clone().into())))
                    .await.map_err(|_| "WebSocket send timed out")?.map_err(|_| "Could not send message")?;
                StreamEvent::Outgoing(text)
            }
            incoming = socket.next() => match incoming {
                Some(Ok(Message::Text(text))) => StreamEvent::Incoming(text.to_string()),
                Some(Ok(Message::Binary(data))) => StreamEvent::Incoming(format!("Binary · {} bytes", data.len())),
                Some(Ok(Message::Close(frame))) => {
                    let _ = socket.flush().await;
                    let detail = frame.map(|f| f.to_string()).unwrap_or_else(|| CLOSED.into());
                    channels.events.send(StreamEvent::Closed(detail)).await.map_err(|_| CLOSED)?;
                    break;
                }
                Some(Ok(_)) => continue,
                Some(Err(_)) => return Err("WebSocket interrupted or message larger than 1 MiB".into()),
                None => break,
            }
        };
        channels.events.send(event).await.map_err(|_| CLOSED)?;
    }
    Ok(())
}

#[derive(Default)]
struct Sse {
    line: Vec<u8>,
    first_line_read: bool,
    cr: bool,
    event: String,
    data: String,
    id: String,
}

impl Sse {
    fn push(&mut self, byte: u8) -> Result<Option<String>, String> {
        let skip = self.cr && byte == b'\n';
        self.cr = byte == b'\r';
        if skip {
            return Ok(None);
        }
        if !matches!(byte, b'\r' | b'\n') {
            if self.line.len() + self.data.len() + self.event.len() + self.id.len() >= LIMIT {
                return Err("SSE event exceeds 1 MiB".into());
            }
            self.line.push(byte);
            return Ok(None);
        }
        let line = String::from_utf8_lossy(&self.line);
        let line = if self.first_line_read {
            &*line
        } else {
            line.trim_start_matches('\u{feff}')
        };
        self.first_line_read = true;
        if line.is_empty() {
            let event = std::mem::take(&mut self.event);
            if self.data.is_empty() {
                return Ok(None);
            }
            self.data.pop();
            let data = std::mem::take(&mut self.data);
            let kind = if event.is_empty() { "message" } else { &event };
            let id = if self.id.is_empty() {
                String::new()
            } else {
                format!(" #{}", self.id)
            };
            return Ok(Some(format!("{kind}{id} · {data}")));
        }
        let (key, value) = line.split_once(':').unwrap_or((line, ""));
        let value = value.strip_prefix(' ').unwrap_or(value);
        match key {
            "data" => {
                self.data.push_str(value);
                self.data.push('\n');
            }
            "event" => self.event = value.into(),
            "id" if !value.contains('\0') => self.id = value.into(),
            _ => {}
        }
        self.line.clear();
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn websocket_round_trip_uses_prepared_url_and_headers() {
        use insomnia_domain::{Header, Headers, QueryParam};
        use std::time::Duration;
        use tokio::{net::TcpListener, sync::mpsc};
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let request = Request {
            id: uuid::Uuid::new_v4(),
            name: "echo".into(),
            method: SomniaMethod::WebSocket,
            url: format!("ws://{}/echo", listener.local_addr().unwrap()),
            headers: Headers {
                entries: vec![Header {
                    name: "x-test".into(),
                    value: "ok".into(),
                    enabled: true,
                }],
            },
            query: vec![QueryParam {
                name: "channel".into(),
                value: "test".into(),
                enabled: true,
            }],
            auth: None,
            body: None,
        };
        let server = tokio::spawn(async move {
            use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_hdr_async(
                socket,
                |request: &Request, response: Response| {
                    assert_eq!(request.uri().query(), Some("channel=test"));
                    assert_eq!(request.headers()["x-test"], "ok");
                    Ok(response)
                },
            )
            .await
            .unwrap();
            let text = socket.next().await.unwrap().unwrap();
            socket.send(text).await.unwrap();
            socket.close(None).await.unwrap();
        });
        let (events, mut rx) = mpsc::channel(8);
        let (tx, messages) = mpsc::channel(2);
        tx.send("hello".to_string()).await.unwrap();
        let channels = StreamChannels {
            events,
            messages,
            timeout: Duration::from_secs(3),
        };
        timeout(
            Duration::from_secs(5),
            run(Arc::new(RequestEngine::new()), request, None, channels),
        )
        .await
        .unwrap()
        .unwrap();
        server.await.unwrap();
        assert!(matches!(rx.recv().await, Some(StreamEvent::Connected(_))));
        assert!(matches!(rx.recv().await, Some(StreamEvent::Outgoing(s)) if s == "hello"));
        assert!(matches!(rx.recv().await, Some(StreamEvent::Incoming(s)) if s == "hello"));
    }

    #[test]
    fn handles_utf8_comments_crlf_multiline_and_sticky_ids() {
        let mut parser = Sse::default();
        let events: Vec<_> = "\u{feff}:ping\r\nid: 42\r\nevent: test\r\ndata: привет\r\ndata:x\r\n\r\ndata:\n\ndata: partial"
            .bytes().filter_map(|b| parser.push(b).unwrap()).collect();
        assert_eq!(events, ["test #42 · привет\nx", "message #42 · "]);
    }
}
