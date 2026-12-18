//! Build editable request templates from browser traffic. Never replay a capture.
use super::*;
use url::Url;

const MAX_ENTRIES: usize = 10_000;
const MAX_PARAMS: usize = 128;

fn endpoint(request: &Value) -> Option<(SomniaMethod, Url)> {
    let verb = request["method"].as_str()?;
    let verb = METHODS
        .into_iter()
        .find(|m| method(m).eq_ignore_ascii_case(verb))?;
    let raw = request["url"].as_str()?;
    if raw.len() > 16 * 1024
        || raw.chars().any(char::is_control)
        || raw.split(['?', '#']).next()?.contains(['{', '}', '\\'])
    {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    Some((verb, url))
}

fn parameter(req: &mut Request, name: &str) {
    if req.query.len() == MAX_PARAMS
        || name.is_empty()
        || name.len() > 128
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.[]".contains(&b))
        || req.query.iter().any(|p| p.name == name)
    {
        return;
    }
    req.query.push(QueryParam {
        name: name.into(),
        value: String::new(),
        enabled: false,
    });
}

pub(super) fn parse(entries: &Value) -> Result<Preview, String> {
    let entries = entries.as_array().ok_or("Invalid HAR entries")?;
    if entries.len() > MAX_ENTRIES {
        return Err("HAR exceeds 10,000 entries".into());
    }
    let mut workspace = Workspace::new("HAR");
    let mut origins = HashMap::new();
    let mut endpoints = HashMap::new();
    for entry in entries {
        let request = &entry["request"];
        let Some((verb, url)) = endpoint(request) else {
            continue;
        };
        let origin = url.origin().ascii_serialization();
        let folder = *origins.entry(origin.clone()).or_insert_with(|| {
            workspace.collections.push(Collection::new(origin));
            workspace.collections.len() - 1
        });
        let requests = &mut workspace.collections[folder].requests;
        let key = (folder, method(&verb), url.path().to_owned());
        let index = *endpoints.entry(key).or_insert_with(|| {
            let mut r = transfer::blank();
            r.method = verb;
            r.name = url.path().into();
            r.url = url[..url::Position::AfterPath].to_owned();
            requests.push(r);
            requests.len() - 1
        });
        let req = &mut requests[index];
        for (name, _) in url.query_pairs().take(MAX_PARAMS) {
            parameter(req, &name);
        }
        for item in request["queryString"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_PARAMS)
        {
            if let Some(name) = item["name"].as_str() {
                parameter(req, name)
            }
        }
    }
    let requests = endpoints.len();
    if requests == 0 {
        return Err("No supported HTTP requests in this HAR".into());
    }
    Ok(Preview {
        v5_ids: None,
        workspace,
        requests,
        skipped: entries.len() - requests,
        scripts: vec![],
        hooks: HashMap::new(),
        unsupported_js: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn import_keeps_templates_without_captured_values() {
        let bytes = br#"{"log":{"version":"1.2","entries":[
            {"request":{"method":"POST","url":"https://shop.test:8443/cart?token=private#private",
             "headers":[{"name":"Authorization","value":"Bearer private"}],
             "queryString":[{"name":"page","value":"private"},{"name":"{{bad}}","value":"private"}],
             "cookies":[{"name":"sid","value":"private"}],"postData":{"text":"private"}},
             "response":{"content":{"text":"private"}}},
            {"request":{"method":"post","url":"https://shop.test:8443/cart?page=2&sort=private"}},
            {"request":{"method":"GET","url":"https://shop.test:8443/cart"}},
            {"request":{"method":"GET","url":"https://shop.test/cart"}},
            {"request":{"method":"GET","url":"http://shop.test/cart"}}
        ]}}"#;
        let p = super::super::parse(bytes).unwrap();
        assert_eq!((p.requests, p.skipped), (4, 1));
        assert_eq!(p.workspace.collections.len(), 3);
        let folder = &p.workspace.collections[0];
        assert_eq!(folder.name, "https://shop.test:8443");
        let req = &folder.requests[0];
        assert_eq!(req.url, "https://shop.test:8443/cart");
        assert_eq!(req.method, SomniaMethod::Post);
        assert!(req.headers.entries.is_empty() && req.auth.is_none() && req.body.is_none());
        assert_eq!(
            req.query
                .iter()
                .map(|q| q.name.as_str())
                .collect::<Vec<_>>(),
            ["token", "page", "sort"]
        );
        assert!(req.query.iter().all(|q| !q.enabled && q.value.is_empty()));
        assert!(!format!("{:?}", p.workspace).contains("private"));
    }

    #[test]
    fn skips_non_http_invalid_and_credentialed_urls() {
        let entries = json!([
            {"request":{"method":"GET","url":"file:///tmp/report"}},
            {"request":{"method":"GET","url":"ws://host.test/live"}},
            {"request":{"method":"GET","url":"https://name:pass@host.test/"}},
            {"request":{"method":"GET","url":"https://host.test/{{var}}"}},
            {"request":{"method":"CONNECT","url":"https://host.test/"}},
            {"request":{"method":"GET","url":"invalid"}},
            {"response":{}}
        ]);
        assert!(parse(&entries).is_err());
        assert!(parse(&Value::Null).is_err());
        assert!(parse(&Value::Array(vec![Value::Null; MAX_ENTRIES + 1])).is_err());
    }
}
