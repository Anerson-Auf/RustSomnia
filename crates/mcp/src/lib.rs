//! Interactive MCP tool discovery and explicit calls over Streamable HTTP.
use reqwest::{
    Client, Response,
    header::{ACCEPT, CONTENT_TYPE, HeaderValue},
    redirect::Policy,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};
use url::Url;

const LIMIT: usize = 1024 * 1024;
const VERSION: &str = "2025-11-25";
const SESSION: &str = "mcp-session-id";
const PROTOCOL: &str = "mcp-protocol-version";
const INVALID: &str = "Invalid MCP response";
const LOST: &str = "MCP session expired. Reconnect before calling again.";
const NETWORK: &str = "MCP connection failed";
type Result<T> = std::result::Result<T, &'static str>;

pub struct Session {
    http: Client,
    url: Url,
    session: Option<HeaderValue>,
    version: &'static str,
    next: AtomicU64,
    tools: BTreeMap<String, String>,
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

impl Session {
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
        let response = req.json(&message).send().await.map_err(|_| NETWORK)?;
        if response.status().as_u16() == 404 && self.session.is_some() {
            return Err(LOST);
        }
        if !response.status().is_success() {
            return Err("MCP server refused the request");
        }
        Ok(response)
    }

    async fn rpc(&self, name: &str, params: Value) -> Result<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        parse(self.post(name, params, Some(id)).await?, id).await
    }

    /// Initialize once and discover all pages. No remote tool runs during discovery.
    pub async fn connect(address: &str, timeout: Duration) -> Result<Self> {
        let url = endpoint(address)?;
        let http = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .referer(false)
            .timeout(timeout)
            .build()
            .map_err(|_| NETWORK)?;
        let mut client = Self {
            http,
            url,
            session: None,
            version: VERSION,
            next: AtomicU64::new(2),
            tools: BTreeMap::new(),
        };
        let init=client.post("initialize",json!({"protocolVersion":VERSION,"capabilities":{},"clientInfo":{"name":"RustSomnia","version":env!("CARGO_PKG_VERSION")}}),Some(1)).await?;
        if let Some(id) = init.headers().get(SESSION) {
            if id.is_empty() || id.len() > 1024 || !id.as_bytes().iter().all(u8::is_ascii_graphic) {
                return Err(INVALID);
            }
            let mut secret = id.clone();
            secret.set_sensitive(true);
            client.session = Some(secret);
        }
        let info = parse(init, 1).await?;
        client.version = match info["protocolVersion"].as_str() {
            Some(VERSION) => VERSION,
            Some("2025-06-18") => "2025-06-18",
            Some("2025-03-26") => "2025-03-26",
            _ => return Err("Unsupported MCP protocol version"),
        };
        if !info["capabilities"]["tools"].is_object() {
            return Err("Server does not advertise tools");
        }
        let ready = client
            .post("notifications/initialized", json!({}), None)
            .await?;
        if ready.status().as_u16() != 202 {
            return Err(INVALID);
        }
        let mut params = json!({});
        let mut seen = HashSet::new();
        let mut budget = 2 * LIMIT;
        for _ in 0..32 {
            let list = client.rpc("tools/list", params).await?;
            for tool in list["tools"].as_array().ok_or(INVALID)? {
                let name = tool["name"].as_str().ok_or(INVALID)?;
                if name.is_empty()
                    || name.len() > 128
                    || !name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
                    || !tool["inputSchema"].is_object()
                {
                    return Err("Invalid MCP tool definition");
                }
                let text = serde_json::to_string(&tool).map_err(|_| INVALID)?;
                budget = budget
                    .checked_sub(text.len())
                    .ok_or("Tool catalog exceeds 2 MiB")?;
                if client.tools.len() >= 1024 || client.tools.insert(name.into(), text).is_some() {
                    return Err("Duplicate tool or too many tools");
                }
            }
            let Some(cursor) = list.get("nextCursor") else {
                return Ok(client);
            };
            let cursor = cursor.as_str().ok_or(INVALID)?;
            if cursor.len() > 4096 || !seen.insert(cursor.to_owned()) {
                return Err(INVALID);
            }
            params = json!({"cursor":cursor});
        }
        Err("Too many tool pages")
    }
    pub fn tools(&self) -> impl Iterator<Item = &str> {
        self.tools.keys().map(String::as_str)
    }
    pub fn definition(&self, name: &str) -> Option<&str> {
        self.tools.get(name).map(String::as_str)
    }
    pub fn endpoint(&self) -> &str {
        self.url.as_str()
    }
    pub async fn call(&self, name: &str, arguments: &str) -> Result<String> {
        if !self.tools.contains_key(name) {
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
        if self.session.is_some() {
            let _ = self
                .request(self.http.delete(self.url.clone()))
                .timeout(Duration::from_secs(3))
                .send()
                .await;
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
