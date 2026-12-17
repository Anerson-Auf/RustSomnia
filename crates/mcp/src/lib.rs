//! Interactive MCP tool discovery and explicit calls over Streamable HTTP and stdio.
mod scripting;
mod stdio;
use reqwest::{
    Client, Response,
    header::{ACCEPT, CONTENT_TYPE, HeaderValue},
    redirect::Policy,
};
pub use scripting::Connection;
use serde_json::{Value, json};
use std::sync::Arc;
use std::{
    collections::{BTreeMap, HashSet},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
pub use stdio::Launch;
use url::Url;

const LIMIT: usize = 1024 * 1024;
pub const VERSION: &str = "2025-11-25";
const SESSION: &str = "mcp-session-id";
const PROTOCOL: &str = "mcp-protocol-version";
const INVALID: &str = "Invalid MCP response";
const LOST: &str = "MCP session expired. Reconnect before calling again.";
const NETWORK: &str = "MCP connection failed";
type Result<T> = std::result::Result<T, &'static str>;

type Access =
    Arc<dyn Fn() -> std::pin::Pin<Box<dyn Future<Output = Result<String>> + Send>> + Send + Sync>;
struct Http {
    access: Option<Access>,
    http: Client,
    url: Url,
    session: Option<HeaderValue>,
    version: &'static str,
}

enum Transport {
    Http(Http),
    Stdio(stdio::Process),
}

pub struct Session {
    info: Arc<Value>,
    transport: Arc<Transport>,
    next: Arc<AtomicU64>,
    generation: u64,
    catalog: BTreeMap<String, String>,
    advertised: [bool; 3],
    activity: Arc<std::sync::Mutex<std::collections::VecDeque<String>>>,
}

fn endpoint(address: &str) -> Result<Url> {
    let error = "Use an HTTPS endpoint or loopback IP without credentials, query or fragment";
    let url = Url::parse(address.trim()).map_err(|_| error)?;
    let local = match url.host() {
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        _ => false,
    };
    if !(url.scheme() == "https" || url.scheme() == "http" && local)
        || url.password().is_some()
        || !url.username().is_empty()
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err(error);
    }
    Ok(url)
}

fn result(message: Value, id: u64) -> Result<Value> {
    if message["jsonrpc"] != "2.0" || message["id"].as_u64() != Some(id) {
        return Err(INVALID);
    }
    if message.get("error").is_some() {
        return Err("MCP server returned a JSON-RPC error");
    }
    if !message["result"].is_object() {
        return Err(INVALID);
    }
    Ok(message["result"].clone())
}

#[derive(Default)]
struct Events {
    line: Vec<u8>,
    data: Vec<u8>,
    cr: bool,
}
impl Events {
    fn push(&mut self, chunk: &[u8], id: u64) -> Result<Option<Value>> {
        for &c in chunk {
            let skip = self.cr && c == b'\n';
            self.cr = c == b'\r';
            if skip {
                continue;
            }
            if !matches!(c, b'\r' | b'\n') {
                self.line.push(c);
                continue;
            }
            if self.line.is_empty() {
                if self.data.is_empty() {
                    continue;
                }
                let msg: Value = serde_json::from_slice(&self.data).map_err(|_| INVALID)?;
                self.data.clear();
                if msg.get("id").is_none() && msg.get("method").is_some() {
                    continue;
                }
                return result(msg, id).map(Some);
            }
            if let Some(data) = self.line.strip_prefix(b"data:") {
                let data = data.strip_prefix(b" ").unwrap_or(data);
                if !data.is_empty() {
                    self.data.extend_from_slice(data);
                    self.data.push(b'\n');
                }
            }
            self.line.clear();
        }
        Ok(None)
    }
}
async fn parse(mut response: Response, id: u64) -> Result<Value> {
    let kind = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.split(';').next())
        .unwrap_or("")
        .trim();
    let sse = kind.eq_ignore_ascii_case("text/event-stream");
    if !sse && !kind.eq_ignore_ascii_case("application/json") {
        return Err("Expected MCP JSON or event stream");
    }
    let mut budget = LIMIT;
    let mut events = Events::default();
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| NETWORK)? {
        budget = budget
            .checked_sub(chunk.len())
            .ok_or("MCP reply exceeds 1 MiB")?;
        if sse {
            if let Some(value) = events.push(&chunk, id)? {
                return Ok(value);
            }
        } else {
            bytes.extend_from_slice(&chunk);
        }
    }
    result(serde_json::from_slice(&bytes).map_err(|_| INVALID)?, id)
}

