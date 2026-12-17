//! Native public clients, authorization code + PKCE, RFC 8252 loopback redirect.
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use insomnia_storage::SqliteWorkspaceRepository as Db;
use insomnia_ui::bridge::Login;
use reqwest::{Client, Url};
use ring::{
    digest::{SHA256, digest},
    rand::{SecureRandom, SystemRandom},
};
use serde::{Deserialize, Serialize};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    time::timeout,
};
use uuid::Uuid;

#[derive(Serialize, Deserialize)]
struct Grant {
    endpoint: String,
    client: String,
    access: String,
    refresh: Option<String>,
    expiry: Option<u64>,
}
#[derive(Deserialize)]
struct Tokens {
    access_token: String,
    refresh_token: Option<String>,
    expires_in: Option<u64>,
    token_type: String,
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn secure(s: &str) -> Result<Url, String> {
    let u = Url::parse(s).map_err(|_| "Invalid OAuth endpoint")?;
    if u.scheme() != "https"
        || !u.username().is_empty()
        || u.password().is_some()
        || u.fragment().is_some()
    {
        return Err("Use HTTPS endpoints without credentials or fragments".into());
    }
    Ok(u)
}
fn nonce() -> Result<String, String> {
    let mut bytes = [0; 32];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| "Randomness unavailable")?;
    Ok(B64.encode(bytes))
}
fn challenge(verifier: &str) -> String {
    B64.encode(digest(&SHA256, verifier.as_bytes()))
}
#[derive(Debug, PartialEq, Eq)]
enum Callback {
    Code(String),
    Refused(&'static str),
}

// Only a complete response for this attempt may finish the login, including a refusal.
fn callback(request: &str, redirect: &Url, state: &str, issuer: &str) -> Option<Callback> {
    let (headers, _) = request.split_once("\r\n\r\n")?;
    let mut lines = headers.split("\r\n");
    let (path, version) = lines.next()?.strip_prefix("GET ")?.split_once(' ')?;
    if !matches!(version, "HTTP/1.1" | "HTTP/1.0")
        || !path.starts_with("/callback?")
        || path.contains('#')
    {
        return None;
    }
    let mut host = None;
    for line in lines {
        let (key, value) = line.split_once(':')?;
        if key.trim() != key || key.is_empty() {
            return None;
        }
        if key.eq_ignore_ascii_case("host") && host.replace(value.trim()).is_some() {
            return None;
        }
    }
    if host? != redirect.authority() {
        return None;
    }
    let url = redirect.join(path).ok()?;
    if url.origin() != redirect.origin() || url.path() != "/callback" {
        return None;
    }
    let mut params = std::collections::HashMap::new();
    for (k, v) in url.query_pairs() {
        if params.insert(k, v).is_some() {
            return None;
        }
    }
    if params.get("state")? != state || params.get("iss").is_some_and(|iss| iss != issuer) {
        return None;
    }
    match (params.get("code"), params.get("error")) {
        (Some(code), None) if !code.is_empty() => Some(Callback::Code(code.to_string())),
        (None, Some(error)) if !error.is_empty() => {
            Some(Callback::Refused(if error == "access_denied" {
                "OAuth sign-in declined"
            } else {
                "OAuth sign-in failed"
            }))
        }
        _ => None,
    }
}
async fn exchange(endpoint: &str, params: &[(&str, &str)]) -> Result<Tokens, String> {
    let client = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| "OAuth client unavailable")?;
    let mut r = client
        .post(secure(endpoint)?)
        .form(params)
        .send()
        .await
        .map_err(|_| "Cannot reach OAuth token endpoint")?;
    if !r.status().is_success() {
        return Err(format!(
            "OAuth endpoint returned {}. Sign in again.",
            r.status()
        ));
    }
    let mut data = Vec::new();
    while let Some(b) = r.chunk().await.map_err(|_| "Token read failed")? {
        if data.len() + b.len() > 256 * 1024 {
            return Err("Token response too large".into());
        }
        data.extend_from_slice(&b)
    }
    let tokens: Tokens = serde_json::from_slice(&data).map_err(|_| "Invalid token response")?;
    if !tokens.token_type.eq_ignore_ascii_case("bearer") || tokens.access_token.is_empty() {
        return Err("Expected a Bearer access token".into());
    }
    Ok(tokens)
}
fn save(db: &Db, id: Uuid, grant: &Grant) -> Result<(), String> {
    db.write_local(
        &format!("oauth-v1/{id}"),
        serde_json::to_string(grant).map_err(|_| "Cannot save login")?,
    )
}
pub async fn login(
    db: &Db,
    config: Login,
    open: tokio::sync::oneshot::Sender<String>,
) -> Result<Uuid, String> {
    let mut auth = secure(&config.authorize)?;
    let endpoint = secure(&config.token)?;
    if config.client.is_empty() {
        return Err("Client ID required".into());
    }
    if auth.query().is_some() {
        return Err("Use the authorization endpoint without query parameters".into());
    }
    if auth.origin() != endpoint.origin() && config.issuer.is_empty() {
        return Err("Specify the issuer when authorization and token endpoints differ".into());
    }
    if !config.issuer.is_empty() {
        secure(&config.issuer)?;
    }
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|_| "Cannot bind OAuth callback")?;
    let redirect = Url::parse(&format!(
        "http://{}/callback",
        listener
            .local_addr()
            .map_err(|_| "Cannot read callback address")?
    ))
    .unwrap();
    let verifier = nonce()?;
    let state = nonce()?;
    auth.query_pairs_mut().extend_pairs([
        ("client_id", config.client.as_str()),
        ("response_type", "code"),
        ("redirect_uri", redirect.as_str()),
        ("scope", &config.scopes),
        ("state", &state),
        ("code_challenge", &challenge(&verifier)),
        ("code_challenge_method", "S256"),
    ]);
    open.send(auth.to_string()).map_err(|_| "Login cancelled")?;
    let code = timeout(Duration::from_secs(180), async {
        loop {
            let (mut socket, _) = listener
                .accept()
                .await
                .map_err(|_| "OAuth callback unavailable")?;
            let mut buf = [0u8; 8192];
            let mut len = 0;
            let parsed = timeout(Duration::from_secs(3), async {
                while len < buf.len() {
                    let n = socket.read(&mut buf[len..]).await.ok()?;
                    if n == 0 {
                        break;
                    }
                    len += n;
                    if buf[..len].windows(4).any(|p| p == b"\r\n\r\n") {
                        break;
                    }
                }
                let text = std::str::from_utf8(&buf[..len]).ok()?;
                callback(text, &redirect, &state, &config.issuer)
            })
            .await
            .ok()
            .flatten();
            let (status, body) = match &parsed {
                Some(Callback::Code(_)) => {
                    ("200 OK", "Return to RustSomnia. You can close this tab.")
                }
                Some(Callback::Refused(_)) => (
                    "200 OK",
                    "Sign-in did not complete. You can close this tab.",
                ),
                None => ("400 Bad Request", "Invalid sign-in callback."),
            };
            let reply = format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\n\
                 Cache-Control: no-store\r\nReferrer-Policy: no-referrer\r\n\
                 Connection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            let _ = timeout(Duration::from_secs(1), socket.write_all(reply.as_bytes())).await;
            match parsed {
                Some(Callback::Code(code)) => break Ok(code),
                Some(Callback::Refused(reason)) => break Err(reason),
                None => continue,
            }
        }
    })
    .await
    .map_err(|_| "OAuth sign-in timed out")??;
    drop(listener);
    let tokens = exchange(
        &config.token,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("client_id", &config.client),
            ("redirect_uri", redirect.as_str()),
            ("code_verifier", &verifier),
        ],
    )
    .await?;
    let grant = Grant {
        client: config.client,
        endpoint: config.token,
        access: tokens.access_token,
        refresh: tokens.refresh_token,
        expiry: tokens.expires_in.map(|n| now().saturating_add(n)),
    };
    let id = Uuid::new_v4();
    save(db, id, &grant)?;
    Ok(id)
}
fn grant_lock(id: Uuid) -> std::sync::Arc<tokio::sync::Mutex<()>> {
    use std::{
        collections::HashMap,
        sync::{Arc, LazyLock, Mutex, Weak},
    };
    type Gate = tokio::sync::Mutex<()>;
    static LOCKS: LazyLock<Mutex<HashMap<Uuid, Weak<Gate>>>> = LazyLock::new(Default::default);
    let mut locks = LOCKS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(gate) = locks.get(&id).and_then(Weak::upgrade) {
        return gate;
    }
    locks.retain(|_, gate| gate.strong_count() > 0);
    let gate = Arc::new(Gate::new(()));
    locks.insert(id, Arc::downgrade(&gate));
    gate
}

