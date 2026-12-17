use super::*;
use serde_json_path::JsonPath;
use std::collections::HashMap;
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct Defaults {
    pub base: String,
    pub bearer: String,
    pub headers: Vec<Header>,
}
mod profiles;
pub(crate) use profiles::Policy;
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
    let base = ids
        .iter()
        .rev()
        .filter_map(|id| settings.get(id))
        .map(|d| d.base.trim_end_matches('/'))
        .find(|s| !s.is_empty());
    let relative = req.url.starts_with('/') && !req.url.starts_with("//");
    for id in ids.iter().rev() {
        let Some(d) = settings.get(id) else { continue };
        // Template-level allow-list. A new endpoint starts a fresh credentials scope.
        // Match a whole prefix segment, never just e.g. host.test vs host.test.evil.
        let prefix = d.base.trim_end_matches('/');
        if !prefix.is_empty() {
            let within = |s: &str| {
                s == prefix
                    || s.strip_prefix(prefix)
                        .is_some_and(|tail| tail.starts_with('/'))
            };
            if relative && !base.is_some_and(within) || !relative && !within(&req.url) {
                continue;
            }
        } else if !relative || base.is_none() {
            continue;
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
    pub(super) fn profile_key(&self, id: Uuid) -> String {
        format!(
            "{}/{}/{}",
            self.ws().id,
            self.environment().map(|e| e.id).unwrap_or_default(),
            id
        )
    }
    pub(super) fn target_origin(&self, id: Uuid, cx: &App) -> Result<String, String> {
        let t = self
            .current()
            .filter(|t| t.id == id)
            .ok_or("Select the original request")?;
        let mut req = self.effective(t, cx);
        req.body = None;
        req.query.clear();
        req.headers.entries.clear();
        req.auth = None;
        let req = insomnia_application::request_preparation::RequestPreparation::prepare(
            &req,
            self.environment(),
        )
        .map_err(|_| "Resolve URL variables first")?;
        let url = url::Url::parse(&req.url).map_err(|_| "Set the target URL first")?;
        if url.scheme() != "https"
            && !(url.scheme() == "http"
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
        {
            return Err("Use HTTPS or a loopback URL".into());
        }
        Ok(url.origin().ascii_serialization())
    }
    pub(super) fn sign_in(
        &mut self,
        key: String,
        config: crate::bridge::Login,
        mut profile: crate::bridge::Transport,
        cx: &mut Cx,
    ) {
        if self.login_pending {
            return self.note("Finish the current browser sign-in first", true, cx);
        }
        self.login_pending = true;
        let services = self.services.clone();
        let (tx, rx) = tokio::sync::oneshot::channel();
        let job = tokio::spawn(async move { services.login(config, tx).await });
        self.note("Waiting for sign-in in your browser…", false, cx);
        cx.spawn(async move |this, cx| {
            if let Ok(url) = rx.await {
                let _ = this.update(cx, |_, cx| cx.open_url(&url));
            }
            let result = job
                .await
                .unwrap_or_else(|_| Err("Login interrupted".into()));
            let _ = this.update(cx, |v, cx| {
                v.login_pending = false;
                match result {
                    Ok(id) => {
                        if let Some(old) = profile.oauth.replace(id) {
                            let _ = v
                                .services
                                .write_local(&format!("oauth-v1/{old}"), String::new());
                        }
                        v.desktop.profiles.insert(key, profile);
                        v.revision += 1;
                        v.note(
                            "Signed in · OAuth overrides request auth in this environment",
                            false,
                            cx,
                        )
                    }
                    Err(e) => v.note(e, true, cx),
                }
            });
        })
        .detach()
    }
}
impl InsomniaAppView {
    pub(super) fn effective(&self, t: &Tab, cx: &App) -> Request {
        self.with_defaults(t.snapshot(cx), t.folder)
    }
    pub(super) fn with_defaults(&self, request: Request, folder: Option<Uuid>) -> Request {
        let mut ids = Vec::new();
        if let Some(folder) = folder {
            chain(&self.ws().collections, folder, &mut ids);
        }
        let policy = self.auth_policy(request.id);
        let auth = request.auth.is_some();
        let explicit = request
            .headers
            .entries
            .iter()
            .any(|h| h.name.eq_ignore_ascii_case("authorization"));
        let mut defaults = inherit(request, &ids, &self.desktop.defaults);
        if policy == Policy::Off || (policy == Policy::Own && !auth) {
            defaults.auth = None;
        }
        if policy == Policy::Off || (policy == Policy::Own && !explicit) {
            defaults
                .headers
                .entries
                .retain(|h| !h.name.eq_ignore_ascii_case("authorization"));
        }
        defaults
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
        let dialog = w.prompt(
            PromptLevel::Info,
            "Resolved URL · may contain secrets",
            Some(url.as_str()),
            &["Close"],
            cx,
        );
        cx.spawn(async move |_, _| {
            let _ = dialog.await;
        })
        .detach();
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
        assert!(r.auth.is_none());
        let mut r = transfer::blank();
        r.url = "/v1".into();
        assert!(inherit(r, &[root], &map).auth.is_some());
        let mut r = transfer::blank();
        r.url = "https://api.test.evil.invalid/v1".into();
        assert!(inherit(r, &[root], &map).auth.is_none());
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
