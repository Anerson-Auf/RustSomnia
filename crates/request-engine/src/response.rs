use std::{
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::io::AsyncWriteExt;

use reqwest::header::HeaderMap;

pub struct RequestResponse {
    status: u16,
    headers: HeaderMap,
    body: bytes::Bytes,
    elapsed: Duration,
    body_size: u64,
    pub headers_elapsed: Duration,
    pub dns: Duration,
    pub connect: Duration,
    pub details: String,
    pub full_body: Option<Arc<Mutex<std::fs::File>>>,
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
    ) -> eyre::Result<Self> {
        Self::read(response, elapsed, None).await
    }
    pub(crate) async fn read(
        mut response: reqwest::Response,
        elapsed: Duration,
        preview_only: Option<usize>,
    ) -> eyre::Result<Self> {
        let status = response.status().as_u16();
        let headers = response.headers().clone();
        const PREVIEW: usize = 512 * 1024;
        let keep = preview_only.unwrap_or(PREVIEW).min(PREVIEW);
        const LIMIT: u64 = 512 * 1024 * 1024;
        let started = Instant::now();
        let mut body = Vec::new();
        let mut body_size = 0u64;
        let mut disk = None;
        while let Some(bytes) = response.chunk().await? {
            body_size += bytes.len() as u64;
            eyre::ensure!(body_size <= LIMIT, "Response exceeds 512 MiB");
            if preview_only.is_none() && disk.is_none() && body_size > PREVIEW as u64 {
                let mut file = tokio::fs::File::from_std(tempfile::tempfile()?);
                file.write_all(&body).await?;
                disk = Some(file);
            }
            if let Some(file) = &mut disk {
                file.write_all(&bytes).await?
            }
            body.extend_from_slice(&bytes[..bytes.len().min(keep - body.len())]);
        }
        let full_body = if let Some(mut file) = disk {
            file.flush().await?;
            Some(Arc::new(Mutex::new(file.into_std().await)))
        } else {
            None
        };
        Ok(Self {
            status,
            headers,
            body: body.into(),
            body_size,
            headers_elapsed: elapsed,
            dns: Duration::ZERO,
            connect: Duration::ZERO,
            details: String::new(),
            full_body,
            elapsed: elapsed + started.elapsed(),
        })
    }
}
