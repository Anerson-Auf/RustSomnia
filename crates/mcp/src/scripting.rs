use super::*;
use reqwest::header::{HeaderMap, HeaderName};

pub struct Connection {
    pub(super) url: Url,
    pub(super) headers: HeaderMap,
}

const UNSAFE: &str = "Invalid MCP script connection";

impl Connection {
    pub fn new(address: &str) -> Result<Self> {
        Ok(Self {
            url: endpoint(address)?,
            headers: HeaderMap::new(),
        })
    }

    /// Validate changes against the destination selected before the script ran.
    pub fn configure(mut self, address: &str, headers: &[(String, String)]) -> Result<Self> {
        let url = endpoint(address)?;
        if url.origin() != self.url.origin() || headers.len() > 64 {
            return Err(UNSAFE);
        }
        self.url = url;
        let mut budget = 32 * 1024usize;
        for (name, value) in headers {
            budget = budget.checked_sub(name.len() + value.len()).ok_or(UNSAFE)?;
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|_| UNSAFE)?;
            if self.headers.contains_key(&name)
                || name.as_str().starts_with("proxy-")
                || name.as_str().starts_with("mcp-")
                || matches!(
                    name.as_str(),
                    "cookie"
                        | "host"
                        | "connection"
                        | "content-length"
                        | "transfer-encoding"
                        | "upgrade"
                        | "te"
                        | "trailer"
                        | "expect"
                        | "content-type"
                        | "content-encoding"
                        | "accept"
                        | "keep-alive"
                )
            {
                return Err(UNSAFE);
            }
            let mut value = HeaderValue::from_str(value).map_err(|_| UNSAFE)?;
            value.set_sensitive(true);
            self.headers.insert(name, value);
        }
        Ok(self)
    }

    pub async fn connect(self, timeout: Duration) -> Result<Session> {
        Session::connect_inner(self, timeout, None).await
    }

    pub async fn connect_oauth<F, Fut>(
        self,
        timeout: Duration,
        origin: &str,
        access: F,
    ) -> Result<Session>
    where
        F: Fn() -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<String>> + Send + 'static,
    {
        if self.url.origin().ascii_serialization() != origin {
            return Err("OAuth login belongs to another origin");
        }
        if self.headers.contains_key("authorization") {
            return Err(UNSAFE);
        }
        Session::connect_inner(self, timeout, Some(Arc::new(move || Box::pin(access())))).await
    }
}

impl Session {
    /// Only expose public handshake fields and validated catalog entries.
    pub async fn script_catalog(&self) -> Result<Value> {
        let mut result = json!({
            "server":self.info["serverInfo"], "capabilities":self.info["capabilities"],
            "protocolVersion":self.info["protocolVersion"],
            "tools":[], "resources":[], "prompts":[], "resourceTemplates":[], "failures":{}
        });
        if let Some(instructions) = self.info.get("instructions") {
            result["instructions"] = instructions.clone();
        }
        for (key, text) in &self.catalog {
            let category = if key.starts_with("Resource ") {
                "resources"
            } else if key.starts_with("Prompt ") {
                "prompts"
            } else {
                "tools"
            };
            result[category]
                .as_array_mut()
                .ok_or(INVALID)?
                .push(serde_json::from_str(text).map_err(|_| INVALID)?);
        }
        if self.advertised[1] {
            match self.templates().await {
                Ok(items) => result["resourceTemplates"] = Value::Array(items),
                Err(message) => {
                    result["failures"]["resourceTemplates"] = json!({"message":message})
                }
            }
        }
        Ok(result)
    }

    async fn templates(&self) -> Result<Vec<Value>> {
        let mut params = json!({});
        let mut items = Vec::new();
        let mut seen = HashSet::new();
        let mut budget = LIMIT;
        for _ in 0..32 {
            let list = self.rpc("resources/templates/list", params).await?;
            for item in list["resourceTemplates"].as_array().ok_or(INVALID)? {
                if items.len() >= 1024 || !item["uriTemplate"].is_string() {
                    return Err(INVALID);
                }
                budget = budget.checked_sub(item.to_string().len()).ok_or(INVALID)?;
                items.push(item.clone());
            }
            let Some(cursor) = list.get("nextCursor") else {
                return Ok(items);
            };
            let cursor = cursor.as_str().ok_or(INVALID)?;
            if cursor.len() > 4096 || !seen.insert(cursor.to_string()) {
                return Err(INVALID);
            }
            params = json!({"cursor":cursor});
        }
        Err("Too many catalog pages")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scripts_cannot_replace_the_destination_or_protocol_headers() {
        let url = "https://example.test/mcp";
        for bad in [
            "http://127.0.0.1/mcp",
            "https://example.test:444/",
            "https://other.test",
        ] {
            assert!(Connection::new(url).unwrap().configure(bad, &[]).is_err());
        }
        for key in [
            "Host",
            "Content-Length",
            "MCP-Session-Id",
            "Proxy-Authorization",
            "Cookie",
            "Connection",
        ] {
            assert!(
                Connection::new(url)
                    .unwrap()
                    .configure(url, &[(key.into(), "bad".into())])
                    .is_err()
            );
        }
        assert!(
            Connection::new(url)
                .unwrap()
                .configure(url, &[("X-Test".into(), "ok\r\nHost: elsewhere".into())])
                .is_err()
        );
    }
}
