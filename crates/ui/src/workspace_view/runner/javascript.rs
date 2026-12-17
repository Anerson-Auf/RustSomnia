use super::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use url::Url;
pub(super) mod datasets;
pub(in crate::workspace_view) mod events;
mod requests;
pub(super) mod sandbox;
pub(super) mod visualizer;
#[cfg(windows)]
pub(super) mod web;
mod worker;
pub use worker::run_script_worker;

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Scripts {
    pub before: String,
    pub after: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub location: Option<Location>,
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Location {
    pub id: String,
    pub path: Vec<String>,
}

#[derive(Default)]
pub(super) struct Profile {
    pub writes: bool,
    pub globals: HashMap<String, String>,
    pub vault: HashMap<String, String>,
    pub datasets: HashMap<String, datasets::Dataset>,
    pub collection: HashMap<String, String>,
    pub overrides: Vec<String>,
    pub packages: HashMap<String, serde_json::Value>,
}

impl Profile {
    pub(super) fn from_collection(env: Option<&Environment>) -> Self {
        let collection = env
            .filter(|e| e.name == "Collection variables")
            .map(|e| {
                e.variables
                    .iter()
                    .filter(|(_, v)| v.enabled)
                    .map(|(k, v)| (k.clone(), v.value.clone()))
                    .collect()
            })
            .unwrap_or_default();
        Self {
            collection,
            ..Default::default()
        }
    }
}
impl Scripts {
    pub(crate) fn empty(&self) -> bool {
        self.before.trim().is_empty()
            && self.after.trim().is_empty()
            && self.message.trim().is_empty()
    }
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.before.len() + self.after.len() + self.message.len() > 128 * 1024 {
            return Err("JavaScript exceeds 128 KiB per step");
        }
        if self.location.as_ref().is_some_and(|l| {
            l.id.len() > 256
                || l.path.len() > 44
                || l.path.iter().map(String::len).sum::<usize>() > 4096
        }) {
            return Err("Invalid Postman request location");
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
    let invalid_header = |s: &str| s.contains("{{") || forbidden(s.trim());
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
        let js = &item.step.javascript;
        if item.rpc.is_none() && !js.message.is_empty() {
            return Err("On-message scripts require gRPC");
        }
        if item.rpc.is_some() && !js.empty() && sandbox::installed()?.is_none() {
            return Err("Install the Postman sandbox to run gRPC scripts");
        }
        size += js.before.len() + js.after.len() + js.message.len();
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
        .flat_map(|i| {
            [
                &i.step.javascript.before,
                &i.step.javascript.after,
                &i.step.javascript.message,
            ]
        })
        .filter(|s| !s.trim().is_empty())
        .collect();
    if !sources.is_empty() {
        worker::invoke::<serde_json::Value>(&json!({"validate":sources}), None)
            .await
            .map_err(|_| "Invalid JavaScript or unavailable worker")?;
    }
    Ok(())
}

#[derive(Deserialize)]
enum Next {
    End,
    Request(String),
}

impl Next {
    fn resolve(self, plan: &Plan, index: usize) -> Result<usize, &'static str> {
        let steps = plan.targets.len();
        let start = index / steps * steps;
        let end = (start + steps).min(plan.order.len());
        let Next::Request(key) = self else {
            return Ok(end);
        };
        if key.is_empty() || key.len() > 4096 {
            return Err("Invalid next request");
        }
        // IDs take priority over display names. Never pick an arbitrary duplicate.
        for by_id in [true, false] {
            let mut matching = (start..end).filter(|&n| {
                let t = &plan.targets[plan.order[n]];
                if by_id {
                    t.request.id.to_string() == key
                        || t.step
                            .javascript
                            .location
                            .as_ref()
                            .is_some_and(|l| l.id == key)
                } else {
                    t.request.name == key
                }
            });
            if let Some(position) = matching.next() {
                if matching.next().is_some() {
                    return Err("Ambiguous next request");
                }
                return Ok(position);
            }
        }
        Err("Next request is outside the selection")
    }
}

#[derive(Deserialize)]
struct Parameter {
    key: String,
    value: Option<String>,
    #[serde(default)]
    disabled: bool,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Delta {
    next: Option<Next>,
    #[serde(default)]
    skip: bool,
    changes: HashMap<String, Option<String>>,
    edits: Vec<(String, Option<String>)>,
    params: Option<Vec<Parameter>>,
    auth: Option<serde_json::Value>,
    body: Option<String>,
    url: Option<String>,
    method: Option<String>,
    state: Option<serde_json::Value>,
    visualizer: Option<serde_json::Value>,
    mutations: Option<HashMap<String, serde_json::Value>>,
}

#[derive(Default)]
pub(super) struct Run {
    pub grpc: Option<serde_json::Value>,
    pub services: Option<SharedServices>,
    pub nested: bool,
    pub calls: Arc<std::sync::atomic::AtomicUsize>,
    pub mutations: HashMap<String, Vec<serde_json::Value>>,
    pub next: Option<usize>,
    pub skip: bool,
    pub changes: HashMap<String, Option<String>>,
    pub state: Option<serde_json::Value>,
    pub visualizer: Option<String>,
    pub html: Option<String>,
    pub interactive: Option<String>,
}
fn request_auth(auth: &Auth) -> serde_json::Value {
    match auth {
        Auth::Bearer { token } => json!({"type":"bearer","bearer":[{"key":"token","value":token}]}),
        Auth::Basic { username, password } => json!({"type":"basic","basic":[
            {"key":"username","value":username},{"key":"password","value":password}]}),
        Auth::ApiKey {
            key,
            value,
            location,
        } => json!({"type":"apikey","apikey":[
            {"key":"key","value":key},{"key":"value","value":value},
            {"key":"in","value":if *location==ApiKeyLocation::Query{"query"}else{"header"}}]}),
    }
}

fn form_body(body: &Body) -> Option<serde_json::Value> {
    match body {
        Body::Form(fields) => Some(
            json!({"mode":"urlencoded","urlencoded":fields.iter().map(|f|
            json!({"key":f.name,"value":f.value,"disabled":!f.enabled})).collect::<Vec<_>>()}),
        ),
        Body::Multipart(fields) => Some(
            json!({"mode":"formdata","formdata":fields.iter().filter_map(|f|
            if let MultipartValue::Text(v)=&f.value {
                Some(json!({"key":f.name,"value":v,"type":"text","disabled":!f.enabled}))
            }else{None}).collect::<Vec<_>>()}),
        ),
        _ => None,
    }
}

fn attach_body(target: &mut serde_json::Value, bytes: &[u8]) -> Result<(), &'static str> {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    match std::str::from_utf8(bytes) {
        Ok(body) => target["body"] = body.into(),
        Err(_) if sandbox::installed()?.is_some() => {
            target["bytes"] = STANDARD.encode(bytes).into()
        }
        Err(_) => return Err("JavaScript requires UTF-8"),
    }
    Ok(())
}

