//! Import passive HTTP definitions only. Never run scripts or open file paths
//! contained in an export. All imported entities get fresh, local IDs.
use super::*;
use runner::javascript::Scripts;
use serde_json::Value;
use std::collections::HashMap;
mod browser;
pub(super) use browser::Browser;
mod openapi;
pub(super) mod postman;
pub(crate) mod refresh;

mod har;
mod v5;

struct Preview {
    v5_ids: Option<portable::V5Ids>,
    workspace: Workspace,
    requests: usize,
    skipped: usize,
    scripts: Vec<String>,
    hooks: HashMap<Uuid, Scripts>,
    unsupported_js: bool,
}
pub(super) fn batch_collection(
    bytes: &[u8],
    skip_scripts: bool,
    allow_scripts: bool,
) -> Result<(Workspace, Vec<String>, HashMap<Uuid, Scripts>), &'static str> {
    let data: Value = serde_json::from_slice(bytes).map_err(|_| "Invalid collection JSON")?;
    if !data["info"].is_object() {
        return Err("Expected Postman v2 JSON");
    }
    let preview = postman::parse(&data).map_err(|e| match e.as_str() {
        postman::SCRIPT_LIMIT_ERROR => postman::SCRIPT_LIMIT_ERROR,
        _ => "Cannot read collection",
    })?;
    if preview.skipped != 0 {
        return Err("Unsupported request in collection");
    }
    if skip_scripts && allow_scripts {
        return Err("Choose either --allow-scripts or --skip-postman-scripts");
    }
    if allow_scripts {
        if preview.unsupported_js {
            return Err("External, malformed or oversized Postman script");
        }
        return Ok((preview.workspace, Vec::new(), preview.hooks));
    }
    if !preview.scripts.is_empty() && !skip_scripts {
        return Err("Review Postman scripts and pass --allow-scripts or --skip-postman-scripts");
    }
    Ok((preview.workspace, preview.scripts, HashMap::new()))
}
fn string(v: &Value, key: &str) -> String {
    v[key]
        .as_str()
        .unwrap_or_default()
        .replace("{{ _.", "{{")
        .replace("{{_.", "{{")
}
fn request(v: &Value) -> Option<Request> {
    let mut r = transfer::blank();
    r.url = string(v, "url");
    r.name = string(v, "name");
    let verb = string(v, "method").to_uppercase();
    r.method = METHODS.into_iter().find(|m| method(m) == verb)?;
    if r.url.is_empty() {
        return None;
    }
    for h in v["headers"].as_array().into_iter().flatten() {
        r.headers.entries.push(Header {
            name: string(h, "name"),
            value: string(h, "value"),
            enabled: h["disabled"] != true,
        });
    }
    for p in v["parameters"].as_array().into_iter().flatten() {
        r.query.push(QueryParam {
            name: string(p, "name"),
            value: string(p, "value"),
            enabled: p["disabled"] != true,
        });
    }
    let body = &v["body"];
    if body["fileName"].is_string() || body["params"].as_array().is_some_and(|p| !p.is_empty()) {
        return None;
    }
    if body["text"].is_string() {
        let text = string(body, "text");
        let mime = string(body, "mimeType");
        if !mime.is_empty()
            && !r
                .headers
                .entries
                .iter()
                .any(|h| h.name.eq_ignore_ascii_case("content-type"))
        {
            r.headers.entries.push(Header {
                name: "Content-Type".into(),
                value: mime.clone(),
                enabled: true,
            })
        }
        r.body = Some(if mime.contains("json") {
            Body::Json(text)
        } else {
            Body::Raw(text)
        });
    }
    let a = &v["authentication"];
    if a["disabled"] != true {
        r.auth = match a["type"].as_str() {
            None | Some("" | "none") => None,
            Some("basic") => Some(Auth::Basic {
                username: string(a, "username"),
                password: string(a, "password"),
            }),
            Some("bearer") => Some(Auth::Bearer {
                token: string(a, "token"),
            }),
            _ => return None,
        };
    }
    Some(r)
}
#[cfg(test)]
fn parse(bytes: &[u8]) -> Result<Preview, String> {
    parse_linked(bytes, &mut HashMap::new())
}
fn catalog(bytes: &[u8]) -> Result<browser::Catalog, String> {
    let mut links = HashMap::new();
    let mut result = browser::Catalog::new(parse_linked(bytes, &mut links)?);
    result.duplicate_ids = refresh::duplicate_ids(&links);
    result.links = links;
    Ok(result)
}
fn parse_linked(
    bytes: &[u8],
    links: &mut HashMap<Uuid, refresh::Source>,
) -> Result<Preview, String> {
    let data: Value = serde_json::from_slice(bytes)
        .or_else(|_| crate::yaml::parse(bytes))
        .map_err(|_| "Choose valid OpenAPI YAML/JSON, HAR, Postman or Insomnia YAML/JSON")?;
    if data["log"].is_object() && data["log"].get("entries").is_some() {
        return har::parse(&data["log"]["entries"]);
    }
    if data["openapi"].is_string() || data["swagger"].is_string() {
        return openapi::parse(&data, links);
    }
    if data["item"].is_array() && data["info"].is_object() {
        return postman::parse(&data);
    }
    if matches!(
        data["type"].as_str(),
        Some("collection.insomnia.rest/5.0" | "spec.insomnia.rest/5.0")
    ) {
        return v5::parse(&data);
    }
    if data["__export_format"] != 4 {
        return Err("Choose OpenAPI 3, Swagger 2, HAR, Postman v2 or Insomnia v4/v5".into());
    }
    let resources = data["resources"].as_array().ok_or("Missing resources")?;
    if resources.len() > 10000 {
        return Err("Export exceeds 10,000 resources".into());
    }
    let mut roots = resources.iter().filter(|v| v["_type"] == "workspace");
    let root = roots.next().ok_or("Missing workspace")?;
    if roots.next().is_some() {
        return Err("Export one workspace at a time".into());
    }
    let mut workspace = Workspace::new(string(root, "name"));
    workspace.name.push_str(" (imported)");
    let mut by_parent = HashMap::<&str, Vec<&Value>>::new();
    let mut ids = HashSet::new();
    let mut skipped = resources.len() - 1;
    for v in resources {
        if let Some(id) = v["_id"].as_str()
            && !ids.insert(id)
        {
            return Err("Duplicate resource ID".into());
        }
        match v["_type"].as_str() {
            Some("request_group" | "folder" | "request") => {
                if let Some(parent) = v["parentId"].as_str() {
                    by_parent.entry(parent).or_default().push(v)
                }
            }
            Some("environment") => {
                let mut env = Environment::new(string(v, "name"));
                if let Some(vars) = v["data"].as_object() {
                    for (key, value) in vars {
                        if let Some(text) = value.as_str() {
                            env.variables.insert(
                                key.clone(),
                                EnvironmentValue {
                                    value: text.to_owned(),
                                    enabled: true,
                                    secret: true,
                                },
                            );
                        }
                    }
                }
                workspace.environments.push(env);
                skipped -= 1;
            }
            _ => (),
        }
    }
    #[derive(Default)]
    struct LegacyScripts {
        size: usize,
        by_request: HashMap<Uuid, Scripts>,
        count: usize,
    }
    impl LegacyScripts {
        fn read(&mut self, node: &Value, parent: &Scripts) -> Result<Scripts, String> {
            let mut scripts = parent.clone();
            for (field, before) in [("preRequestScript", true), ("afterResponseScript", false)] {
                if let Some(s) = node[field].as_str().filter(|s| !s.trim().is_empty()) {
                    self.count += 1;
                    scripts.append(before, s);
                }
            }
            scripts.validate()?;
            self.size += scripts.before.len() + scripts.after.len();
            if self.size > 2 * 1024 * 1024 {
                return Err("JavaScript exceeds 2 MiB per run".into());
            }
            Ok(scripts)
        }
    }
    fn populate(
        parent: &str,
        js: &mut LegacyScripts,
        inherited: &Scripts,
        folder: &mut Collection,
        tree: &HashMap<&str, Vec<&Value>>,
        depth: usize,
        requests: &mut usize,
        skipped: &mut usize,
    ) -> Result<(), String> {
        if depth > 40 {
            return Err("Folders nested too deeply".into());
        }
        for &v in tree.get(parent).into_iter().flatten() {
            let scripts = js.read(v, inherited)?;
            if v["_type"] == "request" {
                if let Some(r) = request(v) {
                    if !scripts.empty() {
                        js.by_request.insert(r.id, scripts);
                    }
                    folder.requests.push(r);
                    *requests += 1;
                    *skipped -= 1
                }
            } else if let Some(id) = v["_id"].as_str() {
                let mut child = Collection::new(string(v, "name"));
                populate(
                    id,
                    js,
                    &scripts,
                    &mut child,
                    tree,
                    depth + 1,
                    requests,
                    skipped,
                )?;
                folder.collections.push(child);
                *skipped -= 1;
            }
        }
        Ok(())
    }
    let mut js = LegacyScripts::default();
    let inherited = js.read(root, &Scripts::default())?;
    let mut folder = Collection::new("Imported requests");
    let mut requests = 0;
    populate(
        root["_id"].as_str().ok_or("Missing workspace ID")?,
        &mut js,
        &inherited,
        &mut folder,
        &by_parent,
        0,
        &mut requests,
        &mut skipped,
    )?;
    if requests == 0 {
        return Err("No supported HTTP requests found".into());
    }
    workspace.collections = std::mem::take(&mut folder.collections);
    if !folder.requests.is_empty() {
        workspace.collections.push(folder)
    }
    Ok(Preview {
        v5_ids: None,
        workspace,
        requests,
        skipped: skipped + js.count,
        scripts: vec![],
        hooks: js.by_request,
        unsupported_js: false,
    })
}
impl InsomniaAppView {
    pub(super) fn import_collection(&mut self, w: &mut Window, cx: &mut Cx) {
        self.defer_restart();
        cx.notify();
        self.import_source(None, w, cx)
    }
    pub(super) fn import_source(&mut self, source: Option<String>, w: &mut Window, cx: &mut Cx) {
        let services = self.services.clone();
        let paths = source.is_none().then(|| {
            cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            })
        });
        self.note("Reading collection…", false, cx);
        cx.spawn_in(w, async move |this, cx| {
            let preview = if let Some(paths) = paths {
                let Ok(Ok(Some(files))) = paths.await else {
                    let _ = this.update(cx, |v, cx| v.note("Import cancelled", false, cx));
                    return;
                };
                let Some(file) = files.into_iter().next() else {
                    return;
                };
                tokio::task::spawn_blocking(move || {
                    use std::io::Read;
                    const MAX: u64 = 16 * 1024 * 1024;
                    let mut bytes = Vec::new();
                    std::fs::File::open(file)
                        .and_then(|f| f.take(MAX + 1).read_to_end(&mut bytes))
                        .map_err(|e| e.to_string())?;
                    if bytes.len() as u64 > MAX {
                        return Err("Choose an export smaller than 16 MiB".into());
                    }
                    catalog(&bytes)
                })
                .await
                .unwrap_or_else(|_| Err("Import interrupted".into()))
            } else {
                match tokio::spawn(async move { services.fetch_spec(source.unwrap()).await }).await
                {
                    Ok(Ok(bytes)) => tokio::task::spawn_blocking(move || catalog(&bytes))
                        .await
                        .unwrap_or_else(|_| Err("Import interrupted".into())),
                    Ok(Err(e)) => Err(e),
                    Err(_) => Err("Import interrupted".into()),
                }
            };
            let preview = match preview {
                Ok(p) => p,
                Err(e) => {
                    let _ = this.update(cx, |v, cx| v.note(e, true, cx));
                    return;
                }
            };
            let _ = this.update_in(cx, |v, w, cx| v.browse_import(preview, w, cx));
        })
        .detach()
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn legacy_javascript_stays_in_a_separate_import_preview() {
        let result=super::parse(br#"{"__export_format":4,"resources":[
            {"_type":"workspace","_id":"w","name":"API","preRequestScript":"setup()"},
            {"_type":"request","parentId":"w","url":"https://example.test/","method":"GET","afterResponseScript":"check()"}]}"#).unwrap();
        let hooks = &result.hooks[&result.workspace.collections[0].requests[0].id];
        assert!(hooks.before.contains("setup()") && hooks.after.contains("check()"));
        assert_eq!(result.skipped, 2);
    }
    #[test]
    fn imports_nested_requests_skips_files() {
        let data=br#"{"__export_format":4,"resources":[
            {"_type":"workspace","_id":"w","name":"API"},
            {"_type":"request","parentId":"g","method":"GET","name":"List","url":"{{ _.host }}/items"},
            {"_type":"request_group","_id":"g","name":"Group","parentId":"w"},
            {"_type":"request","parentId":"g","method":"POST","url":"https://example.com","body":{"fileName":"private"}}
        ]}"#;
        let result = super::parse(data).unwrap();
        assert_eq!((result.requests, result.skipped), (1, 1));
        assert_eq!(
            result.workspace.collections[0].requests[0].url,
            "{{host }}/items"
        );
    }

    #[test]
    fn imports_yaml_with_anchors_and_literal_urls() {
        let data = br#"__export_format: 4
workspace: &root ws_1
resources:
  - {_type: workspace, _id: *root, name: Shop}
  - _type: request
    parentId: *root
    method: GET
    name: List
    url: >-
      https://example.com/items?sort=001
"#;
        let result = super::parse(data).unwrap();
        assert_eq!((result.requests, result.skipped), (1, 0));
        assert_eq!(
            result.workspace.collections[0].requests[0].url,
            "https://example.com/items?sort=001"
        );
    }
}
