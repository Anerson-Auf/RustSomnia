use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ExecutionResponse {
    pub status: u16,
    pub headers: Vec<ResponseHeader>,
    pub body: Vec<u8>,
    pub elapsed: Duration,
}

#[derive(Debug, Clone)]
pub struct ResponseHeader {
    pub name: String,
    pub value: String,
}
