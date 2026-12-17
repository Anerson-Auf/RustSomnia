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
fn callback(line: &str, redirect: &Url, state: &str, issuer: &str) -> Option<String> {
    let path = line.split_whitespace().nth(1)?;
    if !line.starts_with("GET /callback?") {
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
    if params.get("state")? != state || params.contains_key("error") {
        return None;
    }
    if let Some(iss) = params.get("iss")
        && iss != issuer
    {
        return None;
    }
    params
        .get("code")
        .filter(|c| !c.is_empty())
        .map(|s| s.to_string())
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
                let mut lines = text.lines();
                let first = lines.next()?;
                let host = lines.find_map(|l| {
                    let (k, v) = l.split_once(':')?;
                    k.eq_ignore_ascii_case("host").then_some(v.trim())
                })?;
                if host != redirect.authority() {
                    return None;
                }
                callback(first, &redirect, &state, &config.issuer)
            })
            .await
            .ok()
            .flatten();
            let msg = if parsed.is_some() {
                "200 OK\r\n\r\nReturn to RustSomnia. You can close this tab."
            } else {
                "400 Bad Request\r\n\r\nAuthorization did not complete."
            };
            let _ = socket.write_all(format!("HTTP/1.1 {msg}").as_bytes()).await;
            if let Some(code) = parsed {
                break Ok::<_, &str>(code);
            }
        }
    })
    .await
    .map_err(|_| "OAuth sign-in timed out")??;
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
        let parse = |line| callback(line, &url, "valid", "https://login.test");
        assert_eq!(
            parse("GET /callback?code=ok&state=valid HTTP/1.1").as_deref(),
            Some("ok")
        );
        assert!(parse("GET /callback?code=ok&state=bad HTTP/1.1").is_none());
        assert!(parse("GET /callback?code=ok&state=valid&state=bad HTTP/1.1").is_none());
        assert!(parse("GET /callback?code=ok&state=valid&iss=https://bad.test HTTP/1.1").is_none());
        assert!(secure("http://login.test").is_err());
    }
}
