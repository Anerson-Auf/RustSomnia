use super::*;
use serde_json_path::JsonPath;
use std::collections::HashMap;
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Defaults {
    pub base: String,
    pub bearer: String,
    pub headers: Vec<Header>,
}
fn chain(nodes: &[Collection], folder: Uuid, out: &mut Vec<Uuid>) -> bool {
    for n in nodes {
        out.push(n.id);
        if n.id == folder || chain(&n.collections, folder, out) {
            return true;
        }
        out.pop();
    }
    false
}
fn inherit(mut req: Request, ids: &[Uuid], settings: &HashMap<Uuid, Defaults>) -> Request {
    let mut base = None;
    for id in ids.iter().rev() {
        let Some(d) = settings.get(id) else { continue };
        if base.is_none() && !d.base.is_empty() {
            base = Some(d.base.as_str())
        }
        if req.auth.is_none()
            && !d.bearer.is_empty()
            && !req
                .headers
                .entries
                .iter()
                .any(|h| h.name.eq_ignore_ascii_case("authorization"))
        {
            req.auth = Some(Auth::Bearer {
                token: d.bearer.clone(),
            });
        }
        for h in &d.headers {
            if !(req
                .headers
                .entries
                .iter()
                .any(|e| e.name.eq_ignore_ascii_case(&h.name))
                || req.auth.is_some() && h.name.eq_ignore_ascii_case("authorization"))
            {
                req.headers.entries.push(h.clone())
            }
        }
    }
    if let Some(base) = base
        && req.url.starts_with('/')
        && !req.url.starts_with("//")
    {
        req.url = format!("{}{}", base.trim_end_matches('/'), req.url)
    }
    req
}
pub(super) fn extract(bytes: &[u8], path: &str) -> Result<String, String> {
    let json: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| "Expected a complete JSON response")?;
    let path = JsonPath::parse(path).map_err(|_| "Invalid JSONPath")?;
    let nodes = path.query(&json);
    let node = nodes
        .exactly_one()
        .map_err(|_| "JSONPath must select exactly one value")?;
    if node.is_null() || node.is_array() || node.is_object() {
        return Err("Select a single string, number or boolean".into());
    }
    Ok(node
        .as_str()
        .map(str::to_owned)
        .unwrap_or_else(|| node.to_string()))
}
impl InsomniaAppView {
    pub(super) fn effective(&self, t: &Tab, cx: &App) -> Request {
        let mut ids = Vec::new();
        if let Some(folder) = t.folder {
            chain(&self.ws().collections, folder, &mut ids);
        }
        inherit(t.snapshot(cx), &ids, &self.desktop.defaults)
    }
    pub(super) fn preview_url(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.current() else { return };
        let mut req = self.effective(t, cx);
        req.body = None;
        req.headers.entries.clear();
        req.auth = None;
        let env = self.environment().cloned();
        let Ok(req) = insomnia_application::request_preparation::RequestPreparation::prepare(
            &req,
            env.as_ref(),
        ) else {
            return self.note("Check the variables in URL and query", true, cx);
        };
        let Ok(mut url) = url::Url::parse(&req.url) else {
            return self.note("Check the base URL and request path", true, cx);
        };
        for q in &req.query {
            url.query_pairs_mut().append_pair(&q.name, &q.value);
        }
        let _ = w.prompt(
            PromptLevel::Info,
            "Resolved URL · may contain secrets",
            Some(url.as_str()),
            &["Close"],
            cx,
        );
    }
    pub(super) fn capture(
        &mut self,
        env_id: Uuid,
        key: String,
        result: Result<String, String>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let value = match result {
            Ok(s) => s,
            Err(e) => return self.note(format!("Variable not saved · {e}"), true, cx),
        };
        if self.writing || self.editing_panel() {
            return self.note("Variable not saved · finish editing first", true, cx);
        }
        let mut ws = self.ws().clone();
        let Some(env) = ws.environments.iter_mut().find(|e| e.id == env_id) else {
            return;
        };
        env.variables.insert(
            key.clone(),
            EnvironmentValue {
                value,
                enabled: true,
                secret: true,
            },
        );
        self.persist(
            ws,
            move |v, _, cx| v.note(format!("Updated secret · {key}"), false, cx),
            w,
            cx,
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inherited_defaults_respect_case_and_override() {
        let root = Uuid::new_v4();
        let leaf = Uuid::new_v4();
        let map = HashMap::from([
            (
                root,
                Defaults {
                    base: "https://api.test/".into(),
                    bearer: "{{token}}".into(),
                    headers: vec![Header {
                        name: "X-Test".into(),
                        value: "parent".into(),
                        enabled: true,
                    }],
                },
            ),
            (
                leaf,
                Defaults {
                    base: "https://nested.test".into(),
                    ..Default::default()
                },
            ),
        ]);
        let mut r = transfer::blank();
        r.url = "/a".into();
        r.headers.entries.push(Header {
            name: "x-test".into(),
            value: "mine".into(),
            enabled: false,
        });
        let r = inherit(r, &[root, leaf], &map);
        assert_eq!(r.url, "https://nested.test/a");
        assert_eq!(r.headers.entries.len(), 1);
        assert!(r.auth.is_some());
    }
    #[test]
    fn generated_values_stable_per_request() {
        let mut r = transfer::blank();
        r.url = "https://test/{{$uuid}}/{{$uuid}}".into();
        let p = insomnia_application::request_preparation::RequestPreparation::prepare(&r, None)
            .unwrap();
        let parts: Vec<_> = p.url.split('/').collect();
        assert_eq!(parts[3], parts[4]);
        assert!(Uuid::parse_str(parts[3]).is_ok());
    }
    #[test]
    fn extract_single_only() {
        let body = br#"{"data":[{"token":"abc"},{"token":"xyz"}]}"#;
        assert_eq!(extract(body, "$.data[0].token").unwrap(), "abc");
        assert!(extract(body, "$.data[*].token").is_err());
    }
}
