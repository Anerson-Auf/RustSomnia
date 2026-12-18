mod auth;
mod cookies;
mod trace;
pub use cookies::SessionCookies;
mod builder_ext;
mod errors;
pub use errors::ResponseTooLarge;
mod response;
mod tests;
pub use crate::auth::{ApiKeyLocation, Auth, AuthExt};
use crate::{builder_ext::RequestBuilderExt, response::RequestResponse};
use reqwest::{Client, Method, Url, header::HeaderMap, redirect::Policy};

pub struct MultipartField {
    pub name: String,
    pub value: MultipartValue,
}

pub enum MultipartValue {
    Text(String),
    File(std::path::PathBuf),
}
pub enum Body {
    Raw(String),
    Json(serde_json::Value),
    Form(Vec<(String, String)>),
    Multipart(Vec<MultipartField>),
    Binary(Vec<u8>),
    File(tokio::fs::File),
}

pub struct Request {
    pub method: Method,
    pub base_url: Url,
    pub headers: Option<HeaderMap>,
    pub body: Option<Body>,
    pub timeout: Option<std::time::Duration>,
    pub query: Option<Vec<(String, String)>>,
    pub auth: Option<Auth>,
}

pub struct RequestEngine {
    client: Client,
    cookies: std::sync::Arc<SessionCookies>,
    preview_only: Option<usize>,
}
impl Default for RequestEngine {
    fn default() -> Self {
        Self::new()
    }
}
impl RequestEngine {
    pub fn new() -> Self {
        let cookies = std::sync::Arc::new(SessionCookies::default());
        Self::configured(cookies, None, None, None).expect("initialize HTTP client")
    }
    pub fn with_transport(
        &self,
        proxy: Option<&str>,
        identity: Option<&[u8]>,
        ca: Option<&[u8]>,
    ) -> Result<Self, reqwest::Error> {
        Self::configured(self.cookies.clone(), proxy, identity, ca)
    }
    fn configured(
        cookies: std::sync::Arc<SessionCookies>,
        proxy: Option<&str>,
        identity: Option<&[u8]>,
        ca: Option<&[u8]>,
    ) -> Result<Self, reqwest::Error> {
        let mut builder = Client::builder();
        // Keep unit test fixtures on loopback even with a system proxy enabled.
        #[cfg(test)]
        {
            builder = builder.no_proxy();
        }
        if let Some(proxy) = proxy {
            builder = builder.proxy(reqwest::Proxy::all(proxy)?);
        }
        if let Some(pem) = identity {
            builder = builder.identity(reqwest::Identity::from_pem(pem)?);
        }
        if let Some(pem) = ca {
            builder = builder.tls_certs_merge(reqwest::Certificate::from_pem_bundle(pem)?);
        }
        let client = builder
            .dns_resolver(std::sync::Arc::new(trace::Meter))
            .connector_layer(trace::Meter)
            .cookie_provider(cookies.clone())
            .referer(false)
            .redirect(Policy::custom(|attempt| {
                trace::redirect(attempt.status().as_u16(), attempt.url());
                // Custom headers and replayable bodies can both carry credentials.
                if attempt
                    .previous()
                    .first()
                    .is_some_and(|url| url.origin() == attempt.url().origin())
                {
                    Policy::default().redirect(attempt)
                } else {
                    attempt.stop()
                }
            }))
            .build()?;
        Ok(Self {
            client,
            cookies,
            preview_only: None,
        })
    }

    /// Share the session and pool, but discard response bytes beyond the preview.
    pub fn preview_only(&self, limit: usize) -> Self {
        Self {
            client: self.client.clone(),
            cookies: self.cookies.clone(),
            preview_only: Some(limit),
        }
    }

    pub fn cookies(&self) -> &SessionCookies {
        &self.cookies
    }

    pub fn client(&self) -> &Client {
        &self.client
    }

    /// Follows redirects within the original HTTP origin. A change of scheme,
    /// host or effective port returns the 3xx response for the caller to inspect.
    pub async fn execute(&self, request: Request) -> eyre::Result<RequestResponse> {
        let req = self
            .client
            .request(request.method, request.base_url)
            .apply_query(request.query.as_deref())
            .apply_headers(request.headers)
            .apply_auth(request.auth)
            .apply_timeout(request.timeout)
            .apply_body(request.body)
            .await?;

        let start = std::time::Instant::now();

        let built = req.build().map_err(reqwest::Error::without_url)?;
        let mut sent = format!(
            "{} {}{}\n",
            built.method(),
            built.url().origin().ascii_serialization(),
            built.url().path()
        );
        for (name, _) in built.headers() {
            sent.push_str(&format!("{name}: [hidden]\n"))
        }
        if let Some(body) = built.body() {
            sent.push_str(&body.as_bytes().map_or_else(
                || "Streamed body".into(),
                |bytes| format!("Body · {} bytes", bytes.len()),
            ))
        }
        let trace = std::sync::Arc::new(std::sync::Mutex::new(trace::Trace::default()));
        let response = trace::CURRENT
            .scope(trace.clone(), self.client.execute(built))
            .await
            .map_err(reqwest::Error::without_url)?;
        let elapsed = start.elapsed();

        let peer = response
            .remote_addr()
            .map(|p| p.to_string())
            .unwrap_or_default();
        let protocol = format!("{:?}", response.version());
        let mut response = RequestResponse::read(response, elapsed, self.preview_only).await?;
        let info = trace.lock().unwrap_or_else(|e| e.into_inner());
        response.dns = info.dns;
        response.connect = info.connect;
        response.details = format!(
            "{} · {}\n\nRequest before dispatch · values hidden\n{}\n\nRedirect targets ({})\n{}",
            protocol,
            peer,
            sent,
            info.redirects.len(),
            info.redirects.join("\n")
        );

        Ok(response)
    }
}
