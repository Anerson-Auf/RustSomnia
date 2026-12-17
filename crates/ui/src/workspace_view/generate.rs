use super::*;

pub(super) const LANGUAGES: [&str; 6] = ["Rust", "Python", "JavaScript", "C#", "Go", "PowerShell"];

fn powershell(method: &str, url: &str, names: &[&str], payload: bool) -> String {
    use std::fmt::Write;

    // PowerShell treats typographic apostrophes as string delimiters too.
    let mut uri = String::with_capacity(url.len());
    for c in url.chars() {
        if matches!(c, '\'' | '\u{2018}'..='\u{201b}') {
            uri.push(c);
        }
        uri.push(c);
    }
    let mut code = format!(
        "$request = @{{\n    Method = '{method}'\n    Uri = '{uri}'\n    MaximumRedirection = 0\n"
    );
    if !names.is_empty() {
        code.push_str("    Headers = @{\n");
        let mut seen = HashSet::new();
        for name in names {
            if seen.insert(name.to_ascii_lowercase()) {
                writeln!(code, "        '{name}' = 'REPLACE_ME'").unwrap();
            }
        }
        code.push_str("    }\n");
    }
    if payload && !matches!(method, "GET" | "HEAD") {
        code.push_str("    Body = 'REPLACE_ME'\n");
    }
    code.push_str("}\nInvoke-RestMethod @request");
    code
}

pub(super) fn template(r: &Request, lang: &str) -> Result<String, String> {
    if r.method.is_stream() {
        return Err("Select an HTTP method first".into());
    }
    let m = method(&r.method);
    let mut url = r.url.split(['?', '#']).next().unwrap_or("").to_string();
    if let Some((scheme, rest)) = url.split_once("://")
        && let Some((_, tail)) = rest.rsplit_once('@')
    {
        url = format!("{scheme}://{tail}")
    }
    if url.is_empty() || url.chars().any(char::is_control) {
        return Err("Check URL before exporting".into());
    }
    let keys: Vec<_> = r
        .query
        .iter()
        .filter(|q| q.enabled)
        .map(|q| q.name.clone())
        .chain(r.url.split_once('?').into_iter().flat_map(|(_, q)| {
            url::form_urlencoded::parse(q.split('#').next().unwrap_or("").as_bytes())
                .map(|(k, _)| k.into_owned())
        }))
        .collect();
    if !keys.is_empty() {
        url.push('?');
        url.push_str(
            &url::form_urlencoded::Serializer::new(String::new())
                .extend_pairs(keys.iter().map(|k| (k, "REPLACE_ME")))
                .finish(),
        )
    }
    let mut names: Vec<_> = r
        .headers
        .entries
        .iter()
        .filter(|h| h.enabled)
        .map(|h| h.name.as_str())
        .collect();
    if let Some(auth) = &r.auth {
        match auth {
            Auth::ApiKey {
                key,
                location: ApiKeyLocation::Header,
                ..
            } => names.push(key),
            Auth::ApiKey {
                location: ApiKeyLocation::Query,
                ..
            } => {
                return Err(
                    "Add a query template instead of a private API key before export".into(),
                );
            }
            _ => names.push("Authorization"),
        }
    }
    if names.iter().any(|name| {
        name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
    }) {
        return Err("Use literal HTTP header names for export".into());
    }
    let payload = r.body.is_some();
    if lang == "PowerShell" {
        return Ok(powershell(m, &url, &names, payload));
    }
    let u = serde_json::to_string(&url).unwrap();
    let join = |f: fn(&str) -> String| names.iter().map(|n| f(n)).collect::<Vec<_>>().join("");
    let headers = join(|n| format!("\"{n}\": \"REPLACE_ME\", "));
    Ok(match lang {
        "Rust" => format!(
            "let response = reqwest::Client::new()\n    .request(reqwest::Method::{m}, {u}){}{}\n    .send().await?;",
            join(|n| format!("\n    .header(\"{n}\", \"REPLACE_ME\")")),
            if payload {
                "\n    .body(\"REPLACE_ME\")"
            } else {
                ""
            }
        ),
        "Python" => format!(
            "import requests\nresponse = requests.request(\"{m}\", {u}, headers={{{headers}}}{}, timeout=30)\nprint(response.status_code)",
            if payload { ", data=\"REPLACE_ME\"" } else { "" }
        ),
        "JavaScript" => format!(
            "const response = await fetch({u}, {{method: \"{m}\", headers: {{{headers}}}{}}});\nconsole.log(response.status);",
            if payload && !matches!(m, "HEAD" | "GET") {
                ", body: \"REPLACE_ME\""
            } else {
                ""
            }
        ),
        "Go" => format!(
            "req, err := http.NewRequest(\"{m}\", {u}, {})\nif err != nil {{ panic(err) }}\n{}res, err := http.DefaultClient.Do(req)\nif err != nil {{ panic(err) }}\ndefer res.Body.Close()",
            if payload {
                "strings.NewReader(\"REPLACE_ME\")"
            } else {
                "nil"
            },
            join(|n| format!("req.Header.Add(\"{n}\", \"REPLACE_ME\")\n"))
        ),
        "C#" => format!(
            "using var client = new HttpClient();\nusing var req = new HttpRequestMessage(new HttpMethod(\"{m}\"), {u});\n{}{}using var res = await client.SendAsync(req);",
            if payload {
                "req.Content = new StringContent(\"REPLACE_ME\");\n"
            } else {
                ""
            },
            join(|n| format!("req.Headers.TryAddWithoutValidation(\"{n}\", \"REPLACE_ME\");\n"))
        ),
        _ => return Err("Unknown language".into()),
    })
}
#[cfg(test)]
mod tests {
    #[test]
    fn powershell_keeps_the_url_literal_and_header_keys_unique() {
        let mut r = super::transfer::parse_curl(
            "curl https://example.test -H 'X-Id: first' -H 'x-id: second'",
        )
        .unwrap();
        r.url = "https://example.test/O'Brien’s/$id?key=value".into();
        let code = super::template(&r, "PowerShell").unwrap();
        assert!(code.contains("Uri = 'https://example.test/O''Brien’’s/$id?key=REPLACE_ME'"));
        assert_eq!(code.to_lowercase().matches("'x-id'").count(), 1);
        assert!(code.contains("MaximumRedirection = 0"));
        assert!(!code.contains("Body ="));
        assert!(code.ends_with("Invoke-RestMethod @request"));
    }

    #[test]
    fn powershell_uses_placeholders_for_auth_and_body() {
        let mut r =
            super::transfer::parse_curl("curl https://example.test/orders --json private-payload")
                .unwrap();
        r.auth = Some(super::Auth::Bearer {
            token: "private-token".into(),
        });
        let code = super::template(&r, "PowerShell").unwrap();
        assert!(code.contains("'Authorization' = 'REPLACE_ME'"));
        assert!(code.contains("Body = 'REPLACE_ME'"));
        assert!(!code.contains("private-"));
    }

    #[test]
    fn no_values_in_templates() {
        let r=super::transfer::parse_curl("curl 'https://user:secret@example.test/users?key=secret' -H 'Authorization: secret' -d secret").unwrap();
        for lang in super::LANGUAGES {
            let code = super::template(&r, lang).unwrap();
            assert!(!code.contains("secret"));
            assert!(code.contains("key=REPLACE_ME"));
            assert!(code.contains("POST"))
        }
    }
}
