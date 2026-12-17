use super::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;
mod worker;
pub use worker::run_script_worker;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Scripts {
    pub before: String,
    pub after: String,
}
impl Scripts {
    pub(crate) fn empty(&self) -> bool {
        self.before.trim().is_empty() && self.after.trim().is_empty()
    }
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.before.len() + self.after.len() > 128 * 1024 {
            return Err("JavaScript exceeds 128 KiB per step");
        }
        Ok(())
    }
    pub(crate) fn append(&mut self, before: bool, source: &str) {
        if source.trim().is_empty() {
            return;
        }
        let text = if before {
            &mut self.before
        } else {
            &mut self.after
        };
        text.push_str("await (async () => {\n");
        text.push_str(source);
        text.push_str("\n})();\n");
    }
}
const DEST: &str = "JavaScript requires one fixed HTTP origin without Host overrides";
pub(super) fn origin(request: &Request, env: Option<&Environment>) -> Result<String, &'static str> {
    let raw = &request.url;
    let url = if let Some(rest) = raw.strip_prefix("{{base_url}}/") {
        let base = env
            .and_then(|e| e.variables.get("base_url"))
            .filter(|v| v.enabled)
            .ok_or(DEST)?;
        format!("{}/{rest}", base.value)
    } else {
        raw.clone()
    };
    let (_, authority) = url.split_once("://").ok_or(DEST)?;
    let server = authority.split(['/', '?', '#']).next().ok_or(DEST)?;
    let u = Url::parse(&url).map_err(|_| DEST)?;
    let invalid_header = |s: &str| s.contains("{{") || s.trim().eq_ignore_ascii_case("host");
    if !matches!(u.scheme(), "http" | "https")
        || !u.username().is_empty()
        || u.password().is_some()
        || server.is_empty()
        || server.contains(['{', '}', '\\'])
        || url.contains(['\n', '\r', '\t'])
        || request
            .headers
            .entries
            .iter()
            .any(|h| h.enabled && invalid_header(&h.name))
        || matches!(&request.auth,Some(Auth::ApiKey{location:ApiKeyLocation::Header,key,..}) if invalid_header(key))
        || matches!(&request.body, Some(Body::Binary(_)))
        || matches!(&request.body,Some(Body::Multipart(fields)) if fields.iter().any(|f|matches!(f.value,MultipartValue::File(_))))
    {
        return Err(DEST);
    }
    Ok(u.origin().ascii_serialization())
}
pub(super) fn enabled(items: &[Target], env: Option<&Environment>) -> Result<bool, &'static str> {
    if items.iter().all(|i| i.step.javascript.empty()) {
        return Ok(false);
    }
    let mut size = 0;
    let first = origin(&items[0].request, env)?;
    for item in items {
        if origin(&item.request, env)? != first {
            return Err(DEST);
        }
        size += item.step.javascript.before.len() + item.step.javascript.after.len();
        if size > 2 * 1024 * 1024 {
            return Err("JavaScript exceeds 2 MiB per run");
        }
    }
    Ok(true)
}
pub(super) async fn preflight(plan: &Plan) -> Result<(), &'static str> {
    let sources: Vec<_> = plan
        .targets
        .iter()
        .flat_map(|i| [&i.step.javascript.before, &i.step.javascript.after])
        .filter(|s| !s.trim().is_empty())
        .collect();
    if !sources.is_empty() {
        worker::invoke::<serde_json::Value>(&json!({"validate":sources}))
            .await
            .map_err(|_| "Invalid JavaScript or unavailable worker")?;
    }
    Ok(())
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Delta {
    changes: HashMap<String, Option<String>>,
    edits: Vec<(String, Option<String>)>,
    body: Option<String>,
}

