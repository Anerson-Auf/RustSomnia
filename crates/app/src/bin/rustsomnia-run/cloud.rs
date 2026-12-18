use reqwest::{Client, header::HeaderValue, redirect::Policy};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    time::Duration,
};

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "Invalid Postman Cloud manifest";
const FORMAT: &str = "Unexpected Postman API response";
const FAILED: &str = "Postman API request failed";
const LIMIT: &str = "Postman API response is too large";
const KEY: &str = "Set POSTMAN_API_KEY for Postman Cloud";
const MIB: usize = 1024 * 1024;

#[derive(Default, Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
enum Region {
    #[default]
    Us,
    Eu,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Config {
    #[serde(default)]
    region: Region,
    collection: String,
    environment: Option<String>,
    globals: Option<String>,
    #[serde(default)]
    packages: BTreeMap<String, String>,
}

#[derive(Default)]
pub(super) struct Source {
    pub collection: Vec<u8>,
    pub environment: HashMap<String, String>,
    pub globals: HashMap<String, String>,
    pub packages: HashMap<String, String>,
}

fn id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

pub(super) fn vault(binding: &str) -> Result<(String, String)> {
    let invalid = "Expected a vault binding NAME=ENV_VARIABLE";
    let (name, var) = binding.split_once('=').ok_or(invalid)?;
    if name.is_empty()
        || name.len() > 128
        || name.chars().any(char::is_control)
        || var.is_empty()
        || !var.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        || var.eq_ignore_ascii_case("POSTMAN_API_KEY")
    {
        return Err(invalid);
    }
    let value = std::env::var(var).map_err(|_| "Missing vault binding")?;
    if value.len() > 16384 {
        return Err("Vault value is too large");
    }
    Ok((name.into(), value))
}

impl Region {
    fn base(&self) -> &'static str {
        match self {
            Self::Us => "https://api.postman.com",
            Self::Eu => "https://api.eu.postman.com",
        }
    }
}

struct Api<'a> {
    base: &'a str,
    key: HeaderValue,
    client: Client,
}

impl<'a> Api<'a> {
    fn new(base: &'a str, key: &str) -> Result<Self> {
        if key.is_empty() || key.len() > 1024 || !key.bytes().all(|b| b.is_ascii_graphic()) {
            return Err(KEY);
        }
        let mut key = HeaderValue::from_str(key).map_err(|_| KEY)?;
        key.set_sensitive(true);
        let client = Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .referer(false)
            .retry(reqwest::retry::never())
            .timeout(Duration::from_secs(20))
            .build()
            .map_err(|_| FAILED)?;
        Ok(Self { base, key, client })
    }

    async fn get(&self, path: String, max: usize) -> Result<Value> {
        let req = self
            .client
            .get(format!("{}/{path}", self.base))
            .header("X-API-Key", self.key.clone());
        Self::decode(req.send().await.map_err(|_| FAILED)?, max).await
    }

