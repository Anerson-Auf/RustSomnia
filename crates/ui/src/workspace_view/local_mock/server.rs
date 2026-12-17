use super::routes::{Reply, Routes, Store};
use serde_json::Value;
use std::sync::Mutex;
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
    state: Arc<Mutex<Store>>,
    task: JoinHandle<()>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
impl Server {
    pub(super) fn reset(&self) {
        *self.state.lock().unwrap() = Store::default()
    }
    pub(super) fn start(routes: Routes) -> io::Result<Self> {
        let socket = std::net::TcpListener::bind("127.0.0.1:0")?;
        socket.set_nonblocking(true)?;
        let host = socket.local_addr()?.to_string();
        let listener = TcpListener::from_std(socket)?;
        let path = format!("/{}", Uuid::new_v4());
        let url = format!("http://{host}{path}");
        let (mode, rx) = watch::channel(Mode::Ok);
        let state = Arc::new(Mutex::new(Store::default()));
        let route = Arc::new(Route {
            routes,
            state: state.clone(),
            host,
            path,
        });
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
        Ok(Self {
            url,
            mode,
            task,
            state,
        })
    }
}
struct Route {
    routes: Routes,
    state: Arc<Mutex<Store>>,
    host: String,
    path: String,
}
impl Route {
    fn parse<'a>(&self, head: &'a [u8]) -> Option<(&'a str, &'a str, usize)> {
        let mut lines = std::str::from_utf8(head).ok()?.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let method = first.next()?;
        let target = first.next()?.strip_prefix(&self.path)?;
        if (!target.is_empty() && !target.starts_with(['/', '?']))
            || first.next() != Some("HTTP/1.1")
            || first.next().is_some()
        {
            return None;
        }
        let mut host = false;
        let mut len = None;
        for line in lines {
            let (key, value) = line.split_once(':')?;
            if !key.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-') {
                return None;
            }
            match key.to_ascii_lowercase().as_str() {
                "host" if !host && value.trim() == self.host => host = true,
                "host" | "origin" | "transfer-encoding" | "expect" => return None,
                "content-length" if len.is_none() => {
                    len = Some(value.trim().parse::<usize>().ok()?)
                }
                "content-length" => return None,
                _ => {}
            }
        }
        let len = len.unwrap_or(0);
        (host && len <= MAX).then_some((method, target, len))
    }
    async fn reply(&self, mut stream: TcpStream, mode: Mode) -> io::Result<()> {
        let mut buffer = [0; 8192];
        let mut n: usize = 0;
        let end = loop {
            let read = stream.read(&mut buffer[n..]).await?;
            if read == 0 {
                return Ok(());
            }
            let start = n.saturating_sub(3);
            n += read;
            if let Some(i) = buffer[start..n].windows(4).position(|s| s == b"\r\n\r\n") {
                break start + i;
            }
        };
        let Reply(status, body, extra) =
            if let Some((method, path, len)) = self.parse(&buffer[..end]) {
                let mut input = buffer[end + 4..n].to_vec();
                if input.len() > len {
                    return Ok(());
                }
                let received = input.len();
                input.resize(len, 0);
                stream.read_exact(&mut input[received..]).await?;
                if mode == Mode::Error {
                    Reply(500, r#"{"error":"mock"}"#.into(), String::new())
                } else {
                    if mode == Mode::Slow {
                        tokio::time::sleep(Duration::from_secs(1)).await
                    }
                    self.routes
                        .dispatch(method, path, &input, &mut self.state.lock().unwrap())
                }
            } else {
                Reply::empty(404)
            };
        let headers = format!(
            "HTTP/1.1 {status} Mock\r\n{extra}Content-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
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
    async fn create_read_query_and_reset_over_http() {
        let server = Server::start(Routes::parse(super::super::routes::EXAMPLE).unwrap()).unwrap();
        let url = url::Url::parse(&server.url).unwrap();
        let host = &url[url::Position::BeforeHost..url::Position::AfterPort];
        let headers = format!("Host: {host}");
        let orders = format!("{}/orders", url.path());
        let reply = get(host, &format!("{orders}?preview=1"), &headers).await;
        assert!(reply.contains("X-Mock: preview\r\n") && reply.ends_with("[]"));
        assert!(
            get(host, &orders, &headers)
                .await
                .starts_with("HTTP/1.1 404")
        );
        let mut s = TcpStream::connect(host).await.unwrap();
        let input = r#"{"total":7}"#;
        s.write_all(
            format!(
                "POST {orders} HTTP/1.1\r\n{headers}\r\nContent-Length: {}\r\n\r\n",
                input.len()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
        s.write_all(input.as_bytes()).await.unwrap();
        let mut reply = String::new();
        s.read_to_string(&mut reply).await.unwrap();
        assert!(reply.starts_with("HTTP/1.1 201"));
        let read = format!("{orders}/1");
        let read_back = get(host, &read, &headers).await;
        assert!(read_back.starts_with("HTTP/1.1 200"));
        let body = read_back.split_once("\r\n\r\n").unwrap().1;
        assert_eq!(
            serde_json::from_str::<Value>(body).unwrap(),
            serde_json::json!({"id":1,"total":7})
        );
        server.reset();
        assert!(get(host, &read, &headers).await.starts_with("HTTP/1.1 404"));
    }
    #[tokio::test]
    async fn modes_route_isolation_and_shutdown() {
        let server =
            Server::start(Routes::parse(&super::super::routes::initial(r#"{"x":0}"#)).unwrap())
                .unwrap();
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