#[derive(Default)]
pub(super) struct Run {
    pub changes: HashMap<String, Option<String>>,
}
impl Run {
    pub(super) async fn phase(
        &mut self,
        source: &str,
        index: usize,
        steps: usize,
        req: &mut Request,
        env: &mut Option<Environment>,
        reply: Option<(&ExecutionResponse, u64)>,
    ) -> Result<(), &'static str> {
        if source.trim().is_empty() {
            return Ok(());
        }
        let mut variables = HashMap::new();
        if let Some(e) = env {
            for (key, value) in &e.variables {
                if value.enabled {
                    variables.insert(key.as_str(), value.value.as_str());
                }
            }
        }
        let response = if let Some((r, elapsed)) = reply {
            if r.body_size != r.body.len() as u64 || r.full_body.is_some() {
                return Err("JavaScript requires a complete response");
            }
            let body = std::str::from_utf8(&r.body).map_err(|_| "JavaScript requires UTF-8")?;
            Some(json!({"status":r.status,"body":body,"elapsed":elapsed,
                "headers":r.headers.iter().map(|h|json!({"key":h.name,"value":h.value})).collect::<Vec<_>>()}))
        } else {
            None
        };
        let body = match &req.body {
            Some(Body::Raw(s) | Body::Json(s)) => Some(s),
            _ => None,
        };
        let input = json!({"source":source,"variables":variables,"response":response,
            "info":{"requestName":req.name,"requestId":req.id,"iteration":index/steps,"eventName":if reply.is_some(){"test"}else{"prerequest"}},
            "request":{"method":method(&req.method),"url":req.url,"body":body,
                "headers":req.headers.entries.iter().filter(|h|h.enabled).map(|h|json!({"key":h.name,"value":h.value})).collect::<Vec<_>>()}});
        let delta: Delta = worker::invoke(&input).await.map_err(|_| {
            if reply.is_some() {
                "After-response JavaScript failed"
            } else {
                "Pre-request JavaScript failed"
            }
        })?;
        if delta.edits.len() > 128
            || delta.changes.len() > 128
            || reply.is_some() && (!delta.edits.is_empty() || delta.body.is_some())
        {
            return Err("Invalid JavaScript output");
        }
        for (name, value) in delta.edits {
            if name.is_empty()
                || name.len() > 128
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                || matches!(
                    name.to_ascii_lowercase().as_str(),
                    "host"
                        | "connection"
                        | "content-length"
                        | "transfer-encoding"
                        | "upgrade"
                        | "proxy-authorization"
                        | "proxy-connection"
                        | "te"
                        | "trailer"
                )
                || value
                    .as_ref()
                    .is_some_and(|s| s.contains(['\r', '\n', '\0']))
            {
                return Err("Invalid JavaScript header");
            }
            if let Some(value) = value {
                req.headers.entries.push(Header {
                    name,
                    value,
                    enabled: true,
                });
            } else {
                req.headers
                    .entries
                    .retain(|h| !h.name.eq_ignore_ascii_case(&name));
            }
        }
        if let Some(body) = delta.body {
            req.body = Some(match req.body {
                Some(Body::Json(_)) => Body::Json(body),
                _ => Body::Raw(body),
            });
        }
        for (key, value) in delta.changes {
            if key.is_empty()
                || key.len() > 128
                || key == "base_url"
                || key.starts_with("row.")
                || key.starts_with("hook_")
                || key.starts_with('$')
                || key.contains(['{', '}'])
                || key.chars().any(char::is_control)
                || value
                    .as_ref()
                    .is_some_and(|s| s.len() > 16 * 1024 || s.contains("{{") || s.contains('\0'))
            {
                return Err("Invalid JavaScript variable");
            }
            if let Some(e) = env {
                if let Some(v) = &value {
                    e.variables.insert(
                        key.clone(),
                        EnvironmentValue {
                            value: v.clone(),
                            enabled: true,
                            secret: true,
                        },
                    );
                } else {
                    e.variables.remove(&key);
                }
            }
            self.changes.insert(key, value);
        }
        Ok(())
    }
}

#[test]
fn rejects_mutable_authorities_and_host_overrides() {
    for raw in [
        "https://{{host}}/",
        "https://{{host}}:8443/x",
        "https://u@api.test/",
        "{{proto}}://api.local/",
        "https:////{{host}}/x",
    ] {
        assert!(
            origin(
                &Request {
                    url: raw.into(),
                    ..Default::default()
                },
                None
            )
            .is_err()
        );
    }
    let mut req = Request {
        url: "https://api.test/path/{{id}}".into(),
        ..Default::default()
    };
    assert_eq!(origin(&req, None).unwrap(), "https://api.test");
    req.headers.entries.push(Header {
        name: "Host".into(),
        value: "x".into(),
        enabled: true,
    });
    assert!(origin(&req, None).is_err());
}
