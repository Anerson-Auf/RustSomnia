use super::{BAD_AUTH, Result, SaslConfig, bearer, credential};
use reqwest::{Client, Url};
use serde::Deserialize;
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::sync::Mutex;

const LIMIT: usize = 64 * 1024;

#[derive(Deserialize)]
struct Grant {
    access_token: String,
    token_type: String,
    expires_in: Option<u64>,
    refresh_token: Option<String>,
}

struct Provider {
    client: Client,
    endpoint: Url,
    id: String,
    secret: String,
    scope: Option<String>,
    refresh: Option<String>,
    cached: Option<(String, Instant)>,
}

pub(super) fn valid_token(token: &str) -> bool {
    let value = token.trim_end_matches('=');
    !value.is_empty()
        && token.len() <= 16 * 1024
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"-._~+/".contains(&c))
}

fn endpoint(input: &str) -> Result<Url> {
    let url = Url::parse(input).map_err(|_| BAD_AUTH)?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
    {
        return Err(BAD_AUTH);
    }
    Ok(url)
}

fn client() -> Result<Client> {
    Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(12))
        .build()
        .map_err(|_| BAD_AUTH)
}

// OAuth client authentication uses form-encoded fields inside Basic.
fn encode(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

pub(super) fn mechanism(refresh: bool) -> Result<SaslConfig> {
    let scope = "RUSTSOMNIA_KAFKA_SCOPE";
    let provider = Arc::new(Mutex::new(Provider {
        client: client()?,
        endpoint: endpoint(&credential("RUSTSOMNIA_KAFKA_TOKEN_URL")?)?,
        id: credential("RUSTSOMNIA_KAFKA_CLIENT_ID")?,
        secret: credential("RUSTSOMNIA_KAFKA_CLIENT_SECRET")?,
        scope: std::env::var_os(scope)
            .map(|_| credential(scope))
            .transpose()?,
        refresh: refresh
            .then(|| credential("RUSTSOMNIA_KAFKA_REFRESH_TOKEN"))
            .transpose()?,
        cached: None,
    }));
    Ok(bearer(Arc::new(move || {
        let provider = provider.clone();
        Box::pin(async move { provider.lock().await.token().await.map_err(Into::into) })
    })))
}

impl Provider {
    async fn token(&mut self) -> Result<String> {
        let now = Instant::now();
        if let Some((token, until)) = &self.cached
            && *until > now
        {
            return Ok(token.clone());
        }
        let mut fields = if let Some(refresh) = &self.refresh {
            vec![
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh.as_str()),
            ]
        } else {
            vec![("grant_type", "client_credentials")]
        };
        if let Some(scope) = &self.scope {
            fields.push(("scope", scope));
        }
        let mut response = self
            .client
            .post(self.endpoint.clone())
            .basic_auth(encode(&self.id), Some(encode(&self.secret)))
            .form(&fields)
            .send()
            .await
            .map_err(|_| BAD_AUTH)?;
        if response.status() != reqwest::StatusCode::OK {
            return Err(BAD_AUTH);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| BAD_AUTH)? {
            if chunk.len() > LIMIT - bytes.len() {
                return Err(BAD_AUTH);
            }
            bytes.extend_from_slice(&chunk);
        }
        let grant: Grant = serde_json::from_slice(&bytes).map_err(|_| BAD_AUTH)?;
        if !grant.token_type.eq_ignore_ascii_case("bearer")
            || !valid_token(&grant.access_token)
            || grant.expires_in == Some(0)
        {
            return Err(BAD_AUTH);
        }
        if self.refresh.is_some()
            && let Some(next) = grant.refresh_token
        {
            if next.is_empty() || next.len() > 16 * 1024 || next.chars().any(char::is_control) {
                return Err(BAD_AUTH);
            }
            self.refresh = Some(next);
        }
        let ttl = grant.expires_in.unwrap_or(0).min(3600).saturating_sub(30);
        self.cached = Some((grant.access_token.clone(), now + Duration::from_secs(ttl)));
        Ok(grant.access_token)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    #[test]
    fn restricts_the_token_destination_and_bearer_format() {
        for url in [
            "http://localhost/token",
            "https://user@example.com/token",
            "https://issuer.example/#fragment",
        ] {
            assert!(endpoint(url).is_err());
        }
        assert!(endpoint("https://issuer.example/oauth/token").is_ok());
        for token in ["", "=", "a=b", "bearer token", "a\x01b"] {
            assert!(!valid_token(token));
        }
        assert!(valid_token("token-_.+/=="));
    }

    async fn issuer() -> (Provider, TcpListener) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server =
            Url::parse(&format!("http://{}/token", listener.local_addr().unwrap())).unwrap();
        (
            Provider {
                client: client().unwrap(),
                endpoint: server,
                id: "demo:app".into(),
                secret: "test+value".into(),
                refresh: None,
                scope: Some("read write".into()),
                cached: None,
            },
            listener,
        )
    }

    async fn reply(listener: &TcpListener, status: &str, body: &str) -> String {
        let (mut stream, _) = listener.accept().await.unwrap();
        let mut buf = vec![];
        while !buf.ends_with(b"\r\n\r\n") {
            buf.push(stream.read_u8().await.unwrap());
            assert!(buf.len() < 8192);
        }
        let headers = String::from_utf8(buf).unwrap();
        assert!(headers.starts_with("POST /token HTTP/"));
        let basic = STANDARD.encode("demo%3Aapp:test%2Bvalue");
        assert!(headers.contains(&format!("Basic {basic}\r\n")));
        let n: usize = headers
            .to_ascii_lowercase()
            .lines()
            .find_map(|s| s.strip_prefix("content-length: "))
            .unwrap()
            .parse()
            .unwrap();
        let mut buf = vec![0; n];
        stream.read_exact(&mut buf).await.unwrap();
        let msg = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(msg.as_bytes()).await.unwrap();
        String::from_utf8(buf).unwrap()
    }

    #[tokio::test]
    async fn requests_client_grants_and_caches_until_renewal() {
        let (mut auth, server) = issuer().await;
        let (token, body) = tokio::join!(
            auth.token(),
            reply(
                &server,
                "200 OK",
                r#"{"token_type":"Bearer","access_token":"sample","expires_in":900}"#
            )
        );
        assert_eq!(token.unwrap(), "sample");
        assert_eq!(body, "grant_type=client_credentials&scope=read+write");
        drop(server);
        assert_eq!(auth.token().await.unwrap(), "sample");
    }

    #[tokio::test]
    async fn rotates_refresh_tokens_and_rejects_redirects() {
        let (mut auth, server) = issuer().await;
        auth.refresh = Some("initial".into());
        let (token, body) = tokio::join!(
            auth.token(),
            reply(
                &server,
                "200 OK",
                r#"{"token_type":"bearer","access_token":"test","expires_in":1,"refresh_token":"rotated"}"#
            )
        );
        assert_eq!(token.unwrap(), "test");
        assert!(body.contains("grant_type=refresh_token&refresh_token=initial"));
        let (token, body) = tokio::join!(
            auth.token(),
            reply(&server, "307 Temporary Redirect\r\nLocation: /wrong", "")
        );
        assert_eq!(token, Err(BAD_AUTH));
        assert!(body.contains("refresh_token=rotated"));
        assert!(
            tokio::time::timeout(Duration::from_millis(100), server.accept())
                .await
                .is_err()
        );
    }
}
