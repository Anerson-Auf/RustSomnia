use super::{Api, FORMAT, KEY, MIB, Region, Result, id};
use serde_json::{Value, json};

const USAGE: &str = "Use --postman-list workspaces|collections|environments|packages|mocks|monitors [--region us|eu] [--workspace ID] [--cursor VALUE | --offset N]";

struct Page {
    region: Region,
    kind: String,
    path: String,
}

impl Page {
    fn parse(mut args: impl Iterator<Item = String>) -> Result<Self> {
        let kind = args.next().ok_or(USAGE)?;
        let workspace_filter = matches!(
            kind.as_str(),
            "collections" | "environments" | "mocks" | "monitors"
        );
        let cursors = matches!(kind.as_str(), "workspaces" | "packages" | "monitors");
        if !workspace_filter && !cursors {
            return Err(USAGE);
        }
        let mut region = None;
        let mut workspace = None;
        let mut cursor = None;
        let mut offset = None;
        while let Some(flag) = args.next() {
            let value = args.next().ok_or(USAGE)?;
            match flag.as_str() {
                "--region" if region.is_none() => {
                    region = Some(match value.as_str() {
                        "eu" => Region::Eu,
                        "us" => Region::Us,
                        _ => return Err(USAGE),
                    })
                }
                "--workspace" if workspace_filter && workspace.is_none() && id(&value) => {
                    workspace = Some(value)
                }
                "--cursor"
                    if cursors
                        && cursor.is_none()
                        && !value.is_empty()
                        && value.len() <= 4096
                        && value.bytes().all(|b| b.is_ascii_graphic()) =>
                {
                    cursor = Some(value)
                }
                "--offset" if kind == "collections" && offset.is_none() => {
                    offset = Some(value.parse::<u32>().map_err(|_| USAGE)?)
                }
                _ => return Err(USAGE),
            }
        }
        let region = region.unwrap_or_default();
        let mut url = reqwest::Url::parse(region.base()).map_err(|_| USAGE)?;
        if let Some(id) = workspace {
            url.query_pairs_mut().append_pair("workspace", &id);
        }
        if cursors || kind == "collections" {
            url.query_pairs_mut().append_pair("limit", "25");
        }
        if let Some(value) = cursor {
            url.query_pairs_mut().append_pair("cursor", &value);
        }
        if let Some(n) = offset {
            url.query_pairs_mut().append_pair("offset", &n.to_string());
        }
        let path = match url.query() {
            Some(q) => format!("{kind}?{q}"),
            None => kind.clone(),
        };
        Ok(Self { region, kind, path })
    }

    async fn read(self, api: &Api<'_>) -> Result<Value> {
        let data = api.get(self.path, 4 * MIB).await?;
        project(&self.kind, &data)
    }
}

// Catalog responses may also include owners, arbitrary descriptions and service details.
// Return only the identifiers and display fields needed to choose a resource.
fn project(kind: &str, data: &Value) -> Result<Value> {
    let list = if kind == "packages" { "data" } else { kind };
    let rows = data[list].as_array().ok_or(FORMAT)?;
    let mut items = Vec::new();
    for row in rows {
        let key = row["id"].as_str().filter(|v| id(v)).ok_or(FORMAT)?;
        let name = row["name"].as_str().ok_or(FORMAT)?;
        let mut item = json!({"id":key,"name":name});
        if let Some(uid) = row["uid"].as_str().filter(|v| id(v)) {
            item["uid"] = uid.into();
        }
        for field in ["active", "isPublic"] {
            if let Some(value) = row[field].as_bool() {
                item[field] = value.into();
            }
        }
        items.push(item);
    }
    let mut page = json!({"resource":kind,"items":items});
    if let Some(next) = data["meta"]["nextCursor"]
        .as_str()
        .filter(|s| !s.is_empty())
    {
        page["nextCursor"] = next.into();
    }
    if kind == "collections"
        && let Some(n) = data["meta"]["total"].as_u64()
    {
        let offset = data["meta"]["offset"].as_u64().ok_or(FORMAT)?;
        let next = offset.checked_add(rows.len() as u64).ok_or(FORMAT)?;
        if next < n && next > offset {
            page["nextOffset"] = next.into();
        }
    }
    Ok(page)
}

pub(crate) async fn list(args: impl Iterator<Item = String>) -> Result<bool> {
    let page = Page::parse(args)?;
    let key = std::env::var("POSTMAN_API_KEY").map_err(|_| KEY)?;
    let api = Api::new(page.region.base(), &key)?;
    let output = page.read(&api).await?;
    println!("{output}");
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn page(args: &str) -> Result<Page> {
        Page::parse(args.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn only_queries_fixed_resources_and_escapes_cursors() {
        for args in [
            "../secrets",
            "https://example.org",
            "packages --workspace x",
            "collections --cursor x",
            "workspaces --offset 10",
            "mocks --workspace a/b",
            "monitors --region eu --region us",
        ] {
            assert!(page(args).is_err());
        }
        let p = page("monitors --region eu --workspace w1 --cursor a+/=&b").unwrap();
        assert_eq!(p.region.base(), "https://api.eu.postman.com");
        assert_eq!(
            p.path,
            "monitors?workspace=w1&limit=25&cursor=a%2B%2F%3D%26b"
        );
        assert_eq!(
            page("collections --offset 25").unwrap().path,
            "collections?limit=25&offset=25"
        );
    }

    #[tokio::test]
    async fn lists_one_page_and_omits_environment_contents() {
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(async move {
            let (mut client, _) = listener.accept().await.unwrap();
            let mut input = Vec::new();
            while !input.ends_with(b"\r\n\r\n") {
                input.push(client.read_u8().await.unwrap());
                assert!(input.len() < 8192);
            }
            let request = String::from_utf8(input).unwrap().to_ascii_lowercase();
            assert!(request.starts_with("get /environments?workspace=demo http/"));
            assert!(request.contains("x-api-key: fixture\r\n"));
            let body = r#"{"environments":[{"id":"e","uid":"1-e","name":"Dev","values":[{"key":"password","value":"sample"}]}]}"#;
            client
                .write_all(
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
        });
        let api = Api::new(&base, "fixture").unwrap();
        let value = page("environments --workspace demo")
            .unwrap()
            .read(&api)
            .await
            .unwrap();
        task.await.unwrap();
        assert_eq!(
            value,
            json!({"resource":"environments","items":[{"id":"e","uid":"1-e","name":"Dev"}]})
        );
    }

    #[test]
    fn handles_catalog_envelopes_and_pagination() {
        let entry = json!({"id":"p","name":"Tools","script":"private"});
        let page = project(
            "packages",
            &json!({"data":[entry],"meta":{"nextCursor":"abc"}}),
        )
        .unwrap();
        assert_eq!(page["nextCursor"], "abc");
        assert!(page["items"][0].get("script").is_none());
        let page = project(
            "collections",
            &json!({"collections":[entry],"meta":{"offset":5,"total":10}}),
        )
        .unwrap();
        assert_eq!(page["nextOffset"], 6);
        for kind in ["workspaces", "monitors", "mocks"] {
            assert_eq!(
                project(kind, &json!({(kind):[entry]})).unwrap()["items"][0]["id"],
                "p"
            );
        }
    }
}
