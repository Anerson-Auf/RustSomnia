use serde_json::Value;
use std::{io, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::watch,
    task::{JoinHandle, JoinSet},
};
use uuid::Uuid;

const MAX: usize = 64 * 1024;

// Keep field names for review. Do not retain response values, headers or URLs.
pub(super) fn fixture(bytes: &[u8]) -> Option<String> {
    if bytes.len() > MAX {
        return None;
    }
    fn clear(value: &mut Value) {
        match value {
            Value::Null => (),
            Value::Bool(v) => *v = false,
            Value::Number(v) => *v = 0.into(),
            Value::String(v) => *v = String::new(),
            Value::Array(items) => {
                items.truncate(1);
                items.iter_mut().for_each(clear);
            }
            Value::Object(map) => map.values_mut().for_each(clear),
        }
    }
    let mut value = serde_json::from_slice(bytes).ok()?;
    clear(&mut value);
    let json = serde_json::to_string_pretty(&value).ok()?;
    (json.len() <= MAX).then_some(json)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    Ok,
    Error,
    Slow,
}
pub(in super::super) struct Server {
    pub(super) url: String,
    pub(super) mode: watch::Sender<Mode>,
    task: JoinHandle<()>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Server {
    pub fn start(body: String) -> io::Result<Self> {
        let socket = std::net::TcpListener::bind("127.0.0.1:0")?;
        socket.set_nonblocking(true)?;
        let host = socket.local_addr()?.to_string();
        let listener = TcpListener::from_std(socket)?;
        let path = format!("/{}", Uuid::new_v4());
        let url = format!("http://{host}{path}");
        let (mode, rx) = watch::channel(Mode::Ok);
        let route = Arc::new(Route { body, host, path });
        let task = tokio::spawn(async move {
            let mut active = JoinSet::new();
            loop {
                tokio::select! {
                    _=active.join_next(),if !active.is_empty()=>(),
                    connection=listener.accept(),if active.len()<8=>{
                        let Ok((stream,_))=connection else{
                            tokio::time::sleep(Duration::from_millis(100)).await;
                            continue;
                        };
                        let route=route.clone();
                        let selected=*rx.borrow();
                        active.spawn(async move{
                            let _=tokio::time::timeout(Duration::from_secs(4),route.reply(stream,selected)).await;
                        });
                    }
                }
            }
        });
        Ok(Self { url, mode, task })
    }
}
struct Route {
    body: String,
    host: String,
    path: String,
}
impl Route {
    fn matches(&self, request: &str) -> bool {
        let mut lines = request.split("\r\n");
        if lines.next() != Some(format!("GET {} HTTP/1.1", self.path).as_str()) {
            return false;
        }
        let mut host = false;
        for line in lines {
            if line.is_empty() {
                return host;
            }
            let Some((key, value)) = line.split_once(':') else {
                return false;
            };
            match key.to_ascii_lowercase().as_str() {
                "host" if !host && value.trim() == self.host => host = true,
                "host" | "origin" | "transfer-encoding" => return false,
                "content-length" if value.trim() != "0" => return false,
                _ => (),
            }
        }
        false
    }
    async fn reply(&self, mut stream: TcpStream, mode: Mode) -> io::Result<()> {
        let mut buffer = [0; 8192];
        let mut n = 0;
        loop {
            let read = stream.read(&mut buffer[n..]).await?;
            if read == 0 {
                return Ok(());
            }
            let start = n.saturating_sub(3);
            n += read;
            if buffer[start..n].windows(4).any(|s| s == b"\r\n\r\n") {
                break;
            }
        }
        let (status, body) = if !std::str::from_utf8(&buffer[..n]).is_ok_and(|s| self.matches(s)) {
            ("404 Not Found", "{}")
        } else if mode == Mode::Error {
            ("500 Internal Server Error", r#"{"error":"mock"}"#)
        } else {
            if mode == Mode::Slow {
                tokio::time::sleep(Duration::from_secs(1)).await;
            }
            ("200 OK", self.body.as_str())
        };
        let headers = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
            body.len()
        );
        stream.write_all(headers.as_bytes()).await?;
        stream.write_all(body.as_bytes()).await?;
        stream.shutdown().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_preserves_keys_only_and_one_array_item() {
        let text =
            fixture(br#"{"user":"a","items":[{"ok":true,"id":867},{"extra":"b"}],"x":null}"#)
                .unwrap();
        assert_eq!(
            serde_json::from_str::<Value>(&text).unwrap(),
            serde_json::json!({"user":"","items":[{"ok":false,"id":0}],"x":null})
        );
        assert!(fixture(b"{").is_none());
        assert!(fixture(&[b' '; MAX + 1]).is_none());
    }
    async fn get(host: &str, path: &str, headers: &str) -> String {
        let mut s = TcpStream::connect(host).await.unwrap();
        s.write_all(format!("GET {path} HTTP/1.1\r\n{headers}\r\n\r\n").as_bytes())
            .await
            .unwrap();
        let mut reply = String::new();
        s.read_to_string(&mut reply).await.unwrap();
        reply
    }
    #[tokio::test]
    async fn modes_route_isolation_and_shutdown() {
        let server = Server::start(r#"{"x":0}"#.to_owned()).unwrap();
        let url = url::Url::parse(&server.url).unwrap();
        let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
        let headers = format!("Host: {host}");
        let response = get(host, url.path(), &headers).await;
        assert!(response.starts_with("HTTP/1.1 200") && response.ends_with(r#"{"x":0}"#));
        assert!(get(host, "/", &headers).await.starts_with("HTTP/1.1 404"));
        assert!(
            get(host, url.path(), "Host: example.invalid")
                .await
                .starts_with("HTTP/1.1 404")
        );
        assert!(
            get(host, url.path(), &format!("{headers}\r\nOrigin: null"))
                .await
                .starts_with("HTTP/1.1 404")
        );
        server.mode.send(Mode::Error).unwrap();
        assert!(
            get(host, url.path(), &headers)
                .await
                .starts_with("HTTP/1.1 500")
        );
        server.mode.send(Mode::Slow).unwrap();
        let start = std::time::Instant::now();
        assert!(
            get(host, url.path(), &headers)
                .await
                .starts_with("HTTP/1.1 200")
        );
        assert!(start.elapsed() >= Duration::from_secs(1));
        drop(server);
        tokio::task::yield_now().await;
        assert!(TcpStream::connect(host).await.is_err());
    }
}
