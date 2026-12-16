mod auth;
mod cookies;
pub use cookies::SessionCookies;
mod builder_ext;
mod errors;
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
            .cookie_provider(cookies.clone())
            .referer(false)
            .redirect(Policy::custom(|attempt| {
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
        Ok(Self { client, cookies })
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

        let response = req.send().await.map_err(reqwest::Error::without_url)?;
        let elapsed = start.elapsed();

        let response = RequestResponse::from_response(response, elapsed).await?;

        Ok(response)
    }
}
