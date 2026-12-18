//! Single-use authenticated HTTP calls with no shared session.
mod aws;
#[cfg(windows)]
mod windows;
use http_auth::{DigestClient, PasswordParams, digest::Algorithm};
use insomnia_application::{contracts::PreparedRequest, request_validation::RequestValidator};
use insomnia_domain::{Body, SomniaMethod};
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue, WWW_AUTHENTICATE};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use url::Url;

const LIMIT: usize = 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Digest,
    Ntlm,
    Aws,
    OAuth1,
}

impl Scheme {
    pub fn fields(self) -> &'static [(&'static str, bool)] {
        match self {
            Self::Digest | Self::Ntlm => &[("Username", false), ("Password", true)],
            Self::Aws => &[
                ("Access key ID", false),
                ("Secret access key", true),
                ("Region", false),
                ("Service", false),
                ("Session token (optional)", true),
            ],
            Self::OAuth1 => &[
                ("Consumer key", false),
                ("Consumer secret", true),
                ("Access token", true),
                ("Token secret", true),
            ],
        }
    }
}

#[derive(Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }
    fn stopped(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

pub struct Reply {
    pub status: u32,
    pub text: String,
}
pub struct Call {
    url: Url,
    method: &'static str,
    headers: Vec<String>,
    body: Option<String>,
    form: bool,
}

impl Call {
    pub fn destination(&self) -> String {
        format!(
            "{} {}",
            self.method,
            self.url.origin().ascii_serialization()
        )
    }

    pub fn prepare(req: PreparedRequest) -> Result<Self> {
        RequestValidator::validate(&req).map_err(|_| "Check URL, headers and body")?;
        if req.auth.is_some() {
            return Err("Remove existing authentication first");
        }
        let mut url = Url::parse(&req.url).map_err(|_| "Invalid URL")?;
        let local = match url.host() {
            Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
            Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
            _ => false,
        };
        if !(url.scheme() == "https" || url.scheme() == "http" && local)
            || url.password().is_some()
            || !url.username().is_empty()
            || url.fragment().is_some()
        {
            return Err("Use HTTPS or a loopback IP without URL credentials or fragments");
        }
        for pair in req.query {
            url.query_pairs_mut().append_pair(&pair.name, &pair.value);
        }
        let method = match req.method {
            SomniaMethod::Get => "GET",
            SomniaMethod::Head => "HEAD",
            SomniaMethod::Delete => "DELETE",
            SomniaMethod::Post => "POST",
            SomniaMethod::Put => "PUT",
            SomniaMethod::Patch => "PATCH",
            SomniaMethod::Options => "OPTIONS",
            _ => return Err("Choose an HTTP method"),
        };
        let mut headers = Vec::new();
        let mut content = None;
        for h in req.headers {
            match h.name.to_ascii_lowercase().as_str() {
                "content-type" if content.is_none() => content = Some(h.value.clone()),
                "content-type"
                | "authorization"
                | "proxy-authorization"
                | "host"
                | "cookie"
                | "transfer-encoding"
                | "content-length"
                | "connection"
                | "x-amz-date"
                | "x-amz-content-sha256"
                | "x-amz-security-token" => {
                    return Err("Remove conflicting authentication or transport headers");
                }
                _ => (),
            }
            headers.push(format!("{}: {}", h.name, h.value));
        }
        let (body, default_type) = match req.body {
            None => (None, None),
            Some(Body::Raw(s)) => (Some(s), Some("text/plain")),
            Some(Body::Json(s)) => (Some(s), Some("application/json")),
            Some(Body::Form(fields)) => {
                let mut form = url::form_urlencoded::Serializer::new(String::new());
                for pair in fields {
                    if pair.enabled {
                        form.append_pair(&pair.name, &pair.value);
                    }
                }
                (
                    Some(form.finish()),
                    Some("application/x-www-form-urlencoded"),
                )
            }
            _ => return Err("Use a text, JSON or form body"),
        };
        if body.is_some() && matches!(method, "HEAD" | "GET") {
            return Err("Remove the GET or HEAD body first");
        }
        if body.as_ref().is_some_and(|b| b.len() > LIMIT) {
            return Err("Request exceeds 1 MiB");
        }
        if content.is_none()
            && let Some(kind) = default_type
        {
            headers.push(format!("Content-Type: {kind}"));
            content = Some(kind.to_owned());
        }
        let form = content.as_deref().is_some_and(|s| {
            s.split(';')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("application/x-www-form-urlencoded")
        });
        Ok(Self {
            url,
            method,
            headers,
            body,
            form,
        })
    }

    fn oauth(&self, fields: &[String]) -> Result<String> {
        use oauth1_request as oauth;
        let mut pairs = self
            .url
            .query_pairs()
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect::<Vec<_>>();
        if self.form
            && let Some(body) = &self.body
        {
            pairs.extend(
                url::form_urlencoded::parse(body.as_bytes())
                    .map(|(k, v)| (k.into_owned(), v.into_owned())),
            );
        }
        // OAuth protocol parameters belong to the Authorization header.
        if pairs
            .iter()
            .any(|(key, _)| key.to_ascii_lowercase().starts_with("oauth_"))
        {
            return Err("Remove OAuth parameters from the query and form");
        }
        let base = &self.url[..url::Position::AfterPath];
        let token = oauth::Token::from_parts(&fields[0], &fields[1], &fields[2], &fields[3]);
        Ok(oauth::authorize(
            self.method,
            base,
            &oauth::ParameterList::new(pairs),
            &token,
            oauth::HMAC_SHA1,
        ))
    }

    /// Run on a blocking worker. Credentials belong to this fresh handle only.
    pub fn send(
        &self,
        scheme: Scheme,
        fields: Vec<String>,
        limit: Duration,
        cancel: Cancel,
    ) -> Result<Reply> {
        if cancel.stopped() {
            return Err("Cancelled");
        }
        let count = scheme.fields().len();
        if fields.len() != count
            || fields.iter().enumerate().any(|(i, f)| {
                (f.is_empty() && !(scheme == Scheme::Aws && i == 4))
                    || f.chars().any(char::is_control)
            })
        {
            return Err("Check all credential fields");
        }
        if scheme == Scheme::Ntlm {
            #[cfg(windows)]
            return windows::send(self, &fields, limit, cancel);
            #[cfg(not(windows))]
            return Err("NTLM requires Windows");
        }
        let limit = limit.clamp(Duration::from_secs(1), Duration::from_secs(120));
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "Cannot start authenticated request")?;
        runtime.block_on(async {
            let operation = self.authenticate(scheme, &fields);
            tokio::select! {
                biased;
                _ = async { while !cancel.stopped() {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                } } => Err("Cancelled"),
                result = tokio::time::timeout(limit, operation) => result.unwrap_or(Err("Request timed out")),
            }
        })
    }

    async fn authenticate(&self, scheme: Scheme, fields: &[String]) -> Result<Reply> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .retry(reqwest::retry::never())
            .connect_timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| "Cannot configure authenticated request")?;
        let mut request = self.request(&client, false)?;
        match scheme {
            Scheme::Digest => {
                // A write must run at most once, even if the server accepts anonymous requests.
                let head_probe = !matches!(self.method, "HEAD" | "GET");
                let probe = exchange(&client, self.request(&client, head_probe)?).await?;
                if probe.status() != 401 {
                    if !head_probe || probe.status().is_redirection() {
                        return reply(probe).await;
                    }
                    return Err("HEAD did not request Digest authentication. Request not sent");
                }
                let mut challenge = digest_challenge(probe.headers())?;
                drop(probe);
                let response = challenge
                    .respond(&PasswordParams {
                        username: &fields[0],
                        password: &fields[1],
                        method: self.method,
                        uri: &self.url[url::Position::BeforePath..],
                        body: Some(self.body.as_deref().unwrap_or_default().as_bytes()),
                    })
                    .map_err(|_| "No supported Digest challenge")?;
                authorize(&mut request, &response)?;
            }
            Scheme::Aws => aws::sign(&mut request, fields, std::time::SystemTime::now())?,
            Scheme::OAuth1 => authorize(&mut request, &self.oauth(fields)?)?,
            Scheme::Ntlm => unreachable!(),
        }
        reply(exchange(&client, request).await?).await
    }

    fn request(&self, client: &reqwest::Client, probe: bool) -> Result<reqwest::Request> {
        let config = "Cannot configure authenticated request";
        let method = if probe {
            reqwest::Method::HEAD
        } else {
            self.method.parse().map_err(|_| config)?
        };
        let mut request = client.request(method, self.url.clone());
        if !probe {
            for header in &self.headers {
                let (name, value) = header.split_once(": ").ok_or(config)?;
                request = request.header(name, value);
            }
            if let Some(data) = &self.body {
                request = request.body(data.clone());
            }
        }
        request.build().map_err(|_| config)
    }
}

