use insomnia_domain::{Body, Header, Headers, Request, SomniaMethod};
use uuid::Uuid;
pub const METHODS: [SomniaMethod; 7] = [
    SomniaMethod::Get,
    SomniaMethod::Post,
    SomniaMethod::Put,
    SomniaMethod::Patch,
    SomniaMethod::Delete,
    SomniaMethod::Options,
    SomniaMethod::Head,
];
pub fn method(m: &SomniaMethod) -> &'static str {
    match m {
        SomniaMethod::Get => "GET",
        SomniaMethod::Post => "POST",
        SomniaMethod::Put => "PUT",
        SomniaMethod::Patch => "PATCH",
        SomniaMethod::Delete => "DELETE",
        SomniaMethod::Options => "OPTIONS",
        SomniaMethod::Head => "HEAD",
        SomniaMethod::WebSocket => "WS",
        SomniaMethod::Sse => "SSE",
    }
}
pub fn blank() -> Request {
    Request {
        id: Uuid::new_v4(),
        name: "Untitled".into(),
        url: String::new(),
        method: SomniaMethod::Get,
        headers: Headers { entries: vec![] },
        query: vec![],
        auth: None,
        body: None,
    }
}
pub fn parse_curl(text: &str) -> Result<Request, String> {
    let words = shlex::split(&text.replace("\\\r\n", "").replace("\\\n", ""))
        .ok_or("Unclosed quote in cURL")?;
    let mut args = words.into_iter();
    if args.next().as_deref() != Some("curl") {
        return Err("Copy a command starting with curl".into());
    }
    let mut req = blank();
    req.name = "Imported request".into();
    let mut explicit = false;
    while let Some(arg) = args.next() {
        let mut next = || args.next().ok_or("Missing cURL argument");
        match arg.as_str() {
            "-X" | "--request" => {
                let name = next()?.to_ascii_uppercase();
                req.method = METHODS
                    .into_iter()
                    .find(|m| method(m) == name)
                    .ok_or("Unsupported method")?;
                explicit = true;
            }
            "-H" | "--header" => {
                let raw = next()?;
                let (name, value) = raw.split_once(':').ok_or("Invalid header")?;
                req.headers.entries.push(Header {
                    name: name.trim().into(),
                    value: value.trim().into(),
                    enabled: true,
                })
            }
            "-d" | "--data" | "--data-raw" | "--data-binary" | "--json" => {
                let body = next()?;
                if req.body.is_some() || (body.starts_with('@') && arg != "--data-raw") {
                    return Err("Multiple bodies and local file references are unsupported".into());
                }
                if !explicit {
                    req.method = SomniaMethod::Post
                }
                req.body = Some(if arg == "--json" {
                    Body::Json(body)
                } else {
                    Body::Raw(body)
                });
            }
            "--url" if req.url.is_empty() => req.url = next()?,
            _ if !arg.starts_with('-') && req.url.is_empty() => req.url = arg,
            _ => return Err("Unsupported cURL option or multiple URLs".into()),
        }
    }
    if req.url.is_empty() {
        return Err("Missing URL".into());
    }
    if let Some(Body::Raw(data)) = &req.body {
        let content = req
            .headers
            .entries
            .iter()
            .find(|h| h.name.eq_ignore_ascii_case("content-type"));
        if content.is_some_and(|h| h.value.to_lowercase().contains("json")) {
            req.body = Some(Body::Json(data.clone()));
        } else if content.is_none() {
            req.headers.entries.push(Header {
                name: "Content-Type".into(),
                value: "application/x-www-form-urlencoded".into(),
                enabled: true,
            })
        }
    }
    Ok(req)
}
pub fn export_curl(r: &Request) -> Result<String, String> {
    if r.method.is_stream() {
        return Err("Choose an HTTP method to copy cURL".into());
    }
    let mut args = vec!["curl".to_owned(), "-X".into(), method(&r.method).into()];
    // Never resolve variables or export literal credentials, query values or payloads.
    let mut url = r.url.split(['?', '#']).next().unwrap_or("").to_owned();
    if let Some((scheme, rest)) = url.split_once("://")
        && let Some((_, host)) = rest.rsplit_once('@')
    {
        url = format!("{scheme}://{host}")
    }
    for h in r.headers.entries.iter().filter(|h| h.enabled) {
        let value = match h.name.to_ascii_lowercase().as_str() {
            "content-type" | "accept" => h.value.as_str(),
            _ => "<redacted>",
        };
        args.extend(["-H".into(), format!("{}: {value}", h.name)])
    }
    if r.body.is_some() {
        args.extend(["--data-raw".into(), "<redacted>".into()])
    }
    args.extend(["--url".into(), url]);
    shlex::try_join(args.iter().map(String::as_str)).map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn import_and_redact() {
        let req=parse_curl("curl 'https://test:password@example.org?key=abc' -H 'Authorization: secret' --json '{\"x\":42}'").unwrap();
        assert_eq!(req.method, SomniaMethod::Post);
        let cmd = export_curl(&req).unwrap();
        for secret in ["secret", "password", "abc", "42"] {
            assert!(!cmd.contains(secret))
        }
    }
    #[test]
    fn reject_external_data() {
        assert!(parse_curl("curl https://example.org -d @file").is_err());
        assert!(parse_curl("curl https://example.org --config file").is_err());
    }
}
