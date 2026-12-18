use super::*;

struct Import {
    hooks: HashMap<Uuid, Scripts>,
    remaining: usize,
    bytes: usize,
    requests: usize,
    skipped: usize,
    local: HashMap<String, EnvironmentValue>,
    ids: HashSet<String>,
    links: portable::V5Ids,
}

fn scalar(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Bool(_) | Value::Number(_) => Some(v.to_string()),
        _ => None,
    }
}

impl Import {
    fn charge(&mut self, cost: usize) -> Result<(), String> {
        self.bytes = self
            .bytes
            .checked_sub(cost)
            .ok_or("Too much inherited Insomnia data")?;
        Ok(())
    }

    fn visit(&mut self, node: &Value) -> Result<(), String> {
        self.remaining = self
            .remaining
            .checked_sub(1)
            .ok_or("Export exceeds 10,000 items")?;
        if let Some(id) = node["meta"]["id"].as_str()
            && !id.is_empty()
            && !self.ids.insert(id.into())
        {
            return Err("Duplicate resource ID".into());
        }
        if let Some(scripts) = node["scripts"].as_object() {
            self.skipped += scripts
                .values()
                .filter(|v| v.as_str().is_some_and(|s| !s.trim().is_empty()))
                .count();
        }
        Ok(())
    }

    fn vars(&mut self, data: &Value, env: &mut Environment) {
        for (key, value) in data.as_object().into_iter().flatten() {
            if let Some(value) = scalar(value) {
                env.variables.insert(
                    key.clone(),
                    EnvironmentValue {
                        value,
                        enabled: true,
                        secret: true,
                    },
                );
            } else {
                self.skipped += 1;
            }
        }
    }

    fn environment(
        &mut self,
        node: &Value,
        parent: &Environment,
        ws: &mut Workspace,
        depth: usize,
    ) -> Result<(), String> {
        if depth > 40 {
            return Err("Environments nested too deeply".into());
        }
        self.visit(node)?;
        let cost: usize = parent
            .variables
            .iter()
            .map(|(key, v)| key.len() + v.value.len() + 96)
            .sum();
        self.charge(cost)?;
        let mut env = Environment::new(node["name"].as_str().unwrap_or("Base environment"));
        env.variables.clone_from(&parent.variables);
        self.vars(&node["data"], &mut env);
        let index = ws.environments.len();
        ws.environments.push(env);
        if depth == 0 {
            ws.active_environment = Some(ws.environments[index].id);
        }
        if let Some(children) = node["subEnvironments"].as_array() {
            let parent = ws.environments[index].clone();
            for child in children {
                self.environment(child, &parent, ws, depth + 1)?;
            }
        }
        Ok(())
    }