fn authorize(request: &mut reqwest::Request, authorization: &str) -> Result<()> {
    let mut value =
        HeaderValue::from_str(authorization).map_err(|_| "Invalid authorization header")?;
    value.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, value);
    Ok(())
}

fn digest_challenge(headers: &HeaderMap) -> Result<DigestClient> {
    let mut best: Option<DigestClient> = None;
    for value in headers.get_all(WWW_AUTHENTICATE) {
        if let Ok(value) = value.to_str()
            && let Ok(challenges) = http_auth::parse_challenges(value)
        {
            for challenge in &challenges {
                if let Ok(candidate) = DigestClient::try_from(challenge)
                    && best.as_ref().is_none_or(|old| {
                        old.algorithm() == Algorithm::Md5 && candidate.algorithm() != Algorithm::Md5
                    })
                {
                    best = Some(candidate);
                }
            }
        }
    }
    best.ok_or("No supported Digest challenge")
}

fn failed(error: reqwest::Error) -> &'static str {
    if error.is_timeout() {
        "Request timed out"
    } else {
        "Authenticated request failed"
    }
}

async fn exchange(
    client: &reqwest::Client,
    request: reqwest::Request,
) -> Result<reqwest::Response> {
    client.execute(request).await.map_err(failed)
}

async fn reply(mut response: reqwest::Response) -> Result<Reply> {
    let status = u32::from(response.status().as_u16());
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(failed)? {
        if chunk.len() > LIMIT - bytes.len() {
            return Err("Response exceeds 1 MiB");
        }
        bytes.extend_from_slice(&chunk);
    }
    let text = String::from_utf8(bytes).map_err(|_| "Response is not UTF-8")?;
    Ok(Reply { status, text })
}