pub async fn access(db: &Db, id: Uuid) -> Result<String, String> {
    // Re-read after the previous waiter has saved a rotated refresh token.
    let gate = grant_lock(id);
    let _guard = gate.lock().await;
    let mut grant: Grant = serde_json::from_str(
        &db.read_local(&format!("oauth-v1/{id}"))?
            .ok_or("Sign in first")?,
    )
    .map_err(|_| "Sign in again")?;
    if grant.expiry.is_some_and(|deadline| deadline <= now() + 15) {
        let refresh = grant
            .refresh
            .as_deref()
            .ok_or("OAuth token expired. Sign in again.")?;
        let tokens = exchange(
            &grant.endpoint,
            &[
                ("grant_type", "refresh_token"),
                ("client_id", &grant.client),
                ("refresh_token", refresh),
            ],
        )
        .await?;
        grant.access = tokens.access_token;
        grant.refresh = tokens.refresh_token.or(grant.refresh);
        grant.expiry = tokens.expires_in.map(|n| now().saturating_add(n));
        if db
            .read_local(&format!("oauth-v1/{id}"))?
            .is_none_or(|s| s.is_empty())
        {
            return Err("OAuth disconnected".into());
        }
        save(db, id, &grant)?;
    }
    Ok(grant.access)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn concurrent_refreshes_share_a_gate_only_for_the_same_grant() {
        let id = Uuid::new_v4();
        let gate = grant_lock(id);
        let busy = gate.try_lock().unwrap();
        assert!(grant_lock(id).try_lock().is_err());
        assert!(grant_lock(Uuid::new_v4()).try_lock().is_ok());
        drop(busy);
        assert!(grant_lock(id).try_lock().is_ok());
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn concurrent_callers_reread_the_updated_grant() {
        let id = Uuid::new_v4();
        let db = Db::open_in_memory().unwrap();
        let mut grant = Grant {
            client: "example".into(),
            endpoint: "https://example.test/".into(),
            access: String::new(),
            refresh: None,
            expiry: Some(0),
        };
        save(&db, id, &grant).unwrap();
        let gate = grant_lock(id);
        let guard = gate.lock().await;
        let mut waiting = Box::pin(access(&db, id));
        assert!(
            timeout(Duration::from_millis(5), &mut waiting)
                .await
                .is_err()
        );
        grant.access = "updated".into();
        grant.expiry = Some(now() + 600);
        save(&db, id, &grant).unwrap();
        drop(guard);
        assert_eq!(waiting.await.unwrap(), "updated");
    }

    #[test]
    fn pkce_vector_and_callback() {
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        let url = Url::parse("http://127.0.0.1:7452/callback").unwrap();
        let parse = |line: &str| {
            callback(
                &format!("{line}\r\nHost: {}\r\n\r\n", url.authority()),
                &url,
                "valid",
                "https://login.test",
            )
        };
        assert_eq!(
            parse("GET /callback?code=ok&state=valid HTTP/1.1"),
            Some(Callback::Code("ok".into()))
        );
        assert!(parse("GET /callback?code=ok&state=bad HTTP/1.1").is_none());
        assert!(parse("GET /callback?code=ok&state=valid&state=bad HTTP/1.1").is_none());
        assert!(parse("GET /callback?code=ok&state=valid&iss=https://bad.test HTTP/1.1").is_none());
        assert!(secure("http://login.test").is_err());
    }

    #[test]
    fn only_unambiguous_callbacks_can_end_an_attempt() {
        let redirect = Url::parse("http://127.0.0.1:7452/callback").unwrap();
        let parse = |params: &str, headers: &str| {
            callback(
                &format!("GET /callback?{params} HTTP/1.1\r\n{headers}"),
                &redirect,
                "valid",
                "https://login.test",
            )
        };
        let host = "Host: 127.0.0.1:7452\r\n\r\n";
        for params in [
            "error=access_denied",
            "error=access_denied&state=other",
            "state=valid&error=access_denied&iss=https://other.test",
            "state=valid&error=x&error=y",
            "state=valid&error=x&code=y",
            "state=valid&code=x&code=y",
            "state=valid&error=",
            "state=valid&error=x&iss=https://login.test&iss=https://login.test",
        ] {
            assert_eq!(parse(params, host), None);
        }
        for headers in [
            "Host: 127.0.0.1:7452\r\n",
            "Host: other.test\r\n\r\n",
            "Host: 127.0.0.1:7452\r\nhOst: 127.0.0.1:7452\r\n\r\n",
        ] {
            assert_eq!(parse("state=valid&error=access_denied", headers), None);
        }
        assert_eq!(
            parse("state=valid&error=private&error_description=private", host),
            Some(Callback::Refused("OAuth sign-in failed"))
        );
    }

    #[tokio::test]
    async fn denial_ends_loopback_login_without_waiting_for_timeout() {
        let db = Db::open_in_memory().unwrap();
        let config = Login {
            authorize: "https://login.test/auth".into(),
            token: "https://login.test/token".into(),
            issuer: "https://login.test".into(),
            client: "example".into(),
            scopes: String::new(),
        };
        let (tx, rx) = tokio::sync::oneshot::channel::<String>();
        let browser = async {
            let auth = Url::parse(&rx.await.unwrap()).unwrap();
            let params: std::collections::HashMap<_, _> = auth.query_pairs().collect();
            let redirect = Url::parse(&params["redirect_uri"]).unwrap();
            assert_eq!(redirect.host_str(), Some("127.0.0.1"));
            assert_eq!(params["code_challenge_method"], "S256");
            for (state, expected) in [
                ("wrong", "400 Bad Request"),
                (params["state"].as_ref(), "200 OK"),
            ] {
                let mut stream = tokio::net::TcpStream::connect(redirect.authority())
                    .await
                    .unwrap();
                let request = format!(
                    "GET /callback?error=access_denied&error_description=private&state={state}&iss=https%3A%2F%2Flogin.test HTTP/1.1\r\nHost: {}\r\n\r\n",
                    redirect.authority()
                );
                stream.write_all(request.as_bytes()).await.unwrap();
                let mut reply = String::new();
                stream.read_to_string(&mut reply).await.unwrap();
                assert!(reply.starts_with(&format!("HTTP/1.1 {expected}")));
                assert!(reply.contains("Cache-Control: no-store"));
                assert!(!reply.contains("private") && !reply.contains(state));
            }
        };
        let (result, ()) = timeout(Duration::from_secs(5), async {
            tokio::join!(login(&db, config, tx), browser)
        })
        .await
        .unwrap();
        assert_eq!(result.unwrap_err(), "OAuth sign-in declined");
    }
}