    async fn decode(mut res: reqwest::Response, max: usize) -> Result<Value> {
        match res.status().as_u16() {
            200 => {}
            401 | 403 => return Err("Postman rejected the API key or resource permission"),
            404 => return Err("Postman resource not found"),
            409 | 412 => return Err("Postman changed during sync. Review the new plan"),
            429 => return Err("Postman API rate limit reached"),
            _ => return Err(FAILED),
        }
        if res.content_length().is_some_and(|n| n > max as u64) {
            return Err(LIMIT);
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = res.chunk().await.map_err(|_| FAILED)? {
            if chunk.len() > max - bytes.len() {
                return Err(LIMIT);
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice::<Value>(&bytes).map_err(|_| FORMAT)
    }
}

#[path = "cloud_sync.rs"]
mod sync;
pub(super) use sync::{local, synchronize};

#[path = "catalog.rs"]
mod catalog;
pub(super) use catalog::list;

impl Config {
    pub fn parse(raw: &[u8]) -> Result<Self> {
        let c: Self = serde_json::from_slice(raw).map_err(|_| INVALID)?;
        if !id(&c.collection)
            || c.environment.as_deref().is_some_and(|s| !id(s))
            || c.globals.as_deref().is_some_and(|s| !id(s))
            || c.packages.len() > 16
            || c.packages.iter().any(|(name, key)| {
                !id(key)
                    || !name.starts_with('@')
                    || !name.contains('/')
                    || name.len() > 200
                    || name.chars().any(char::is_control)
            })
        {
            return Err(INVALID);
        }
        Ok(c)
    }
    pub async fn download(self, allow_scripts: bool) -> Result<Source> {
        let base = self.region.base();
        let key = std::env::var("POSTMAN_API_KEY").map_err(|_| KEY)?;
        self.load(base, &key, allow_scripts).await
    }
    async fn load(&self, base: &str, key: &str, allow_scripts: bool) -> Result<Source> {
        if !allow_scripts && !self.packages.is_empty() {
            return Err("Postman packages require --allow-scripts");
        }
        let api = Api::new(base, key)?;
        let res = api
            .get(format!("collections/{}", self.collection), 16 * MIB)
            .await?;
        let collection = &res["collection"];
        if !collection["item"].is_array() || !collection["info"].is_object() {
            return Err(FORMAT);
        }
        let mut source = Source {
            collection: serde_json::to_vec(collection).map_err(|_| FORMAT)?,
            ..Default::default()
        };
        if let Some(id) = &self.environment {
            let res = api.get(format!("environments/{id}"), MIB).await?;
            source.environment = variables(&res["environment"])?;
        }
        if let Some(id) = &self.globals {
            let res = api
                .get(format!("workspaces/{id}/global-variables"), MIB)
                .await?;
            source.globals = variables(&res)?;
        }
        let mut left = MIB;
        for (alias, id) in &self.packages {
            let res = api.get(format!("packages/{id}"), MIB).await?;
            let package = res.get("data").unwrap_or(&res);
            if package["id"] != *id {
                return Err(FORMAT);
            }
            let source_code = package["script"].as_str().ok_or(FORMAT)?;
            left = left.checked_sub(source_code.len()).ok_or(LIMIT)?;
            source
                .packages
                .insert(alias.clone(), source_code.to_string());
        }
        Ok(source)
    }
}

pub(super) fn variables(input: &Value) -> Result<HashMap<String, String>> {
    let mut vars = HashMap::new();
    for field in input["values"].as_array().ok_or(FORMAT)? {
        if field["enabled"] == false || field["disabled"] == true {
            continue;
        }
        let key = field["key"].as_str().ok_or(FORMAT)?;
        if key == "base_url" {
            continue;
        }
        if key.is_empty()
            || key.starts_with('$')
            || key.starts_with("row.")
            || key.starts_with("hook_")
            || key.chars().any(char::is_control)
        {
            return Err(FORMAT);
        }
        let value = match &field["value"] {
            Value::String(s) => s.clone(),
            Value::Null => continue,
            v if v.is_boolean() || v.is_number() => v.to_string(),
            _ => return Err(FORMAT),
        };
        if vars.insert(key.to_string(), value).is_some() {
            return Err(FORMAT);
        }
    }
    Ok(vars)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };
    #[test]
    fn ids_and_region_never_select_a_new_host() {
        for raw in [
            r#"{"collection":"../x"}"#,
            r#"{"collection":"x?download"}"#,
            r#"{"collection":"a","region":"other"}"#,
            r#"{"collection":"a","url":"https://other.invalid"}"#,
        ] {
            assert!(Config::parse(raw.as_bytes()).is_err());
        }
        assert!(vault("key=POSTMAN_API_KEY").is_err());
    }
    async fn serve(listener: TcpListener, rows: Vec<(&str, &str)>) {
        for (path, body) in rows {
            let (mut client, _) = listener.accept().await.unwrap();
            let mut input = Vec::new();
            while !input.ends_with(b"\r\n\r\n") {
                input.push(client.read_u8().await.unwrap());
                assert!(input.len() < 8192)
            }
            let input = String::from_utf8(input).unwrap();
            assert!(input.starts_with(&format!("GET /{path} HTTP/")));
            assert!(
                input
                    .to_ascii_lowercase()
                    .contains("\r\nx-api-key: fixture\r\n")
            );
            let reply = format!(
                "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            );
            client.write_all(reply.as_bytes()).await.unwrap();
        }
    }

    #[tokio::test]
    async fn reads_scopes_and_selected_package_without_exposing_the_key() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(serve(
            listener,
            vec![
                (
                    "collections/123-test",
                    r#"{"collection":{"info":{"name":"Shop"},"item":[]}}"#,
                ),
                (
                    "environments/e",
                    r#"{"environment":{"values":[{"key":"store","value":"east"},{"key":"skip","enabled":false,"value":"no"}]}}"#,
                ),
                (
                    "workspaces/w/global-variables",
                    r#"{"values":[{"key":"global","value":42}]}"#,
                ),
                ("packages/p", r#"{"id":"p","script":"exports.price=1"}"#),
            ],
        ));
        let cfg=Config::parse(br#"{"collection":"123-test","environment":"e","globals":"w","packages":{"@shop/util":"p"}}"#).unwrap();
        assert!(cfg.load(&base, "fixture", false).await.is_err());
        let input = cfg.load(&base, "fixture", true).await.unwrap();
        task.await.unwrap();
        assert_eq!(input.environment.len(), 1);
        assert_eq!(input.environment["store"], "east");
        assert_eq!(input.globals["global"], "42");
        assert_eq!(input.packages["@shop/util"], "exports.price=1");
        assert!(
            !String::from_utf8(input.collection)
                .unwrap()
                .contains("fixture")
        );
    }

    #[tokio::test]
    async fn refuses_redirects_even_on_the_same_server() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            let (mut client, _) = listener.accept().await.unwrap();
            let mut buf = [0; 1024];
            client.read(&mut buf).await.unwrap();
            client.write_all(b"HTTP/1.1 302 Found\r\nLocation: /wrong\r\nContent-Length: 0\r\nConnection: close\r\n\r\n").await.unwrap();
            assert!(
                tokio::time::timeout(Duration::from_millis(200), listener.accept())
                    .await
                    .is_err()
            );
        });
        let cfg = Config::parse(br#"{"collection":"x"}"#).unwrap();
        assert!(matches!(
            cfg.load(&base, "fixture", true).await,
            Err(FAILED)
        ));
        task.await.unwrap();
    }
}
