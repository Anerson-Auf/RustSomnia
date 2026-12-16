use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ExecutionResponse {
    pub status: u16,
    pub headers: Vec<ResponseHeader>,
    pub body: Vec<u8>,
    pub body_size: u64,
    pub headers_elapsed: Duration,
    pub dns: Duration,
    pub connect: Duration,
    pub details: String,
    /// Full content for responses larger than the in-memory preview.
    pub full_body: Option<std::sync::Arc<std::sync::Mutex<std::fs::File>>>,
    pub elapsed: Duration,
}

#[derive(Debug, Clone)]
pub struct ResponseHeader {
    pub name: String,
    pub value: String,
}
