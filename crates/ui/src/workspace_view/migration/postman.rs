use super::*;

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().into()
}

pub(in crate::workspace_view) fn auth(value: &Value) -> Option<Option<Auth>> {
    let Some(kind) = value["type"].as_str() else {
        return Some(None);
    };
    let fields = &value[kind];
    let get = |key: &str| {
        fields
            .as_array()
            .and_then(|list| list.iter().find(|f| f["key"] == key))
            .map(|f| text(f, "value"))
            .unwrap_or_else(|| text(fields, key))
    };
    Some(match kind {
        "noauth" => None,
        "basic" => Some(Auth::Basic {
            username: get("username"),
            password: get("password"),
        }),
        "bearer" => Some(Auth::Bearer {
            token: get("token"),
        }),
        "apikey" => Some(Auth::ApiKey {
            key: get("key"),
            value: get("value"),
            location: if get("in") == "query" {
                ApiKeyLocation::Query
            } else {
                ApiKeyLocation::Header
            },
        }),
        _ => return None,
    })
}

pub(in crate::workspace_view) fn request(item: &Value, parent_auth: &Value) -> Option<Request> {
    let src = &item["request"];
    let mut r = transfer::blank();
    r.name = text(item, "name");
    let verb = src["method"].as_str().unwrap_or("GET").to_ascii_uppercase();
    r.method = METHODS.into_iter().find(|m| method(m) == verb)?;
    let url = &src["url"];
    r.url = src
        .as_str()
        .or_else(|| url.as_str())
        .or_else(|| url["raw"].as_str())
        .unwrap_or_default()
        .to_owned();
    if r.url.is_empty() {
        let host = url["host"].as_str().map(str::to_owned).or_else(|| {
            url["host"].as_array().map(|parts| {
                parts
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(".")
            })
        })?;
        if host.is_empty() {
            return None;
        }
        let prefix = url["protocol"]
            .as_str()
            .map(|s| format!("{s}://"))
            .unwrap_or_default();
        let port = url["port"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(|s| format!(":{s}"))
            .unwrap_or_default();
        let path = url["path"].as_str().map(str::to_owned).unwrap_or_else(|| {
            url["path"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("/")
        });
        r.url = format!("{prefix}{host}{port}/{path}");
    }
    if let Some(params) = url["query"].as_array().filter(|q| !q.is_empty()) {
        if let Some(i) = r.url.find('?') {
            r.url.truncate(i);
        }
        for p in params {
            r.query.push(QueryParam {
                name: text(p, "key"),
                value: text(p, "value"),
                enabled: p["disabled"] != true,
            });
        }
    }
    if let Some(vars) = url["variable"].as_array() {
        let bindings: HashMap<_, _> = vars
            .iter()
            .filter(|v| v["disabled"] != true)
            .filter_map(|v| Some((v["key"].as_str()?, v["value"].as_str()?)))
            .collect();
        let (base, suffix) = r
            .url
            .split_at(r.url.find(['?', '#']).unwrap_or(r.url.len()));
        let mut resolved = String::new();
        for (i, segment) in base.split('/').enumerate() {
            if i > 0 {
                resolved.push('/');
            }
            let value = segment
                .strip_prefix(':')
                .and_then(|k| bindings.get(k))
                .copied()
                .unwrap_or(segment);
            if resolved.len() + value.len() > 1024 * 1024 {
                return None;
            }
            resolved.push_str(value);
        }
        resolved.push_str(suffix);
        r.url = resolved;
    }
    if let Some(raw) = src["header"].as_str() {
        for line in raw.lines().filter(|s| !s.trim().is_empty()) {
            let (name, value) = line.split_once(':')?;
            r.headers.entries.push(Header {
                name: name.trim().into(),
                value: value.trim().into(),
                enabled: true,
            });
        }
    }
    for h in src["header"].as_array().into_iter().flatten() {
        r.headers.entries.push(Header {
            name: text(h, "key"),
            value: text(h, "value"),
            enabled: h["disabled"] != true,
        });
    }
    r.auth = auth(if src["auth"].is_null() {
        parent_auth
    } else {
        &src["auth"]
    })?;
    let body = &src["body"];
    if body["disabled"] != true {
        r.body = match body["mode"].as_str() {
            None => None,
            Some("graphql") => {
                let graph = &body["graphql"];
                let query = graph["query"].as_str()?;
                let vars = match &graph["variables"] {
                    Value::Null => serde_json::json!({}),
                    Value::String(s) if s.trim().is_empty() => serde_json::json!({}),
                    Value::String(s) => serde_json::from_str(s).ok()?,
                    v => v.clone(),
                };
                if !vars.is_object() || query.trim().is_empty() {
                    return None;
                }
                let mut payload = serde_json::json!({"query":query,"variables":vars});
                if let Some(name) = graph["operationName"].as_str() {
                    payload["operationName"] = name.into();
                }
                Some(Body::Json(payload.to_string()))
            }
            Some("raw") => {
                let raw = text(body, "raw");
                let json = body["options"]["raw"]["language"] == "json"
                    || r.headers.entries.iter().any(|h| {
                        h.enabled
                            && h.name.eq_ignore_ascii_case("content-type")
                            && h.value.to_ascii_lowercase().contains("json")
                    });
                Some(if json {
                    Body::Json(raw)
                } else {
                    Body::Raw(raw)
                })
            }
            Some("urlencoded") => Some(Body::Form(
                body["urlencoded"]
                    .as_array()?
                    .iter()
                    .map(|f| FormField {
                        name: text(f, "key"),
                        value: text(f, "value"),
                        enabled: f["disabled"] != true,
                    })
                    .collect(),
            )),
            Some("formdata") => {
                let mut fields = Vec::new();
                for f in body["formdata"].as_array()? {
                    if f["type"] == "file" || !f["src"].is_null() {
                        return None;
                    }
                    fields.push(MultipartField {
                        name: text(f, "key"),
                        value: MultipartValue::Text(text(f, "value")),
                        enabled: f["disabled"] != true,
                    });
                }
                Some(Body::Multipart(fields))
            }
            _ => return None,
        };
    }
    Some(r)
}

fn enabled(e: &Value) -> bool {
    if e["disabled"] == true {
        return false;
    }
    let script = &e["script"];
    if !script["src"].is_null() {
        return true;
    }
    match &script["exec"] {
        Value::String(line) => !line.trim().is_empty(),
        Value::Array(lines) => lines
            .iter()
            .any(|line| line.as_str().is_none_or(|s| !s.trim().is_empty())),
        _ => true,
    }
}

fn inherit_scripts(node: &Value, parent: &Scripts, preview: &mut Preview) -> Scripts {
    let mut scripts = parent.clone();
    let location = scripts.location.get_or_insert_with(Default::default);
    let name = node["name"]
        .as_str()
        .or_else(|| node["info"]["name"].as_str())
        .unwrap_or("Postman");
    if name.len() + location.path.iter().map(String::len).sum::<usize>() <= 4096 {
        location.path.push(name.to_owned());
    } else {
        preview.unsupported_js = true;
    }
    location.id = node["id"]
        .as_str()
        .filter(|id| id.len() <= 256)
        .unwrap_or_default()
        .into();
    if let Some(events) = node.get("event").filter(|v| !v.is_null()) {
        let Some(events) = events.as_array() else {
            preview.unsupported_js = true;
            return scripts;
        };
        for event in events.iter().filter(|e| enabled(e)) {
            let script = &event["script"];
            let phase = match event["listen"].as_str() {
                Some("test") => false,
                Some("prerequest") => true,
                _ => {
                    preview.unsupported_js = true;
                    continue;
                }
            };
            let source = match &script["exec"] {
                Value::String(s) => Some(s.clone()),
                Value::Array(lines) => lines
                    .iter()
                    .map(Value::as_str)
                    .collect::<Option<Vec<_>>>()
                    .map(|v| v.join("\n")),
                _ => None,
            };
            if let Some(source) = source
                && script["src"].is_null()
                && (script["type"].is_null()
                    || matches!(
                        script["type"].as_str(),
                        Some("text/javascript" | "application/javascript" | "javascript")
                    ))
                && source.len() + scripts.before.len() + scripts.after.len() + 32 <= 128 * 1024
            {
                scripts.append(phase, &source);
            } else {
                preview.unsupported_js = true;
            }
        }
    }
    scripts
}

struct Budget {
    script_bytes: usize,
    items: usize,
    auth_bytes: usize,
}
fn populate(
    items: &[Value],
    parent: &Value,
    scripts: &Scripts,
    folder: &mut Collection,
    preview: &mut Preview,
    depth: usize,
    budget: &mut Budget,
) -> Result<(), String> {
    if depth > 40 {
        return Err("Postman folders nested too deeply".into());
    }
    for item in items {
        budget.items = budget
            .items
            .checked_sub(1)
            .ok_or("Collection exceeds 10,000 items")?;
        let hooks = inherit_scripts(item, scripts, preview);
        let size = hooks.before.len() + hooks.after.len();
        let hooks = if let Some(left) = budget.script_bytes.checked_sub(size) {
            budget.script_bytes = left;
            hooks
        } else {
            preview.unsupported_js = true;
            Scripts::default()
        };
        if let Some(children) = item["item"].as_array() {
            let mut child = Collection::new(text(item, "name"));
            let inherited = if item["auth"].is_null() {
                parent
            } else {
                &item["auth"]
            };
            populate(
                children,
                inherited,
                &hooks,
                &mut child,
                preview,
                depth + 1,
                budget,
            )?;
            folder.collections.push(child);
        } else if let Some(r) = request(item, parent) {
            let cost = match &r.auth {
                Some(Auth::Basic { username, password }) => username.len() + password.len(),
                Some(Auth::Bearer { token }) => token.len(),
                Some(Auth::ApiKey { key, value, .. }) => key.len() + value.len(),
                None => 0,
            };
            budget.auth_bytes = budget
                .auth_bytes
                .checked_sub(cost)
                .ok_or("Too much inherited authentication data")?;
            if !hooks.empty() || hooks.location.as_ref().is_some_and(|l| !l.id.is_empty()) {
                preview.hooks.insert(r.id, hooks);
            }
            folder.requests.push(r);
            preview.requests += 1;
        } else {
            preview.skipped += 1;
        }
    }
    Ok(())
}

pub(super) const SCRIPT_LIMIT_ERROR: &str = "Too many Postman scripts";

fn active_scripts(data: &Value) -> Result<Vec<String>, String> {
    fn record(out: &mut Vec<String>, label: String) -> Result<(), String> {
        if out.len() >= 10_000 {
            return Err(SCRIPT_LIMIT_ERROR.into());
        }
        out.push(label);
        Ok(())
    }
    fn visit(node: &Value, path: &str, out: &mut Vec<String>) -> Result<(), String> {
        let scope = if path.is_empty() {
            "collection"
        } else if node["item"].is_array() {
            "folder"
        } else {
            "request"
        };
        match node.get("event") {
            None | Some(Value::Null) => {}
            Some(Value::Array(events)) => {
                for (i, event) in events.iter().enumerate().filter(|(_, e)| enabled(e)) {
                    let phase = match event["listen"].as_str() {
                        Some("test") => "test",
                        Some("prerequest") => "prerequest",
                        _ => "unknown",
                    };
                    record(out, format!("{scope} {phase} {path}/event/{i}"))?;
                }
            }
            Some(_) => record(out, format!("{scope} invalid {path}/event"))?,
        }
        if let Some(items) = node["item"].as_array() {
            for (i, item) in items.iter().enumerate() {
                visit(item, &format!("{path}/item/{i}"), out)?;
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    visit(data, "", &mut out)?;
    Ok(out)
}
#[cfg(test)]
#[test]
fn postman_script_labels_contain_only_positions_and_supported_phases() {
    let data = serde_json::json!({"event":[{"listen":"test","script":{"exec":"private"}}],
        "item":[{"name":"Private folder","event":[{"listen":"prerequest","script":{"src":"private"}}],
        "item":[{"name":"private","event":[{"disabled":true},{"listen":"<private>","script":{}}]}]}]});
    let labels = active_scripts(&data).unwrap();
    assert_eq!(
        labels,
        [
            "collection test /event/0",
            "folder prerequest /item/0/event/0",
            "request unknown /item/0/item/0/event/1"
        ]
    );
    assert_eq!(
        active_scripts(&serde_json::json!({"event":"private"})).unwrap(),
        ["collection invalid /event"]
    );
    let mut many = serde_json::json!({"event":vec![Value::Null;10_000]});
    assert_eq!(active_scripts(&many).unwrap().len(), 10_000);
    many["item"] = serde_json::json!([{"event":{}}]);
    assert_eq!(active_scripts(&many).unwrap_err(), SCRIPT_LIMIT_ERROR);
}

pub(super) fn parse(data: &Value) -> Result<Preview, String> {
    let name = data["info"]["name"].as_str().unwrap_or("Postman");
    let mut preview = Preview {
        v5_ids: None,
        workspace: Workspace::new(format!("{name} (imported)")),
        requests: 0,
        skipped: 0,
        scripts: vec![],
        hooks: HashMap::new(),
        unsupported_js: false,
    };
    let mut root = Collection::new(name);
    let hooks = inherit_scripts(data, &Scripts::default(), &mut preview);
    populate(
        data["item"].as_array().ok_or("Missing collection items")?,
        &data["auth"],
        &hooks,
        &mut root,
        &mut preview,
        0,
        &mut Budget {
            items: 10000,
            auth_bytes: 16 * 1024 * 1024,
            script_bytes: 2 * 1024 * 1024,
        },
    )?;
    if preview.requests == 0 {
        return Err("No supported Postman HTTP requests found".into());
    }
    preview.workspace.collections.push(root);
    let mut env = Environment::new("Collection variables");
    for v in data["variable"].as_array().into_iter().flatten() {
        let Some(key) = v["key"].as_str() else {
            continue;
        };
        let value = match &v["value"] {
            Value::String(s) => s.clone(),
            Value::Number(_) | Value::Bool(_) => v["value"].to_string(),
            _ => continue,
        };
        env.variables.insert(
            key.to_owned(),
            EnvironmentValue {
                value,
                enabled: v["disabled"] != true,
                secret: true,
            },
        );
    }
    if !env.variables.is_empty() {
        preview.workspace.active_environment = Some(env.id);
        preview.workspace.environments.push(env);
    }
    preview.scripts = active_scripts(data)?;
    Ok(preview)
}

#[cfg(test)]
mod tests {
    #[test]
    fn inherits_auth_deduplicates_params_and_excludes_files() {
        let p = super::super::parse(br#"{"info":{"name":"API"},"variable":[{"key":"host","value":"example.org"}],
          "auth":{"type":"bearer","bearer":[{"key":"token","value":"{{key}}"}]},
          "item":[{"name":"Folder","item":[{"name":"GET","request":{"method":"GET",
          "url":{"raw":"https://{{host}}?a=1","query":[{"key":"a","value":"1","disabled":true}]}}},
          {"name":"Upload","request":{"url":"https://example.org","body":{"mode":"file","file":{"src":"local"}}}}]}]}"#).unwrap();
        assert_eq!((p.requests, p.skipped), (1, 1));
        let req = &p.workspace.collections[0].collections[0].requests[0];
        assert_eq!(req.url, "https://{{host}}");
        assert!(!req.query[0].enabled);
        assert!(req.auth.is_some());
        assert!(p.workspace.active_environment.is_some());
    }
}

#[cfg(test)]
mod portable_tests {
    use super::*;
    use crate::workspace_view::portable::{encode, save};

    #[test]
    fn stable_redacted_collection_round_trips_through_the_importer() {
        let mut group = Collection::new("Private Folder");
        let mut r = transfer::blank();
        r.name = "Private Request".into();
        r.url = "https://person:pass@example.test/private?token=hidden".into();
        r.method = SomniaMethod::Post;
        r.headers.entries.push(Header {
            name: "Authorization".into(),
            value: "Bearer hidden".into(),
            enabled: true,
        });
        r.query.push(QueryParam {
            name: "private".into(),
            value: "hidden".into(),
            enabled: false,
        });
        r.body = Some(Body::Json(r#"{"value":"hidden"}"#.into()));
        r.auth = Some(Auth::Basic {
            username: "person".into(),
            password: "hidden".into(),
        });
        let mut other = r.clone();
        other.id = Uuid::new_v4();
        other.body = Some(Body::Binary("C:/private/upload.txt".into()));
        group.requests.push(other);
        group.requests.push(r);
        let mut nested = Collection::new("Data");
        let mut var = transfer::blank();
        var.url = "{{service_url}}".into();
        nested.requests.push(var);
        group.collections.push(nested);
        let groups = [group];
        let (bytes, n, omitted) = encode(&groups, false).unwrap();
        assert_eq!((n, omitted), (2, 1));
        assert_eq!(bytes, encode(&groups, false).unwrap().0);
        let text = std::str::from_utf8(&bytes).unwrap();
        for word in [
            "person",
            "private",
            "Private",
            "hidden",
            "upload.txt",
            "example.test",
            "pass@",
        ] {
            assert!(!text.contains(word));
        }
        assert!(text.contains("{{service_url}}"));
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("collection.json");
        save(&path, &bytes).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let p = super::super::parse(&bytes).unwrap();
        assert_eq!(p.requests, 2);
        let root = &p.workspace.collections[0].collections[0];
        let r = &root.requests[0];
        assert_eq!(r.method, SomniaMethod::Post);
        assert!(matches!(r.auth, Some(Auth::Basic { .. })));
        assert!(matches!(r.body, Some(Body::Json(_))));
        assert!(!r.query[0].enabled);
        assert_eq!(root.collections[0].requests[0].url, "{{service_url}}");
        assert!(
            p.workspace.environments[0]
                .variables
                .values()
                .all(|v| !v.enabled && v.value.is_empty())
        );
        assert!(
            String::from_utf8(encode(&groups, true).unwrap().0)
                .unwrap()
                .contains("Private Folder")
        );
    }
}
