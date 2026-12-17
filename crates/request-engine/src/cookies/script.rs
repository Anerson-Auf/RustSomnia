use super::SessionCookies;
use cookie::time::{Duration, OffsetDateTime, format_description::well_known::Rfc3339};
use cookie_store::{Cookie, CookieExpiration};
use reqwest::Url;
use serde_json::{Value, json};

const LIMIT: &str = "Script cookie operation rejected";
type Result<T> = std::result::Result<T, &'static str>;

fn encode(c: &Cookie<'_>, host: &str) -> Value {
    let mut entry = json!({"key":c.name(),"name":c.name(),"value":c.value(),"domain":host,"path":c.path.as_ref(),
        "secure":c.secure().unwrap_or(false),"httpOnly":c.http_only().unwrap_or(false),"hostOnly":true});
    if let CookieExpiration::AtUtc(date) = c.expires
        && let Ok(expires) = date.format(&Rfc3339)
    {
        entry["expires"] = Value::String(expires);
    }
    entry
}

fn decode(data: &Value, url: &Url) -> Result<cookie::Cookie<'static>> {
    let field = |k: &str| data[k].as_str().ok_or(LIMIT);
    let name = field("key")?;
    let value = field("value")?;
    let path = field("path")?;
    let secure = data["secure"] == true;
    if Some(field("domain")?) != url.host_str()
        || name.is_empty()
        || name.len() + value.len() + path.len() > 4096
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_\x60|~".contains(&b))
        || value.bytes().any(|b| !b.is_ascii_graphic() || b == b';')
        || !path.starts_with('/')
        || path.contains(';')
        || path.chars().any(char::is_control)
        || secure && url.scheme() != "https"
        || name.starts_with("__Secure-") && !secure
        || name.starts_with("__Host-") && (!secure || path != "/")
    {
        return Err(LIMIT);
    }
    let mut c = cookie::Cookie::new(name.to_owned(), value.to_owned());
    c.set_path(path.to_owned());
    c.set_secure(secure);
    c.set_http_only(data["httpOnly"] == true);
    if let Some(age) = data["maxAge"].as_i64() {
        c.set_max_age(Duration::seconds(age.clamp(0, 400 * 86400)));
    } else if let Some(raw) = data["expires"].as_str().filter(|s| *s != "Infinity") {
        c.set_expires(OffsetDateTime::parse(raw, &Rfc3339).map_err(|_| LIMIT)?);
    }
    Ok(c)
}

impl SessionCookies {
    /// Serve one approved origin in a temporary Runner session only.
    pub fn script(&self, origin: &str, method: &str, args: &Value) -> Result<Value> {
        if self.1.get().is_some() {
            return Err(LIMIT);
        }
        let mut url = Url::parse(origin).map_err(|_| LIMIT)?;
        if !matches!(url.scheme(), "http" | "https") || url.origin().ascii_serialization() != origin
        {
            return Err(LIMIT);
        }
        let host = url.host_str().ok_or(LIMIT)?.to_owned();
        let mut jars = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let jar = jars.entry(origin.to_owned()).or_default();
        let arg = |i: usize| args[i].as_str().ok_or(LIMIT);
        if matches!(method, "putCookie" | "updateCookie") {
            let raw = decode(args.as_array().and_then(|a| a.last()).ok_or(LIMIT)?, &url)?;
            if jar.iter_any().count() >= 128
                && !jar.contains_any(&host, raw.path().unwrap_or("/"), raw.name())
            {
                return Err(LIMIT);
            }
            let _ = jar.insert_raw(&raw, &url).map_err(|_| LIMIT)?;
            return Ok(Value::Null);
        }
        if method == "snapshot" {
            let target = Url::parse(arg(0)?).map_err(|_| LIMIT)?;
            if target.origin() != url.origin() {
                return Err(LIMIT);
            }
            return Ok(Value::Array(
                jar.matches(&target)
                    .into_iter()
                    .map(|c| encode(c, &host))
                    .collect(),
            ));
        }
        if method == "getAllCookies" {
            return Ok(Value::Array(
                jar.iter_unexpired().map(|c| encode(c, &host)).collect(),
            ));
        }
        if arg(0)? != host {
            return Err(LIMIT);
        }
        match method {
            "findCookie" => Ok(jar
                .get(&host, arg(1)?, arg(2)?)
                .map(|c| encode(c, &host))
                .unwrap_or_default()),
            "findCookies" => {
                let path = arg(1)?;
                if !path.starts_with('/') {
                    return Err(LIMIT);
                }
                url.set_path(path);
                Ok(Value::Array(
                    jar.matches(&url)
                        .into_iter()
                        .map(|c| encode(c, &host))
                        .collect(),
                ))
            }
            "removeCookie" => {
                jar.remove(&host, arg(1)?, arg(2)?);
                Ok(Value::Null)
            }
            "removeCookies" => {
                let keys: Vec<_> = jar
                    .iter_unexpired()
                    .filter(|c| args[1].as_str().is_none_or(|p| p == c.path.as_ref()))
                    .map(|c| (c.path.as_ref().to_owned(), c.name().to_owned()))
                    .collect();
                for (path, name) in keys {
                    jar.remove(&host, &path, &name);
                }
                Ok(Value::Null)
            }
            _ => Err(LIMIT),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restrict_script_cookies_to_the_session_path_and_origin() {
        let store = SessionCookies::default();
        let origin = "https://a.test";
        let c = json!({"domain":"a.test","path":"/orders","key":"id","value":"1","secure":true});
        store.script(origin, "putCookie", &json!([c])).unwrap();
        let read = |path: &str| {
            store
                .script(origin, "findCookies", &json!(["a.test", path, true]))
                .unwrap()
        };
        assert_eq!(read("/orders/23")[0]["value"], "1");
        assert_eq!(read("/orders-two"), json!([]));
        assert!(
            store
                .script(origin, "findCookies", &json!(["b.test", "/"]))
                .is_err()
        );
        assert!(
            store
                .script("http://a.test", "putCookie", &json!([c]))
                .is_err()
        );
        assert!(
            store
                .script(origin, "snapshot", &json!(["https://a.test:81/orders"]))
                .is_err()
        );
        assert!(
            store
                .script(
                    origin,
                    "putCookie",
                    &json!([{"domain":"a.test","path":"/","key":"id","value":"x\r\nHost: test"}])
                )
                .is_err()
        );
        store.persist(None, |_| {});
        assert!(store.script(origin, "getAllCookies", &json!([])).is_err());
    }
}
