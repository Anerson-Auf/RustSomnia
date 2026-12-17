//! Offline checks shared by the desktop and CI.
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const MAX_SPEC: usize = 4 * 1024 * 1024;
pub const MAX_BODY: usize = 4 * 1024 * 1024;
type Result<T> = std::result::Result<T, String>;

pub struct Contract {
    doc: Value,
    operations: BTreeMap<String, String>,
}

fn offline(v: &Value) -> Result<()> {
    match v {
        Value::Array(values) => {
            for v in values {
                offline(v)?
            }
        }
        Value::Object(obj) => {
            for (k, v) in obj {
                if matches!(k.as_str(), "$ref" | "$dynamicRef" | "$recursiveRef")
                    && v.as_str().is_none_or(|s| !s.starts_with('#'))
                {
                    return Err("Only local schema references are allowed".into());
                }
                offline(v)?;
            }
        }
        _ => {}
    }
    Ok(())
}

pub fn compile(schema: &Value) -> Result<jsonschema::Validator> {
    offline(schema)?;
    jsonschema::options()
        .with_pattern_options(jsonschema::PatternOptions::regex())
        .build(schema)
        .map_err(|_| "Invalid or unsupported JSON Schema".into())
}

pub fn check(validator: &jsonschema::Validator, body: &[u8]) -> Result<()> {
    if body.len() > MAX_BODY {
        return Err("Response exceeds 4 MiB".into());
    }
    let instance: Value = serde_json::from_slice(body).map_err(|_| "Invalid JSON response")?;
    validator.validate(&instance).map_err(|e| {
        // Keep values and rendered validator messages out of CI.
        let path = e.instance_path().to_string();
        let rule = e.schema_path().to_string();
        let safe = |s: &str| {
            s.chars()
                .filter(|c| !c.is_control())
                .take(200)
                .collect::<String>()
        };
        format!(
            "Response field {} violates {}",
            if path.is_empty() {
                "/".into()
            } else {
                safe(&path)
            },
            safe(&rule)
        )
    })
}

fn resolve<'a>(doc: &'a Value, mut node: &'a Value) -> Result<&'a Value> {
    for _ in 0..32 {
        let Some(reference) = node["$ref"].as_str() else {
            return Ok(node);
        };
        node = reference
            .strip_prefix('#')
            .and_then(|p| doc.pointer(p))
            .ok_or("Unresolved local reference")?;
    }
    Err("Too many nested references".into())
}

fn key_valid(status: &str) -> bool {
    status == "default"
        || status.len() == 3
            && matches!(status.as_bytes()[0], b'1'..=b'5')
            && (status.as_bytes()[1..] == *b"XX" || status.bytes().all(|b| b.is_ascii_digit()))
}

fn media(s: &str) -> String {
    s.split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase()
}

fn normalize(schema: &mut Value) {
    match schema {
        Value::Object(map) => {
            if map.get("nullable") == Some(&Value::Bool(true))
                && let Some(kind) = map.get("type").and_then(Value::as_str).map(str::to_owned)
            {
                map.insert("type".into(), json!([kind, "null"]));
            }
            for (bound, exclusive) in [
                ("minimum", "exclusiveMinimum"),
                ("maximum", "exclusiveMaximum"),
            ] {
                if let Some(flag) = map.get(exclusive).and_then(Value::as_bool) {
                    map.remove(exclusive);
                    if flag && let Some(v) = map.remove(bound) {
                        map.insert(exclusive.into(), v);
                    }
                }
            }
            for v in map.values_mut() {
                normalize(v);
            }
        }
        Value::Array(list) => {
            for v in list {
                normalize(v)
            }
        }
        _ => {}
    }
}

