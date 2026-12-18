use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap};

pub(super) const EXAMPLE: &str = r#"[
  {"method":"GET","path":"/orders","query":{"preview":"1"},"headers":{"X-Mock":"preview"},"body":[]},
  {"method":"POST","path":"/orders","status":201,"action":"create"},
  {"method":"GET","path":"/orders/{id}","action":"read"}
]"#;

pub(super) fn initial(text: &str) -> String {
    format!(r#"[{{"method":"GET","path":"/","body":{text}}}]"#)
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    method: String,
    path: String,
    #[serde(default)]
    query: BTreeMap<String, String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default = "ok")]
    status: u16,
    #[serde(default)]
    body: Value,
    #[serde(default)]
    action: Action,
}
fn ok() -> u16 {
    200
}
#[derive(Deserialize, Serialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Action {
    #[default]
    Fixed,
    Create,
    Read,
}

pub(super) struct Routes(Vec<Rule>);
#[derive(Default)]
pub(super) struct Store {
    rows: HashMap<(String, u64), String>,
    next: u64,
    size: usize,
}
pub(super) struct Reply(pub u16, pub String, pub String);
impl Reply {
    pub fn empty(status: u16) -> Self {
        Self(status, "{}".into(), String::new())
    }
}

fn header(key: &str, value: &str) -> bool {
    let key = key.to_ascii_lowercase();
    (key.starts_with("x-") || matches!(key.as_str(), "retry-after" | "etag" | "content-language"))
        && key != "x-content-type-options"
        && key.len() <= 64
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && value.len() <= 512
        && value.bytes().all(|b| b == b' ' || b.is_ascii_graphic())
}
fn method_ok(method: &str) -> bool {
    matches!(method, "GET" | "POST" | "PUT" | "PATCH" | "DELETE")
}
impl Routes {
    pub fn parse(text: &str) -> Result<Self, &'static str> {
        if text.len() > 256 * 1024 {
            return Err("Routes exceed 256 KiB");
        }
        let rules: Vec<Rule> =
            serde_json::from_str(text).map_err(|_| "Expected a JSON array of mock routes")?;
        if rules.is_empty() || rules.len() > 100 {
            return Err("Use 1 to 100 routes");
        }
        for r in &rules {
            if !method_ok(&r.method)
                || !r.path.starts_with('/')
                || r.path.contains(['?', '#', '\r', '\n', ' '])
                || !(200..=599).contains(&r.status)
            {
                return Err("Invalid route method, path or status");
            }
            if r.headers.len() > 12 || !r.headers.iter().all(|(k, v)| header(k, v)) {
                return Err("Unsupported mock response header");
            }
            match r.action {
                Action::Create
                    if r.method != "POST" || r.path.contains('{') || r.path.ends_with('/') =>
                {
                    return Err("Create needs POST and a collection path");
                }
                Action::Read if r.method != "GET" || !r.path.ends_with("/{id}") => {
                    return Err("Read needs GET and a path ending in /{id}");
                }
                _ => {}
            }
        }
        Ok(Self(rules))
    }
    pub fn dispatch(&self, method: &str, target: &str, input: &[u8], store: &mut Store) -> Reply {
        let (path, args) = target.split_once('?').unwrap_or((target, ""));
        let path = if path.is_empty() { "/" } else { path };
        let args = url::form_urlencoded::parse(args.as_bytes()).collect::<Vec<_>>();
        for r in &self.0 {
            if r.method != method
                || !r
                    .query
                    .iter()
                    .all(|(k, v)| args.iter().any(|(a, b)| a == k && b == v))
            {
                continue;
            }
            let mut left = path.split('/');
            if !r.path.split('/').all(|segment| {
                left.next().is_some_and(|s| {
                    s == segment
                        || (segment.starts_with('{') && segment.ends_with('}') && !s.is_empty())
                })
            }) || left.next().is_some()
            {
                continue;
            }
            let body = match r.action {
                Action::Fixed => r.body.to_string(),
                Action::Create => {
                    let Ok(Value::Object(mut object)) = serde_json::from_slice(input) else {
                        return Reply::empty(400);
                    };
                    if store.rows.len() >= 256 {
                        return Reply::empty(507);
                    }
                    let id = store.next + 1;
                    object.insert("id".into(), json!(id));
                    let value = Value::Object(object).to_string();
                    if store.size + value.len() > 1024 * 1024 {
                        return Reply::empty(507);
                    }
                    store.size += value.len();
                    store.next = id;
                    store.rows.insert((path.to_owned(), id), value.clone());
                    value
                }
                Action::Read => {
                    let Some((collection, id)) = path.rsplit_once('/') else {
                        continue;
                    };
                    let Some(value) = id
                        .parse()
                        .ok()
                        .and_then(|id| store.rows.get(&(collection.to_owned(), id)))
                    else {
                        return Reply::empty(404);
                    };
                    value.clone()
                }
            };
            let headers = r
                .headers
                .iter()
                .map(|(k, v)| format!("{k}: {v}\r\n"))
                .collect();
            return Reply(
                r.status,
                if matches!(r.status, 204 | 205 | 304) {
                    String::new()
                } else {
                    body
                },
                headers,
            );
        }
        Reply::empty(404)
    }
}