impl Http {
    async fn authorize(&self, req: reqwest::RequestBuilder) -> Result<reqwest::RequestBuilder> {
        if let Some(access) = &self.access {
            let value = access().await?;
            if value.is_empty()
                || value.len() > 16384
                || !value.bytes().all(|b| b.is_ascii_graphic())
            {
                return Err("Invalid OAuth credential");
            }
            return Ok(req.bearer_auth(value));
        }
        Ok(req)
    }
    fn request(&self, req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        let mut req = req.header(PROTOCOL, self.version);
        if let Some(session) = &self.session {
            req = req.header(SESSION, session);
        }
        req
    }
    async fn post(&self, method: &str, params: Value, id: Option<u64>) -> Result<Response> {
        let mut message = json!({"jsonrpc":"2.0","method":method,"params":params});
        if let Some(id) = id {
            message["id"] = Value::from(id);
        }
        let mut req = self
            .http
            .post(self.url.clone())
            .header(ACCEPT, "application/json, text/event-stream");
        if method != "initialize" {
            req = self.request(req);
        }
        let response = self
            .authorize(req)
            .await?
            .json(&message)
            .send()
            .await
            .map_err(|_| NETWORK)?;
        if response.status().as_u16() == 404 && self.session.is_some() {
            return Err(LOST);
        }
        if !response.status().is_success() {
            return Err("MCP server refused the request");
        }
        Ok(response)
    }

    async fn initialize(mut self, params: Value) -> Result<(Self, Value)> {
        let init = self.post("initialize", params, Some(1)).await?;
        if let Some(id) = init.headers().get(SESSION) {
            if id.is_empty() || id.len() > 1024 || !id.as_bytes().iter().all(u8::is_ascii_graphic) {
                return Err(INVALID);
            }
            let mut secret = id.clone();
            secret.set_sensitive(true);
            self.session = Some(secret);
        }
        let info = parse(init, 1).await?;
        Ok((self, info))
    }
}

