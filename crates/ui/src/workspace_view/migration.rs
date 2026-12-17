//! Import passive HTTP definitions only. Never run scripts or open file paths
//! contained in an export. All imported entities get fresh, local IDs.
use super::*;
use serde_json::Value;
use std::collections::HashMap;
mod openapi;
mod postman;

mod har;

struct Preview {
    workspace: Workspace,
    requests: usize,
    skipped: usize,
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
fn parse(bytes: &[u8]) -> Result<Preview, String> {
    let data: Value = serde_json::from_slice(bytes)
        .or_else(|_| serde_yaml_ng::from_slice(bytes))
        .map_err(|_| "Choose valid OpenAPI YAML/JSON, HAR, Postman or Insomnia JSON")?;
    if data["log"].is_object() && data["log"].get("entries").is_some() {
        return har::parse(&data["log"]["entries"]);
    }
    if data["openapi"].is_string() || data["swagger"].is_string() {
        return openapi::parse(&data);
    }
    if data["item"].is_array() && data["info"].is_object() {
        return postman::parse(&data);
    }
    if data["__export_format"] != 4 {
        return Err("Choose OpenAPI 3, Swagger 2, HAR, Postman v2 or Insomnia v4".into());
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
    fn populate(
        parent: &str,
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
            if v["_type"] == "request" {
                if let Some(r) = request(v) {
                    folder.requests.push(r);
                    *requests += 1;
                    *skipped -= 1
                }
            } else if let Some(id) = v["_id"].as_str() {
                let mut child = Collection::new(string(v, "name"));
                populate(id, &mut child, tree, depth + 1, requests, skipped)?;
                folder.collections.push(child);
                *skipped -= 1;
            }
        }
        Ok(())
    }
    let mut folder = Collection::new("Imported requests");
    let mut requests = 0;
    populate(
        root["_id"].as_str().ok_or("Missing workspace ID")?,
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
        workspace,
        requests,
        skipped,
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
                    parse(&bytes)
                })
                .await
                .unwrap_or_else(|_| Err("Import interrupted".into()))
            } else {
                match tokio::spawn(async move { services.fetch_spec(source.unwrap()).await }).await
                {
                    Ok(Ok(bytes)) => tokio::task::spawn_blocking(move || parse(&bytes))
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
            let detail = format!(
                concat!(
                    "{} HTTP requests · {} environments · {} skipped resources\n",
                    "Review authentication and variables before sending. ",
                    "Scripts, local files and saved responses are excluded."
                ),
                preview.requests,
                preview.workspace.environments.len(),
                preview.skipped
            );
            let Ok(choice) = cx.update(|w, cx| {
                w.prompt(
                    PromptLevel::Info,
                    "Import into a new workspace?",
                    Some(&detail),
                    &["Cancel", "Import"],
                    cx,
                )
            }) else {
                return;
            };
            if matches!(choice.await, Ok(1)) {
                let _ = this.update_in(cx, |v, w, cx| {
                    let index = v.workspaces.len();
                    v.persist(
                        preview.workspace,
                        move |v, w, cx| {
                            if v.tabs.iter().any(|t| t.dirty || t.running.is_some()) {
                                v.note("Imported. Open the workspace from Switch.", false, cx)
                            } else {
                                v.switch_workspace(index, w, cx)
                            }
                        },
                        w,
                        cx,
                    );
                });
            }
        })
        .detach()
    }
}
#[cfg(test)]
mod tests {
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
}