pub(super) fn examples(text: &str) -> Result<String, &'static str> {
    if text.len() > 1024 * 1024 {
        return Err("OpenAPI document exceeds 1 MiB");
    }
    let value: Value =
        crate::yaml::parse(text.as_bytes()).map_err(|_| "Expected OpenAPI YAML or JSON")?;
    let paths = value["paths"].as_object().ok_or("Missing paths")?;
    let mut routes = Vec::new();
    for (path, operations) in paths {
        for (verb, op) in operations.as_object().into_iter().flatten() {
            let method = verb.to_ascii_uppercase();
            if !method_ok(&method) {
                continue;
            }
            for (key, response) in op["responses"].as_object().into_iter().flatten() {
                let Ok(status) = key.parse::<u16>() else {
                    continue;
                };
                let item = &response["content"]["application/json"];
                let Some(example) = item
                    .get("example")
                    .or_else(|| {
                        item["examples"]
                            .as_object()?
                            .values()
                            .find_map(|v| v.get("value"))
                    })
                    .or_else(|| item["schema"].get("example"))
                else {
                    continue;
                };
                routes.push(json!({"method":method,"path":path,"status":status,"body":example}));
                break;
            }
        }
    }
    if routes.is_empty() {
        return Err("No inline JSON response examples");
    }
    let result = serde_json::to_string_pretty(&routes).map_err(|_| "Invalid examples")?;
    Routes::parse(&result)?;
    Ok(result)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn generate_examples_without_remote_fetches() {
        let text = r#"paths:
  /orders/{id}:
    get:
      responses:
        "201":
          content:
            application/json:
              examples: {test: {value: {active: true}}}
"#;
        let routes = Routes::parse(&examples(text).unwrap()).unwrap();
        let reply = routes.dispatch("GET", "/orders/7", &[], &mut Store::default());
        assert_eq!(reply.0, 201);
        assert_eq!(reply.1, r#"{"active":true}"#);
        assert!(examples("paths: {}").is_err());
    }
    #[test]
    fn keeps_openapi_status_keys_and_example_types() {
        let text = r#"paths:
  /items:
    get:
      responses:
        200:
          content:
            application/json:
              example: {code: "001", mode: off, active: false}
"#;
        let routes: Value = serde_json::from_str(&examples(text).unwrap()).unwrap();
        assert_eq!(routes[0]["status"], 200);
        assert_eq!(
            routes[0]["body"],
            json!({"code":"001","mode":"off","active":false})
        );
    }

    #[test]
    fn reject_header_injection_and_invalid_routes() {
        for h in [
            r#"{"Set-Cookie":"no"}"#,
            r#"{"X-A":"a\r\nb"}"#,
            r#"{"Connection":"upgrade"}"#,
        ] {
            let text = format!(r#"[{{"method":"GET","path":"/","headers":{h}}}]"#);
            assert!(Routes::parse(&text).is_err());
        }
        assert!(Routes::parse("[]").is_err());
        assert!(Routes::parse(EXAMPLE).is_ok());
    }
}
