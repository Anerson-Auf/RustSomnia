//! Single-use authenticated HTTP calls with no shared session.
#[cfg(windows)]
mod windows;
use curl::easy::{Easy2, Handler, List, WriteError};
use http_auth::{DigestClient, PasswordParams, digest::Algorithm};
use insomnia_application::{contracts::PreparedRequest, request_validation::RequestValidator};
use insomnia_domain::{Body, SomniaMethod};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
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

struct Buffer {
    bytes: Vec<u8>,
    cancel: Cancel,
    overflow: bool,
    challenge: Option<DigestClient>,
    probe: bool,
    in_headers: bool,
}
impl Handler for Buffer {
    fn header(&mut self, line: &[u8]) -> bool {
        if !self.probe {
            return true;
        }
        if line.starts_with(b"HTTP/") {
            self.challenge = None;
            self.in_headers = true;
        } else if line == b"\r\n" || line == b"\n" {
            self.in_headers = false;
        } else if self.in_headers
            && let Ok(line) = std::str::from_utf8(line)
            && let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("www-authenticate")
            && let Ok(challenges) = http_auth::parse_challenges(value.trim())
        {
            for challenge in &challenges {
                if let Ok(candidate) = DigestClient::try_from(challenge)
                    && self.challenge.as_ref().is_none_or(|old| {
                        old.algorithm() == Algorithm::Md5 && candidate.algorithm() != Algorithm::Md5
                    })
                {
                    self.challenge = Some(candidate);
                }
            }
        }
        true
    }

    fn write(&mut self, chunk: &[u8]) -> std::result::Result<usize, WriteError> {
        if self.cancel.stopped() {
            return Ok(0);
        }
        if chunk.len() > LIMIT - self.bytes.len() {
            self.overflow = true;
            return Ok(0);
        }
        self.bytes.extend_from_slice(chunk);
        Ok(chunk.len())
    }
    fn progress(&mut self, _: f64, _: f64, _: f64, _: f64) -> bool {
        !self.cancel.stopped()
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
        let started = Instant::now();
        let authorization = if scheme == Scheme::Digest {
            let probe = self.exchange(scheme, &fields, limit, cancel.clone(), None)?;
            if probe.status != 401 {
                if matches!(self.method, "HEAD" | "GET") || (300..400).contains(&probe.status) {
                    return probe.reply();
                }
                return Err("HEAD did not request Digest authentication. Request not sent");
            }
            let mut challenge = probe.challenge.ok_or("No supported Digest challenge")?;
            let response = challenge
                .respond(&PasswordParams {
                    username: &fields[0],
                    password: &fields[1],
                    method: self.method,
                    uri: &self.url[url::Position::BeforePath..],
                    body: Some(self.body.as_deref().unwrap_or_default().as_bytes()),
                })
                .map_err(|_| "No supported Digest challenge")?;
            if response.chars().any(char::is_control) {
                return Err("No supported Digest challenge");
            }
            Some(response)
        } else {
            None
        };
        let remaining = limit.saturating_sub(started.elapsed());
        if remaining < Duration::from_millis(1) {
            return Err("Request timed out");
        }
        self.exchange(scheme, &fields, remaining, cancel, authorization.as_deref())?
            .reply()
    }

    fn exchange(
        &self,
        scheme: Scheme,
        fields: &[String],
        limit: Duration,
        cancel: Cancel,
        digest: Option<&str>,
    ) -> Result<Exchange> {
        if cancel.stopped() {
            return Err("Cancelled");
        }
        let probe = scheme == Scheme::Digest && digest.is_none();
        // A write must run at most once, even when the endpoint accepts anonymous requests.
        let head_probe = probe && !matches!(self.method, "GET" | "HEAD");
        let mut easy = Easy2::new(Buffer {
            bytes: Vec::new(),
            cancel,
            overflow: false,
            challenge: None,
            probe,
            in_headers: false,
        });
        let mut headers = List::new();
        let config = "Cannot configure authenticated request";
        if !head_probe {
            for h in &self.headers {
                headers.append(h).map_err(|_| config)?;
            }
        }
        easy.url(self.url.as_str()).map_err(|_| config)?;
        easy.proxy("").map_err(|_| config)?;
        easy.follow_location(false).map_err(|_| config)?;
        easy.progress(true).map_err(|_| config)?;
        easy.timeout(limit).map_err(|_| config)?;
        easy.connect_timeout(Duration::from_secs(10))
            .map_err(|_| config)?;
        if !head_probe && let Some(data) = &self.body {
            easy.post_fields_copy(data.as_bytes()).map_err(|_| config)?;
        }
        if self.method == "HEAD" || head_probe {
            easy.nobody(true).map_err(|_| config)?;
        }
        easy.custom_request(if head_probe { "HEAD" } else { self.method })
            .map_err(|_| config)?;
        match scheme {
            Scheme::Digest => {
                if let Some(value) = digest {
                    headers
                        .append(&format!("Authorization: {value}"))
                        .map_err(|_| config)?;
                }
            }
            Scheme::Ntlm => unreachable!(),
            Scheme::Aws => {
                easy.username(&fields[0]).map_err(|_| config)?;
                easy.password(&fields[1]).map_err(|_| config)?;
                if !fields[2..4].iter().all(|s| {
                    s.len() <= 63 && s.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
                }) {
                    return Err("Check AWS region and service");
                }
                if !fields[4].is_empty() {
                    headers
                        .append(&format!("X-Amz-Security-Token: {}", fields[4]))
                        .map_err(|_| config)?;
                }
                easy.aws_sigv4(&format!("aws:amz:{}:{}", fields[2], fields[3]))
                    .map_err(|_| config)?;
            }
            Scheme::OAuth1 => headers
                .append(&format!("Authorization: {}", self.oauth(fields)?))
                .map_err(|_| config)?,
        }
        easy.http_headers(headers).map_err(|_| config)?;
        if let Err(e) = easy.perform() {
            if easy.get_ref().overflow {
                return Err("Response exceeds 1 MiB");
            }
            if easy.get_ref().cancel.stopped() {
                return Err("Cancelled");
            }
            if e.is_operation_timedout() {
                return Err("Request timed out");
            }
            return Err("Authenticated request failed");
        }
        let status = easy.response_code().map_err(|_| config)?;
        let result = easy.get_mut();
        Ok(Exchange {
            status,
            bytes: std::mem::take(&mut result.bytes),
            challenge: result.challenge.take(),
        })
    }
}

struct Exchange {
    status: u32,
    bytes: Vec<u8>,
    challenge: Option<DigestClient>,
}

impl Exchange {
    fn reply(self) -> Result<Reply> {
        let text = String::from_utf8(self.bytes).map_err(|_| "Response is not UTF-8")?;
        Ok(Reply {
            status: self.status,
            text,
        })
    }
}