impl Run {
    pub(super) async fn phase(
        &mut self,
        source: &str,
        index: usize,
        plan: &Plan,
        req: &mut Request,
        env: &mut Option<Environment>,
        reply: Option<(&ExecutionResponse, u64)>,
    ) -> Result<(), &'static str> {
        if source.trim().is_empty() {
            return Ok(());
        }
        let steps = plan.targets.len();
        let loc = &plan.targets[plan.order[index]].step.javascript.location;
        let id = loc
            .as_ref()
            .map(|l| l.id.clone())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| req.id.to_string());
        let path = loc
            .as_ref()
            .map(|l| l.path.clone())
            .unwrap_or_else(|| vec![req.name.clone()]);
        let fixed = origin(req, env.as_ref())?;
        let server = Url::parse(&fixed).map_err(|_| DEST)?;
        let mut variables = HashMap::new();
        if let Some(e) = env.as_ref() {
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
            let mut data = json!({"status":r.status,"elapsed":elapsed,"size":r.body_size,
                "headers":r.headers.iter().map(|h|json!({"key":h.name,"value":h.value})).collect::<Vec<_>>()});
            attach_body(&mut data, &r.body)?;
            Some(data)
        } else {
            None
        };
        let body = match &req.body {
            Some(Body::Raw(s) | Body::Json(s)) => Some(s),
            _ => None,
        };
        let cookies = self.services.as_ref().and_then(|services| {
            let url = insomnia_application::request_preparation::RequestPreparation::prepare(
                req,
                env.as_ref(),
            )
            .map(|r| r.url)
            .unwrap_or_else(|_| fixed.clone());
            services
                .script_cookies(&fixed, "snapshot", &json!([url]))
                .ok()
        });
        let grpc_reply = self.grpc.as_ref().is_some_and(|v| !v["response"].is_null());
        let message = self.grpc.as_ref().is_some_and(|v| !v["message"].is_null());
        let event = if message {
            "message"
        } else if reply.is_some() || grpc_reply {
            "test"
        } else {
            "prerequest"
        };
        let input = json!({"grpc":self.grpc,"source":source,"variables":variables,"response":response,
            "globals":plan.profile.globals,"vault":plan.profile.vault,
            "state":self.state,"collection":plan.profile.collection,"overrides":plan.profile.overrides,
            "datasets":plan.profile.datasets,"nested":self.nested, "packages":plan.profile.packages, "origin":fixed, "host":server.host_str(),"managed":cookies.is_some(),"cookies":cookies.unwrap_or_else(||json!([])),
            "info":{"requestName":req.name,"requestId":id,"path":path,"iteration":index/steps,"iterationCount":plan.order.len().div_ceil(steps),"eventName":event},
            "request":{"method":method(&req.method),"url":req.url,"body":body,
                "query":req.query.iter().map(|q|json!({"key":q.name,"value":q.value,"disabled":!q.enabled})).collect::<Vec<_>>(),
                "auth":req.auth.as_ref().map(request_auth),"form":req.body.as_ref().and_then(form_body),
                "headers":req.headers.entries.iter().filter(|h|h.enabled).map(|h|json!({"key":h.name,"value":h.value})).collect::<Vec<_>>()}});
        let host = self.services.as_ref().map(|services| requests::Host {
            services,
            plan,
            index,
            env,
            fixed: &fixed,
            nested: self.nested,
            calls: self.calls.clone(),
        });
        let delta: Delta = worker::invoke(&input, host).await.map_err(|_| {
            if reply.is_some() {
                "After-response JavaScript failed"
            } else {
                "Pre-request JavaScript failed"
            }
        })?;
        if delta.edits.len() > 128
            || delta.changes.len() > 128
            || (reply.is_some() || self.grpc.is_some())
                && (delta.method.is_some()
                    || !delta.edits.is_empty()
                    || delta.body.is_some()
                    || delta.params.is_some()
                    || delta.auth.is_some()
                    || delta.url.is_some())
        {
            return Err("Invalid JavaScript output");
        }
        if let Some(verb) = delta.method {
            let selected = METHODS
                .into_iter()
                .find(|m| method(m) == verb)
                .ok_or("Invalid script method")?;
            if reply.is_some()
                || !plan.profile.writes
                    && !matches!(
                        selected,
                        SomniaMethod::Get | SomniaMethod::Head | SomniaMethod::Options
                    )
            {
                return Err("Script write denied");
            }
            req.method = selected;
        }
        if let Some(params) = delta.params {
            if params.len() > 1024 {
                return Err("Invalid JavaScript output");
            }
            req.query = params
                .into_iter()
                .map(|pair| QueryParam {
                    name: pair.key,
                    value: pair.value.unwrap_or_default(),
                    enabled: !pair.disabled,
                })
                .collect();
        }
        if let Some(auth) = delta.auth {
            if !auth["type"].is_string() {
                return Err("Invalid JavaScript output");
            }
            req.auth = migration::postman::auth(&auth).ok_or("Invalid JavaScript output")?;
            if origin(req, env.as_ref())? != fixed {
                return Err(DEST);
            }
        }
        if let Some(url) = delta.url {
            req.url = url;
            if origin(req, env.as_ref())? != fixed {
                return Err(DEST);
            }
        }
        if delta.skip && event != "prerequest" {
            return Err("Cannot skip a completed request");
        }
        self.skip = delta.skip;
        if let Some(next) = delta.next {
            self.next = Some(next.resolve(plan, index)?);
        }
        if let Some(mutations) = delta.mutations {
            for (name, mutation) in mutations {
                self.mutations.entry(name).or_default().push(mutation);
            }
        }
        self.state = delta.state;
        if (reply.is_some() || grpc_reply)
            && let Some(data) = delta.visualizer
        {
            if let Some(html) = data.get("html").and_then(|v| v.as_str()) {
                // Even a compromised worker can only send a bounded, inert document.
                self.html = Some(visualizer::sanitize(html).ok_or("Invalid visualizer output")?);
                self.interactive = data.get("session").map(serde_json::Value::to_string);
            } else {
                self.visualizer = serde_json::to_string_pretty(&data).ok();
            }
        }
        for (name, value) in delta.edits {
            if name.is_empty()
                || name.len() > 128
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                || forbidden(&name)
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

fn forbidden(name: &str) -> bool {
    matches!(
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
