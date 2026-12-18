use super::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;
mod v5;
use std::sync::Arc;
pub(super) use v5::encode_v5;

#[derive(Default, serde::Serialize, serde::Deserialize)]
pub(crate) struct V5Ids {
    pub root: Option<Uuid>,
    pub workspace: Option<Uuid>,
    pub environment: Option<Uuid>,
    entities: std::collections::HashMap<Uuid, Uuid>,
}
impl V5Ids {
    // Foreign resource IDs never become local database keys.
    pub(super) fn source(node: &Value, prefix: &str) -> Option<Uuid> {
        let value = node["meta"]["id"].as_str()?.strip_prefix(prefix)?;
        let id = Uuid::parse_str(value).ok()?;
        (value == id.simple().to_string() && !id.is_nil()).then_some(id)
    }
    pub(super) fn remember(&mut self, node: &Value, prefix: &str, local: Uuid) {
        if let Some(id) = Self::source(node, prefix) {
            self.entities.insert(local, id);
        }
    }
}

#[derive(Default)]
struct Export {
    vars: BTreeSet<String>,
    names: bool,
    insomnia: bool,
    links: Option<Arc<V5Ids>>,
    count: usize,
    items: usize,
    omitted: usize,
}

fn placeholder(s: &str) -> Option<&str> {
    let key = s.trim().strip_prefix("{{")?.strip_suffix("}}")?.trim();
    (!key.is_empty()
        && key.len() <= 80
        && key
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-')))
    .then_some(key)
}

impl Export {
    fn original(&self, id: Uuid) -> Uuid {
        self.links
            .as_ref()
            .and_then(|map| map.entities.get(&id))
            .copied()
            .unwrap_or(id)
    }
    fn slot(&mut self, source: &str, fallback: String) -> String {
        let key = placeholder(source).unwrap_or(&fallback);
        self.vars.insert(key.to_owned());
        if self.insomnia {
            format!("{{{{ _.{key} }}}}")
        } else {
            format!("{{{{{key}}}}}")
        }
    }
    fn label(&self, text: &str, default: String) -> String {
        if self.names
            && !text.trim().is_empty()
            && text.len() <= 120
            && !text.contains(['/', '\\', '?', '#', '@'])
            && !text.chars().any(char::is_control)
        {
            text.into()
        } else {
            default
        }
    }

    fn item(&mut self, r: &Request) -> Result<Option<Value>, &'static str> {
        if r.method.is_stream()
            || matches!(r.body, Some(Body::Binary(_)))
            || matches!(&r.body,Some(Body::Multipart(fields)) if fields.iter().any(|f|matches!(f.value, MultipartValue::File(_))))
        {
            self.omitted += 1;
            return Ok(None);
        }
        let id = format!("r_{}", &self.original(r.id).simple().to_string()[..16]);
        let name = self.label(&r.name, format!("{} {}", method(&r.method), id));
        let raw = self.slot(&r.url, format!("{id}_url"));
        if r.query.len() + r.headers.entries.len() > 1024 {
            return Err("Collection template is too large");
        }
        let query = r
            .query
            .iter()
            .enumerate()
            .map(|(i, q)| {
                let key = self.slot(&q.name, format!("{id}_param_{i}"));
                let value = self.slot(&q.value, format!("{id}_value_{i}"));
                json!({"key":key,"value":value,"disabled":!q.enabled})
            })
            .collect::<Vec<_>>();
        let mut headers = Vec::new();
        for (i, h) in r.headers.entries.iter().enumerate() {
            let key = match h.name.to_ascii_lowercase().as_str() {
                "content-type" | "accept" | "authorization" | "cookie" => h.name.clone(),
                _ => self.slot(&h.name, format!("{id}_header_{i}")),
            };
            let value = self.slot(&h.value, format!("{id}_header_value_{i}"));
            headers.push(json!({"key":key,"value":value,"disabled":!h.enabled}));
        }
        let mut request =
            json!({"method":method(&r.method),"url":{"raw":raw,"query":query},"header":headers});
        if let Some(b) = &r.body {
            let source = match b {
                Body::Json(s) | Body::Raw(s) => s.as_str(),
                _ => "",
            };
            let raw = self.slot(source, format!("{id}_body"));
            let lang = if matches!(b, Body::Json(_)) {
                "json"
            } else {
                "text"
            };
            request["body"] = json!({"mode":"raw","raw":raw,"options":{"raw":{"language":lang}}});
        }
        if let Some(auth) = &r.auth {
            request["auth"] = match auth {
                Auth::Bearer { token } => {
                    json!({"type":"bearer","bearer":[{"key":"token","value":self.slot(token,format!("{id}_token"))}]})
                }
                Auth::Basic { username, password } => json!({"type":"basic","basic":[
                    {"key":"username","value":self.slot(username,format!("{id}_user"))},
                    {"key":"password","value":self.slot(password,format!("{id}_password"))}
                ]}),
                Auth::ApiKey {
                    key,
                    value,
                    location,
                } => json!({"type":"apikey","apikey":[
                    {"key":"key","value":self.slot(key,format!("{id}_key_name"))},
                    {"key":"value","value":self.slot(value,format!("{id}_key"))},
                    {"key":"in","value":if matches!(location,ApiKeyLocation::Query){"query"}else{"header"}}
                ]}),
            }
        }
        self.count += 1;
        Ok(Some(json!({"name":name,"request":request})))
    }
    fn folders(&mut self, groups: &[Collection], depth: usize) -> Result<Vec<Value>, &'static str> {
        let mut out = Vec::new();
        if depth > 40 && !groups.is_empty() {
            return Err("Collection template is too large");
        }
        for group in groups {
            self.items += 1 + group.requests.len();
            if self.items > 10000 {
                return Err("Collection template is too large");
            }
            let mut items = Vec::new();
            for r in &group.requests {
                if let Some(item) = self.item(r)? {
                    items.push(if self.insomnia {
                        v5::request(self.original(r.id), item)
                    } else {
                        item
                    });
                }
                if self.vars.len() > 50000 {
                    return Err("Collection template is too large");
                }
            }
            items.extend(self.folders(&group.collections, depth + 1)?);
            if !items.is_empty() {
                let name = self.label(
                    &group.name,
                    format!(
                        "Folder {}",
                        &self.original(group.id).simple().to_string()[..12]
                    ),
                );
                out.push(if self.insomnia{json!({"name":name,"meta":{"id":format!("fld_{}",self.original(group.id).simple())},"children":items})}else{json!({"name":name,"item":items})});
            }
        }
        Ok(out)
    }
}