    fn folder<'a>(
        &mut self,
        node: &'a Value,
        children: &'a [Value],
        parents: &mut Vec<&'a Value>,
        bindings: &mut Vec<HashMap<String, String>>,
    ) -> Result<Collection, String> {
        if parents.len() > 40 {
            return Err("Folders nested too deeply".into());
        }
        self.visit(node)?;
        let mut folder = Collection::new(node["name"].as_str().unwrap_or("Imported"));
        self.links.remember(node, "fld_", folder.id);
        let mut vars = HashMap::new();
        for (k, v) in node["environment"].as_object().into_iter().flatten() {
            if let Some(value) = scalar(v) {
                let key = format!("local_{}_{}", folder.id.simple(), k);
                self.local.insert(
                    key.clone(),
                    EnvironmentValue {
                        value,
                        enabled: true,
                        secret: true,
                    },
                );
                vars.insert(k.to_owned(), key);
            } else {
                self.skipped += 1;
            }
        }
        bindings.push(vars);
        parents.push(node);
        for child in children {
            if let Some(items) = child["children"].as_array() {
                folder
                    .collections
                    .push(self.folder(child, items, parents, bindings)?);
                continue;
            }
            self.visit(child)?;
            if let Some(r) = self.http(child, parents, bindings)? {
                let mut scripts = Scripts::default();
                for scope in parents.iter().copied().chain(std::iter::once(child)) {
                    for (key, before) in [("preRequest", true), ("afterResponse", false)] {
                        if let Some(source) = scope["scripts"][key].as_str() {
                            self.charge(source.len())?;
                            scripts.append(before, source);
                        }
                    }
                }
                if !scripts.empty() {
                    scripts.validate()?;
                    self.hooks.insert(r.id, scripts);
                }
                self.requests += 1;
                self.links.remember(child, "req_", r.id);
                folder.requests.push(r);
            } else {
                self.skipped += 1;
            }
        }
        parents.pop();
        bindings.pop();
        Ok(folder)
    }

    fn http(
        &mut self,
        node: &Value,
        parents: &[&Value],
        bindings: &[HashMap<String, String>],
    ) -> Result<Option<Request>, String> {
        let verb = string(node, "method").to_ascii_uppercase();
        let Some(method) = METHODS
            .into_iter()
            .find(|m| method(m) == verb && !m.is_stream())
        else {
            return Ok(None);
        };
        let body = &node["body"];
        if !body["fileName"].is_null()
            || !body["filePath"].is_null()
            || node["url"].as_str().is_none_or(|s| s.trim().is_empty())
        {
            return Ok(None);
        }
        let text =
            |obj: &Value, key: &str| rewrite(&scalar(&obj[key]).unwrap_or_default(), bindings);
        let mut r = transfer::blank();
        r.method = method;
        r.name = string(node, "name");
        r.url = text(node, "url");
        let levels = || std::iter::once(node).chain(parents.iter().rev().copied());
        let mut seen = HashSet::new();
        for level in levels() {
            let mut here = Vec::new();
            for h in level["headers"].as_array().into_iter().flatten() {
                let name = text(h, "name");
                let lower = name.to_ascii_lowercase();
                let value = text(h, "value");
                self.charge(name.len() + value.len() + 64)?;
                if seen.contains(&lower) {
                    continue;
                }
                here.push(lower);
                r.headers.entries.push(Header {
                    name,
                    value,
                    enabled: h["disabled"] != true,
                });
            }
            seen.extend(here);
        }
        for p in node["parameters"].as_array().into_iter().flatten() {
            r.query.push(QueryParam {
                name: text(p, "name"),
                value: text(p, "value"),
                enabled: p["disabled"] != true,
            });
        }
        let mime = string(body, "mimeType");
        if let Some(params) = body["params"].as_array() {
            if params.iter().any(|v| {
                v["type"] == "file" || !v["fileName"].is_null() || !v["filePath"].is_null()
            }) {
                return Ok(None);
            }
            r.body = match mime.as_str() {
                "application/x-www-form-urlencoded" => Some(Body::Form(
                    params
                        .iter()
                        .map(|p| FormField {
                            name: text(p, "name"),
                            value: text(p, "value"),
                            enabled: p["disabled"] != true,
                        })
                        .collect(),
                )),
                "multipart/form-data" => Some(Body::Multipart(
                    params
                        .iter()
                        .map(|p| MultipartField {
                            name: text(p, "name"),
                            value: MultipartValue::Text(text(p, "value")),
                            enabled: p["disabled"] != true,
                        })
                        .collect(),
                )),
                _ => return Ok(None),
            };
        } else if body["text"].is_string() {
            let payload = text(body, "text");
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
                });
            }
            r.body = Some(if mime.contains("json") {
                Body::Json(payload)
            } else {
                Body::Raw(payload)
            });
        } else if body.as_object().is_some_and(|v| !v.is_empty()) {
            return Ok(None);
        }
        for level in levels() {
            let a = &level["authentication"];
            if a["disabled"] == true {
                break;
            }
            let kind = a["type"].as_str().unwrap_or("");
            if matches!(kind, "" | "inherit") {
                continue;
            }
            if kind == "none" || kind == "noauth" {
                break;
            }
            self.charge(a.to_string().len())?;
            r.auth = Some(match kind {
                "basic" => Auth::Basic {
                    username: text(a, "username"),
                    password: text(a, "password"),
                },
                "bearer"
                    if a["prefix"]
                        .as_str()
                        .is_none_or(|p| p.is_empty() || p.eq_ignore_ascii_case("bearer")) =>
                {
                    Auth::Bearer {
                        token: text(a, "token"),
                    }
                }
                "apikey" | "apiKey" => Auth::ApiKey {
                    key: text(a, "key"),
                    value: text(a, "value"),
                    location: match a["addTo"].as_str() {
                        None | Some("header") => ApiKeyLocation::Header,
                        Some("queryParams" | "query") => ApiKeyLocation::Query,
                        _ => return Ok(None),
                    },
                },
                _ => return Ok(None),
            });
            break;
        }
        Ok(Some(r))
    }
}

// Folder variables must stay in the protected environment, even inside URLs and bodies.
fn rewrite(input: &str, bindings: &[HashMap<String, String>]) -> String {
    let mut tail = input;
    let mut out = String::new();
    while let Some((before, after)) = tail.split_once("{{") {
        let Some((key, rest)) = after.split_once("}}") else {
            break;
        };
        let name = key.trim().strip_prefix("_.").unwrap_or(key.trim());
        let local = bindings.iter().rev().find_map(|b| b.get(name));
        out.push_str(before);
        out.push_str("{{");
        out.push_str(local.map(String::as_str).unwrap_or(name));
        out.push_str("}}");
        tail = rest;
    }
    out.push_str(tail);
    out
}

pub(super) fn parse(data: &Value) -> Result<Preview, String> {
    let list = data["collection"]
        .as_array()
        .ok_or("Missing Insomnia collection")?;
    let mut import = Import {
        hooks: HashMap::new(),
        remaining: 10000,
        bytes: 16 * 1024 * 1024,
        requests: 0,
        skipped: 0,
        local: HashMap::new(),
        ids: HashSet::new(),
        links: Default::default(),
    };
    let root = import.folder(data, list, &mut Vec::new(), &mut Vec::new())?;
    if import.requests == 0 {
        return Err("No supported HTTP requests found".into());
    }
    let mut workspace = Workspace::new(format!("{} (imported)", root.name));
    import.links.root = Some(root.id);
    workspace.collections.push(root);
    let mut base = Environment::new("Base");
    base.variables = std::mem::take(&mut import.local);
    let env = &data["environments"];
    if env.is_object() || !base.variables.is_empty() {
        import.environment(env, &base, &mut workspace, 0)?;
    } else if !env.is_null() {
        return Err("Invalid Insomnia environment".into());
    }
    import.links.workspace = portable::V5Ids::source(data, "wrk_");
    import.links.environment = portable::V5Ids::source(env, "env_");
    Ok(Preview {
        v5_ids: Some(import.links),
        workspace,
        requests: import.requests,
        skipped: import.skipped,
        scripts: vec![],
        hooks: import.hooks,
        unsupported_js: false,
    })
}

#[cfg(test)]
mod tests;
