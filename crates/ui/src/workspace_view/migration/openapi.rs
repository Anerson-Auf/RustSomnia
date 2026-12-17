use super::*;
fn reference<'a>(doc: &'a Value, item: &'a Value) -> Option<&'a Value> {
    let Some(path) = item["$ref"].as_str() else {
        return Some(item);
    };
    doc.pointer(path.strip_prefix('#')?)
}
fn sample(v: &Value) -> String {
    for key in ["example", "default"] {
        if !v[key].is_null() {
            return v[key]
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| v[key].to_string());
        }
    }
    String::new()
}
pub(super) fn parse(
    doc: &Value,
    links: &mut HashMap<Uuid, refresh::Source>,
) -> Result<Preview, String> {
    let swagger = doc["swagger"] == "2.0";
    if !swagger && !string(doc, "openapi").starts_with("3.") {
        return Err("Expected OpenAPI 3.x or Swagger 2.0".into());
    }
    let title = string(&doc["info"], "title");
    let mut ws = Workspace::new(if title.is_empty() {
        "OpenAPI".to_owned()
    } else {
        title
    });
    let mut env = Environment::new("Imported");
    let base = if swagger {
        let host = string(doc, "host");
        let scheme = doc["schemes"][0].as_str().unwrap_or("https");
        if host.is_empty() {
            String::new()
        } else {
            format!("{scheme}://{host}{}", string(doc, "basePath"))
        }
    } else {
        string(&doc["servers"][0], "url")
    };
    let mut groups = std::collections::BTreeMap::new();
    let mut requests = 0;
    let mut skipped = 0;
    let mut size = 0usize;
    let paths = doc["paths"].as_object().ok_or("Missing paths")?;
    for (path, node) in paths {
        if !path.starts_with('/')
            || path.starts_with("//")
            || path.contains(['?', '#', '\\'])
            || path.chars().any(char::is_control)
        {
            return Err("Expected an OpenAPI path starting with a single slash".into());
        }
        let Some(node) = reference(doc, node) else {
            skipped += 1;
            continue;
        };
        for verb in METHODS {
            let key = method(&verb).to_lowercase();
            let op = &node[&key];
            if !op.is_object() {
                continue;
            }
            if requests >= 10000 {
                return Err("Specification exceeds 10,000 operations".into());
            }
            let mut req = transfer::blank();
            req.method = verb;
            req.name = op["summary"]
                .as_str()
                .or_else(|| op["operationId"].as_str())
                .unwrap_or(path)
                .to_owned();
            let mut route = String::new();
            let mut rest = path.as_str();
            while let Some((head, tail)) = rest.split_once('{') {
                let (param, after) = tail.split_once('}').ok_or("Unclosed path parameter")?;
                route.push_str(head);
                route.push_str(&format!("{{{{{param}}}}}"));
                rest = after;
                env.variables
                    .entry(param.into())
                    .or_insert(EnvironmentValue {
                        value: String::new(),
                        secret: false,
                        enabled: false,
                    });
            }
            route.push_str(rest);
            req.url = format!("{{{{base_url}}}}{route}");
            for p in [node, op]
                .into_iter()
                .flat_map(|x| x["parameters"].as_array().into_iter().flatten())
            {
                let Some(p) = reference(doc, p) else {
                    skipped += 1;
                    continue;
                };
                let name = string(p, "name");
                let mut value = sample(p);
                if value.is_empty() {
                    value = sample(&p["schema"])
                }
                let enabled = p["required"] == true;
                match p["in"].as_str() {
                    Some("path") => {
                        if let Some(v) = env.variables.get_mut(&name)
                            && !value.is_empty()
                        {
                            v.value = value;
                            v.enabled = true;
                        }
                    }
                    Some("query") => {
                        req.query.retain(|q| q.name != name);
                        req.query.push(QueryParam {
                            name,
                            value,
                            enabled,
                        })
                    }
                    Some("header") => {
                        req.headers
                            .entries
                            .retain(|h| !h.name.eq_ignore_ascii_case(&name));
                        req.headers.entries.push(Header {
                            name,
                            value,
                            enabled,
                        })
                    }
                    Some("body") => {
                        req.body = Some(Body::Json(if value.is_empty() {
                            "{}".into()
                        } else {
                            value
                        }))
                    }
                    _ => skipped += 1,
                }
            }
            if let Some(body) = reference(doc, &op["requestBody"]) {
                let json = &body["content"]["application/json"];
                if json.is_object() {
                    let example = if !json["example"].is_null() {
                        &json["example"]
                    } else {
                        &json["schema"]["example"]
                    };
                    req.body = Some(Body::Json(if example.is_null() {
                        "{}".into()
                    } else {
                        example.to_string()
                    }))
                } else if body.is_object() {
                    skipped += 1
                }
            } else {
                skipped += 1
            }
            size += serde_json::to_vec(&req)
                .map_err(|_| "Invalid operation")?
                .len();
            if size > 32 * 1024 * 1024 {
                return Err("Expanded operations exceed 32 MiB".into());
            }
            links.insert(
                req.id,
                refresh::Source::from(&req, op["operationId"].as_str().unwrap_or_default()),
            );
            let group = op["tags"][0].as_str().unwrap_or("Requests");
            groups
                .entry(group)
                .or_insert_with(|| Collection::new(group))
                .requests
                .push(req);
            requests += 1
        }
    }
    if requests == 0 {
        return Err("No supported HTTP operations".into());
    }
    let enabled = base.starts_with("https://") || base.starts_with("http://");
    env.variables.insert(
        "base_url".into(),
        EnvironmentValue {
            value: base.trim_end_matches('/').into(),
            secret: false,
            enabled,
        },
    );
    ws.active_environment = Some(env.id);
    ws.environments.push(env);
    ws.collections = groups.into_values().collect();
    Ok(Preview {
        workspace: ws,
        requests,
        skipped,
    })
}
#[cfg(test)]
mod tests {
    #[test]
    fn yaml_and_local_refs() {
        let p = super::super::parse(
            br#"openapi: 3.0.3
info: { title: Demo }
servers: [{ url: 'https://example.test/' }]
paths:
  /users/{id}:
    get:
      parameters: [{ $ref: '#/components/parameters/q' }]
components:
  parameters:
    q: { name: limit, in: query, schema: { default: 10 } }
"#,
        )
        .unwrap();
        let r = &p.workspace.collections[0].requests[0];
        assert_eq!(r.url, "{{base_url}}/users/{{id}}");
        assert_eq!(r.query[0].value, "10");
    }
    #[test]
    fn swagger_json() {
        let p = super::super::parse(
            br#"{"swagger":"2.0","host":"a.test","basePath":"/v1","paths":{"/ping":{"post":{}}}}"#,
        )
        .unwrap();
        assert_eq!(
            p.workspace.environments[0].variables["base_url"].value,
            "https://a.test/v1"
        );
    }
}
