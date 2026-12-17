use super::*;
use tonic::metadata::{Ascii, KeyAndValueRef, MetadataKey, MetadataMap, MetadataValue};

pub struct Reply {
    pub json: String,
    pub metadata: String,
}

#[derive(Default)]
pub struct CallOptions {
    headers: MetadataMap,
    pub(super) limit: Option<Duration>,
}

impl CallOptions {
    pub fn parse(json: &str, seconds: &str) -> Result<Self> {
        let mut headers = MetadataMap::new();
        if json.len() > 8192 {
            return Err("Metadata exceeds 8 KiB".into());
        }
        if !json.trim().is_empty() {
            let map: BTreeMap<String, String> =
                serde_json::from_str(json).map_err(|_| "Use a JSON object with string metadata")?;
            for (name, value) in map {
                if name.starts_with("grpc-")
                    || name.ends_with("-bin")
                    || name.bytes().any(|b| {
                        !b.is_ascii_lowercase() && !b.is_ascii_digit() && !b"-_.".contains(&b)
                    })
                    || matches!(
                        name.as_str(),
                        "host"
                            | "te"
                            | "connection"
                            | "content-length"
                            | "transfer-encoding"
                            | "content-type"
                            | "trailer"
                            | "upgrade"
                    )
                {
                    return Err("Reserved or invalid metadata key".into());
                }
                let key = MetadataKey::<Ascii>::from_bytes(name.as_bytes())
                    .map_err(|_| "Invalid metadata key")?;
                let value = MetadataValue::try_from(value.as_str())
                    .map_err(|_| "Invalid metadata value")?;
                headers.insert(key, value);
            }
        }
        let limit = if seconds.trim().is_empty() {
            None
        } else {
            let n = seconds
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|n| (1..=3600).contains(n))
                .ok_or("Deadline must be 1 to 3600 seconds")?;
            Some(Duration::from_secs(n))
        };
        Ok(Self { headers, limit })
    }
    pub(super) fn wrap<T>(self, body: T) -> Request<T> {
        let mut request = Request::new(body);
        *request.metadata_mut() = self.headers;
        if let Some(duration) = self.limit {
            request.set_timeout(duration);
        }
        request
    }
}

pub(super) async fn bounded<T>(
    limit: Option<Duration>,
    task: impl Future<Output = Result<T>>,
) -> Result<T> {
    if let Some(limit) = limit {
        tokio::time::timeout(limit, task)
            .await
            .map_err(|_| "gRPC deadline exceeded")?
    } else {
        task.await
    }
}

pub(super) fn display(map: &MetadataMap) -> Vec<(String, String)> {
    map.iter()
        .take(128)
        .map(|pair| match pair {
            KeyAndValueRef::Ascii(key, value) => {
                let k = key.as_str();
                let text = if ["authorization", "cookie", "token", "key", "secret"]
                    .iter()
                    .any(|word| k.contains(word))
                {
                    "[hidden]"
                } else {
                    value.to_str().unwrap_or("[binary]")
                };
                (k.to_owned(), text.chars().take(1024).collect())
            }
            KeyAndValueRef::Binary(k, _) => (k.to_string(), "[binary]".into()),
        })
        .collect()
}

pub(super) fn finish(headers: Vec<(String, String)>, trailers: Option<MetadataMap>) -> String {
    let trailers = trailers.as_ref().map(display).unwrap_or_default();
    serde_json::to_string_pretty(&serde_json::json!({"headers":headers,"trailers":trailers}))
        .unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_reserved_headers_and_hides_credentials() {
        for value in [
            r#"{"host":"other"}"#,
            r#"{"grpc-timeout":"1m"}"#,
            r#"{"foo":"\n"}"#,
            r#"{"foo-bin":"a"}"#,
        ] {
            assert!(CallOptions::parse(value, "").is_err());
        }
        assert!(CallOptions::parse("", "3601").is_err());
        let opts = CallOptions::parse(r#"{"x-token":"private","x-tag":"ok"}"#, "2").unwrap();
        let data = finish(Vec::new(), Some(opts.headers));
        assert!(data.contains("ok") && !data.contains("private"));
    }

    #[tokio::test]
    async fn deadline_also_bounds_stalled_streams() {
        let result = bounded::<()>(Some(Duration::from_millis(5)), std::future::pending()).await;
        assert!(result.unwrap_err().contains("deadline"));
    }
}