impl Contract {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX_SPEC {
            return Err("Specification exceeds 4 MiB".into());
        }
        let doc: Value = serde_json::from_slice(bytes)
            .or_else(|_| serde_yaml_ng::from_slice(bytes))
            .map_err(|e| {
                e.location().map_or_else(
                    || "Invalid YAML or JSON".into(),
                    |l| {
                        format!(
                            "Invalid specification at line {}, column {}",
                            l.line(),
                            l.column()
                        )
                    },
                )
            })?;
        if !doc["openapi"]
            .as_str()
            .is_some_and(|s| s.starts_with("3.0.") || s.starts_with("3.1."))
        {
            return Err("Use OpenAPI 3.0 or 3.1".into());
        }
        offline(&doc)?;
        let mut operations = BTreeMap::new();
        for (path, item) in doc["paths"].as_object().ok_or("Missing paths")? {
            if !path.starts_with('/') {
                return Err("Operation path must start with /".into());
            }
            let item = resolve(&doc, item)?;
            for verb in [
                "get", "put", "post", "delete", "patch", "options", "trace", "head",
            ] {
                let Some(op) = item.get(verb) else {
                    continue;
                };
                if operations.len() >= 10000 {
                    return Err("Too many operations".into());
                }
                let route = format!("{} {path}", verb.to_ascii_uppercase());
                let name = op["operationId"].as_str().unwrap_or(&route);
                if name.trim().is_empty() || name.chars().any(char::is_control) || name.len() > 1024
                {
                    return Err("Invalid operation ID".into());
                }
                let responses = op["responses"]
                    .as_object()
                    .filter(|m| !m.is_empty())
                    .ok_or("Missing responses")?;
                let mut count = 0;
                for (key, response) in responses {
                    if key.starts_with("x-") {
                        continue;
                    }
                    if !key_valid(key) {
                        return Err("Invalid response status".into());
                    }
                    let response = resolve(&doc, response)?;
                    if !response.is_object()
                        || response.get("content").is_some_and(|v| !v.is_object())
                    {
                        return Err("Invalid response definition".into());
                    }
                    for entry in response["content"]
                        .as_object()
                        .into_iter()
                        .flatten()
                        .map(|(_, v)| v)
                    {
                        if let Some(schema) = entry.get("schema") {
                            resolve(&doc, schema)?;
                        }
                    }
                    count += 1;
                }
                if count == 0 {
                    return Err("Missing response status".into());
                }
                let pointer = format!(
                    "/paths/{}/{}",
                    path.replace('~', "~0").replace('/', "~1"),
                    verb
                );
                if operations.insert(name.to_owned(), pointer).is_some() {
                    return Err("Duplicate operation ID".into());
                }
            }
        }
        if operations.is_empty() {
            return Err("No HTTP operations".into());
        }
        Ok(Self { doc, operations })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.operations.keys().map(String::as_str)
    }

    fn operation(&self, id: &str) -> Result<&Value> {
        let pointer = self
            .operations
            .get(id)
            .ok_or("Unknown operation. Use operationId or METHOD /path")?;
        let (prefix, verb) = pointer.rsplit_once('/').unwrap();
        Ok(&resolve(
            &self.doc,
            self.doc.pointer(prefix).ok_or("Missing operation")?,
        )?[verb])
    }

    pub fn compare(&self, newer: &Self) -> Vec<String> {
        let mut changes = Vec::new();
        for name in self.names() {
            if !newer.operations.contains_key(name) {
                changes.push(format!("- {name}"));
            } else if self.operations[name] != newer.operations[name]
                || self.operation(name).ok() != newer.operation(name).ok()
            {
                changes.push(format!("~ {name}"));
            }
        }
        for name in newer.names().filter(|n| !self.operations.contains_key(*n)) {
            changes.push(format!("+ {name}"));
        }
        if self.doc["components"] != newer.doc["components"] {
            changes.push("~ components".into());
        }
        changes
    }

    pub fn response(&self, id: &str, status: u16, content_type: &str, body: &[u8]) -> Result<()> {
        if !(100..600).contains(&status) {
            return Err("Invalid HTTP status".into());
        }
        let responses = &self.operation(id)?["responses"];
        let response = responses
            .get(status.to_string())
            .or_else(|| responses.get(format!("{}XX", status / 100)))
            .or_else(|| responses.get("default"))
            .ok_or("Undocumented response status")?;
        let response = resolve(&self.doc, response)?;
        let Some(types) = response["content"].as_object().filter(|t| !t.is_empty()) else {
            return if body.is_empty() {
                Ok(())
            } else {
                Err("Expected an empty response".into())
            };
        };
        let actual = media(content_type);
        let (kind, _) = actual.split_once('/').ok_or("Missing Content-Type")?;
        let entry = [actual.clone(), format!("{kind}/*"), "*/*".into()]
            .iter()
            .find_map(|mime| {
                types
                    .iter()
                    .find(|(k, _)| media(k) == *mime)
                    .map(|(_, v)| v)
            })
            .ok_or("Undocumented Content-Type")?;
        let Some(schema) = entry.get("schema") else {
            return Ok(());
        };
        if !actual.ends_with("/json") && !actual.ends_with("+json") {
            return Err("Schema validation requires JSON".into());
        }
        let mut root = json!({"allOf":[schema],"components":self.doc.get("components").cloned().unwrap_or_else(||json!({}))});
        if self.doc["openapi"].as_str().unwrap().starts_with("3.0.") {
            normalize(&mut root);
        }
        check(&compile(&root)?, body)
    }
}