pub(super) fn encode(
    groups: &[Collection],
    names: bool,
) -> Result<(Vec<u8>, usize, usize), &'static str> {
    let mut export = Export {
        names,
        ..Default::default()
    };
    let items = export.folders(groups, 1)?;
    if export.count == 0 {
        return Err("No saved HTTP requests to export");
    }
    let vars = export
        .vars
        .into_iter()
        .map(|key| json!({"key":key,"value":"","disabled":true}))
        .collect::<Vec<_>>();
    let data = json!({"info":{"name":"HTTP collection","schema":"https://schema.getpostman.com/json/collection/v2.1.0/collection.json"},"item":items,"variable":vars});
    let mut bytes = serde_json::to_vec_pretty(&data).map_err(|_| "Could not export collection")?;
    bytes.push(b'\n');
    if bytes.len() > 16 * 1024 * 1024 {
        return Err("Collection template is too large");
    }
    Ok((bytes, export.count, export.omitted))
}

pub(super) fn save(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let parent = path.parent().ok_or(std::io::ErrorKind::InvalidInput)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    Ok(())
}

impl InsomniaAppView {
    pub(super) fn export_collection(&mut self, insomnia: bool, w: &mut Window, cx: &mut Cx) {
        if self.writing {
            return self.note(tr("Save in progress"), false, cx);
        }
        if !self.ws().unloaded.is_empty() {
            return self.fetch_collection(
                move |v, w, cx| v.export_collection(insomnia, w, cx),
                w,
                cx,
            );
        }
        let choice=w.prompt(PromptLevel::Info,tr("Export saved HTTP templates?"),Some(tr("Literal values become variables. Streams and file requests are omitted. Include names only after checking them for sensitive text.")),&[tr("Cancel"),tr("Hide names"),tr("Include names")],cx);
        let id = self.ws().id;
        let links = self.desktop.insomnia_ids.get(&id).cloned();
        cx.spawn_in(w, async move |this, cx| {
            let Ok(which @ (1 | 2)) = choice.await else {
                return;
            };
            let Ok(Some(groups)) = this.update(cx, |v, _| {
                (v.ws().id == id && v.ws().unloaded.is_empty()).then(|| v.ws().collections.clone())
            }) else {
                return;
            };
            let data = tokio::task::spawn_blocking(move || {
                if insomnia {
                    encode_v5(id, &groups, which == 2, links)
                } else {
                    encode(&groups, which == 2)
                }
            })
            .await
            .unwrap_or(Err("Could not export collection"));
            let (bytes, n, omitted) = match data {
                Ok(v) => v,
                Err(e) => {
                    let _ = this.update(cx, |v, cx| v.note(tr(e), true, cx));
                    return;
                }
            };
            let Ok(paths) = this.update(cx, |_, cx| {
                let home = std::env::var_os("USERPROFILE")
                    .or_else(|| std::env::var_os("HOME"))
                    .unwrap_or_else(|| ".".into());
                cx.prompt_for_new_path(
                    std::path::Path::new(&home),
                    Some(if insomnia {
                        "collection.insomnia.yaml"
                    } else {
                        "collection.postman_collection.json"
                    }),
                )
            }) else {
                return;
            };
            let Ok(Ok(Some(path))) = paths.await else {
                return;
            };
            let success = matches!(
                tokio::task::spawn_blocking(move || save(&path, &bytes)).await,
                Ok(Ok(()))
            );
            let _ = this.update(cx, |v, cx| {
                if success {
                    v.note(
                        format!("{} {n}, {} {omitted}", tr("Exported"), tr("Skipped")),
                        false,
                        cx,
                    );
                } else {
                    v.note(tr("Could not export collection"), true, cx)
                }
            });
        })
        .detach();
    }
}
