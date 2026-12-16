use std::time::Duration;

use reqwest::header::HeaderMap;

pub struct RequestResponse {
    status: u16,
    headers: HeaderMap,
    body: bytes::Bytes,
    elapsed: Duration,
    body_size: u64,
}
impl RequestResponse {
    pub fn status(&self) -> u16 {
        self.status
    }
    pub fn headers(&self) -> &HeaderMap {
        &self.headers
    }
    pub fn body(&self) -> &bytes::Bytes {
        &self.body
    }
    pub fn elapsed(&self) -> Duration {
        self.elapsed
    }
    pub fn body_size(&self) -> u64 {
        self.body_size
    }
    pub async fn from_response(
        response: reqwest::Response,
        elapsed: Duration,
    ) -> Result<Self, reqwest::Error> {
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        let body = response.bytes().await?;
        let body_size = body.len() as u64;

        Ok(Self {
            status,
            headers,
            body,
            elapsed,
            body_size,
        })
    }
}