impl Session {
    async fn rpc(&self, name: &str, params: Value) -> Result<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let start = std::time::Instant::now();
        let reply = match &*self.transport {
            Transport::Http(http) => match http.post(name, params, Some(id)).await {
                Ok(response) => parse(response, id).await,
                Err(e) => Err(e),
            },
            Transport::Stdio(io) => io.send(name, params, Some(id)).await,
        };
        let mut log = self.activity.lock().unwrap_or_else(|e| e.into_inner());
        if log.len() == 128 {
            log.pop_front();
        }
        log.push_back(format!(
            "#{id}  {name}  {} ms  {}",
            start.elapsed().as_millis(),
            if reply.is_ok() { "OK" } else { "Error" }
        ));
        reply
    }

    pub fn activity(&self) -> String {
        self.activity
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    }

    pub async fn connect(address: &str, timeout: Duration) -> Result<Self> {
        Connection::new(address)?.connect(timeout).await
    }

    pub async fn connect_oauth<F, Fut>(
        address: &str,
        timeout: Duration,
        origin: &str,
        access: F,
    ) -> Result<Self>
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String>> + Send + 'static,
    {
        Connection::new(address)?
            .connect_oauth(timeout, origin, access)
            .await
    }

    async fn connect_inner(
        connection: Connection,
        timeout: Duration,
        access: Option<Access>,
    ) -> Result<Self> {
        let Connection { url, headers } = connection;
        let http = Client::builder()
            .default_headers(headers)
            .no_proxy()
            .redirect(Policy::none())
            .referer(false)
            .timeout(timeout)
            .build()
            .map_err(|_| NETWORK)?;
        Self::initialize(Transport::Http(Http {
            access,
            http,
            url,
            session: None,
            version: VERSION,
        }))
        .await
    }

    /// Starts a trusted executable with the privileges of the current user.
    /// Callers must get permission for this exact program and argument list.
    pub async fn spawn(launch: Launch, timeout: Duration) -> Result<Self> {
        Self::initialize(Transport::Stdio(stdio::Process::start(launch, timeout)?)).await
    }

    async fn initialize(transport: Transport) -> Result<Self> {
        let params = json!({
            "protocolVersion":VERSION, "capabilities":{},
            "clientInfo":{"name":"RustSomnia","version":env!("CARGO_PKG_VERSION")}
        });
        let (mut transport, info) = match transport {
            Transport::Http(http) => {
                let (http, info) = http.initialize(params).await?;
                (Transport::Http(http), info)
            }
            Transport::Stdio(io) => {
                let info = io.send("initialize", params, Some(1)).await?;
                (Transport::Stdio(io), info)
            }
        };
        let version = match info["protocolVersion"].as_str() {
            Some(VERSION) => VERSION,
            Some("2025-06-18") => "2025-06-18",
            Some("2025-03-26") => "2025-03-26",
            _ => return Err("Unsupported MCP protocol version"),
        };
        let advertised =
            ["tools", "resources", "prompts"].map(|k| info["capabilities"][k].is_object());
        if !advertised.contains(&true) {
            return Err("No supported MCP capabilities");
        }
        match &mut transport {
            Transport::Http(http) => {
                http.version = version;
                let ready = http
                    .post("notifications/initialized", json!({}), None)
                    .await?;
                if ready.status().as_u16() != 202 {
                    return Err(INVALID);
                }
            }
            Transport::Stdio(io) => {
                io.send("notifications/initialized", json!({}), None)
                    .await?;
            }
        }
        Self {
            info: Arc::new(info),
            transport: Arc::new(transport),
            advertised,
            next: Arc::new(AtomicU64::new(2)),
            activity: Default::default(),
            generation: 0,
            catalog: BTreeMap::new(),
        }
        .discover()
        .await
    }

    pub async fn refresh(&self) -> Result<Self> {
        Self {
            info: self.info.clone(),
            transport: self.transport.clone(),
            advertised: self.advertised,
            next: self.next.clone(),
            activity: self.activity.clone(),
            generation: 0,
            catalog: BTreeMap::new(),
        }
        .discover()
        .await
    }

    pub fn disconnected(&self) -> bool {
        matches!(&*self.transport, Transport::Stdio(io) if io.closed())
    }

    /// Signals tool catalog changes. Closing the channel indicates server exit.
    pub fn changes(&self) -> Option<tokio::sync::watch::Receiver<u64>> {
        match &*self.transport {
            Transport::Stdio(io) => Some(io.changes()),
            Transport::Http(_) => None,
        }
    }

    pub fn catalog_changed(&self) -> bool {
        matches!(&*self.transport,Transport::Stdio(io) if io.generation()!=self.generation)
    }

    async fn discover(mut self) -> Result<Self> {
        if let Transport::Stdio(io) = &*self.transport {
            self.generation = io.generation();
        }
        let mut budget = 2 * LIMIT;
        for (enabled, kind) in self
            .advertised
            .into_iter()
            .zip(["tools", "resources", "prompts"])
        {
            if enabled {
                self.discover_kind(kind, &mut budget).await?;
            }
        }
        Ok(self)
    }

    async fn discover_kind(&mut self, kind: &str, budget: &mut usize) -> Result<()> {
        let mut params = json!({});
        let mut seen = HashSet::new();
        for _ in 0..32 {
            let list = self.rpc(&format!("{kind}/list"), params).await?;
            for item in list[kind].as_array().ok_or(INVALID)? {
                let name = item[if kind == "resources" { "uri" } else { "name" }]
                    .as_str()
                    .ok_or(INVALID)?;
                if name.is_empty()
                    || name.len() > 4096
                    || name.chars().any(|c| {
                        c.is_control()
                            || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
                {
                    return Err(INVALID);
                }
                let key = match kind {
                    "resources" => format!("Resource {name}"),
                    "prompts" => format!("Prompt {name}"),
                    _ if name.len() <= 128
                        && name
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
                        && item["inputSchema"].is_object() =>
                    {
                        name.into()
                    }
                    _ => return Err("Invalid MCP tool definition"),
                };
                let text = serde_json::to_string(item).map_err(|_| INVALID)?;
                *budget = budget
                    .checked_sub(text.len())
                    .ok_or("Catalog exceeds 2 MiB")?;
                if self.catalog.len() >= 1024 || self.catalog.insert(key, text).is_some() {
                    return Err("Duplicate entry or too many items");
                }
            }
            let Some(cursor) = list.get("nextCursor") else {
                return Ok(());
            };
            let cursor = cursor.as_str().ok_or(INVALID)?;
            if cursor.len() > 4096 || !seen.insert(cursor.to_owned()) {
                return Err(INVALID);
            }
            params = json!({"cursor":cursor});
        }
        Err("Too many catalog pages")
    }
    pub fn entries(&self) -> impl Iterator<Item = &str> {
        self.catalog.keys().map(String::as_str)
    }
    pub fn tools(&self) -> impl Iterator<Item = &str> {
        self.entries().filter(|n| !n.contains(' '))
    }
    pub fn definition(&self, name: &str) -> Option<&str> {
        self.catalog.get(name).map(String::as_str)
    }

    pub async fn inspect(&self, item: &str, arguments: &str) -> Result<String> {
        if self.catalog_changed() || !self.catalog.contains_key(item) {
            return Err("Refresh and select a listed item");
        }
        if arguments.len() > 256 * 1024 {
            return Err("Input exceeds 256 KiB");
        }
        let result = if let Some(uri) = item.strip_prefix("Resource ") {
            // Treat the URI as an opaque server identifier. Never resolve it locally.
            self.rpc("resources/read", json!({"uri":uri})).await?
        } else if let Some(name) = item.strip_prefix("Prompt ") {
            let args: BTreeMap<String, String> =
                serde_json::from_str(arguments).map_err(|_| "Use string arguments for prompts")?;
            self.rpc("prompts/get", json!({"name":name,"arguments":args}))
                .await?
        } else {
            return self.call(item, arguments).await;
        };
        serde_json::to_string(&result).map_err(|_| INVALID)
    }
    pub fn endpoint(&self) -> &str {
        match &*self.transport {
            Transport::Http(http) => http.url.as_str(),
            Transport::Stdio(io) => io.program(),
        }
    }
    pub async fn call(&self, name: &str, arguments: &str) -> Result<String> {
        if self.catalog_changed() {
            return Err("Tool list changed. Refresh before calling");
        }
        if name.contains(' ') || !self.catalog.contains_key(name) {
            return Err("Select a listed tool");
        }
        if arguments.len() > 256 * 1024 {
            return Err("Tool input exceeds 256 KiB");
        }
        let args: Value = serde_json::from_str(arguments).map_err(|_| "Enter a JSON object")?;
        if !args.is_object() {
            return Err("Enter a JSON object");
        }
        let reply = self
            .rpc("tools/call", json!({"name":name,"arguments":args}))
            .await?;
        serde_json::to_string(&reply).map_err(|_| INVALID)
    }

    pub async fn close(&self) {
        match &*self.transport {
            Transport::Http(http) if http.session.is_some() => {
                let _ = tokio::time::timeout(Duration::from_secs(3), async {
                    let request = http.request(http.http.delete(http.url.clone()));
                    if let Ok(request) = http.authorize(request).await {
                        let _ = request.send().await;
                    }
                })
                .await;
            }
            Transport::Stdio(io) => io.close().await,
            _ => {}
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ignore_notifications_and_decode_split_events() {
        let mut parser = Events::default();
        for part in [
            ":ping\r",
            "\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\"}\n\n",
            "data: {\"jsonrpc\":\"2.0\",\r\ndata: \"id\":2,",
        ] {
            assert!(parser.push(part.as_bytes(), 2).unwrap().is_none());
        }
        assert_eq!(
            parser.push(b"\"result\":{}}\r\n\r\n", 2).unwrap(),
            Some(json!({}))
        );
        assert!(result(json!({"jsonrpc":"2.0","id":3,"result":{}}), 2).is_err());
    }
    #[test]
    fn reject_unsafe_endpoints() {
        for value in [
            "file:///tmp/x",
            "http://example.org/",
            "https://u:p@example.org/",
            "https://example.org/?key=x",
        ] {
            assert!(endpoint(value).is_err());
        }
        assert!(endpoint("http://[::1]:8000/mcp").is_ok());
    }
}
