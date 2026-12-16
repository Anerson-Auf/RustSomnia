
mod auth;
mod builder_ext;
mod errors;
mod response;
mod tests;
pub use crate::auth::{ApiKeyLocation, Auth, AuthExt};
use crate::{builder_ext::RequestBuilderExt, response::RequestResponse};
use reqwest::{Client, Method, Url, header::HeaderMap};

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
}
impl Default for RequestEngine {
    fn default() -> Self {
        Self::new()
    }
}
impl RequestEngine {
    pub fn new() -> Self {
        Self {
            client: Client::new(),
        }
    }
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

        let response = req.send().await?;
        let elapsed = start.elapsed();

        let response = RequestResponse::from_response(response, elapsed).await?;

        Ok(response)
    }
}
