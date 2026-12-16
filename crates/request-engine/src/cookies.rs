use cookie_store::CookieStore;
use reqwest::{Url, cookie::CookieStore as Provider, header::HeaderValue};
use std::{collections::BTreeMap, sync::Mutex};

/// Keep unrelated local APIs (including different ports) in separate jars.
#[derive(Default)]
pub struct SessionCookies(Mutex<BTreeMap<String, CookieStore>>);

impl SessionCookies {
    pub fn entries(&self) -> Vec<(String, Vec<String>)> {
        let mut jars = self.0.lock().unwrap_or_else(|e| e.into_inner());
        jars.retain(|_, jar| jar.iter_unexpired().next().is_some());
        jars.iter()
            .map(|(origin, jar)| {
                let mut names: Vec<_> = jar.iter_unexpired().map(|c| c.name().to_owned()).collect();
                names.sort();
                (origin.clone(), names)
            })
            .collect()
    }

    pub fn forget(&self, origin: &str, name: Option<&str>) {
        let mut jars = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let Some(name) = name else {
            jars.remove(origin);
            return;
        };
        if let Some(jar) = jars.get_mut(origin) {
            let keys: Vec<_> = jar
                .iter_any()
                .filter(|c| c.name() == name)
                .filter_map(|c| {
                    Some((c.domain.as_cow()?.into_owned(), c.path.as_ref().to_string()))
                })
                .collect();
            for (domain, path) in keys {
                jar.remove(&domain, &path, name);
            }
        }
    }
}

impl Provider for SessionCookies {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        let mut jars = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let origin = url.origin().ascii_serialization();
        let cookies = headers.filter_map(|h| {
            if h.as_bytes().len() > 4096 {
                return None;
            }
            let c = cookie::Cookie::parse(h.to_str().ok()?).ok()?;
            let secure = c.secure() == Some(true);
            if (secure && url.scheme() != "https")
                || (c.name().starts_with("__Secure-") && !secure)
                || (c.name().starts_with("__Host-")
                    && (!secure || c.domain().is_some() || c.path() != Some("/")))
            {
                return None;
            }
            cookie_store::Cookie::try_from_raw_cookie(&c, url)
                .ok()
                .map(|c| c.into_owned())
        });
        for cookie in cookies {
            let jar = jars.entry(origin.clone()).or_default();
            if jar.iter_any().count() < 256
                || cookie.domain.as_cow().is_some_and(|domain| {
                    jar.contains_any(&domain, cookie.path.as_ref(), cookie.name())
                })
            {
                let _ = jar.insert(cookie, url);
            }
        }
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        let jars = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let jar = jars.get(&url.origin().ascii_serialization())?;
        let pairs = jar
            .get_request_values(url)
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>();
        if pairs.is_empty() {
            return None;
        }
        let mut header = HeaderValue::from_str(&pairs.join("; ")).ok()?;
        header.set_sensitive(true);
        Some(header)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_sessions_and_respects_path_and_expiration() {
        let store = SessionCookies::default();
        let url = Url::parse("https://localhost:9000/api/test").unwrap();
        let set = |s| store.set_cookies(&mut std::iter::once(&HeaderValue::from_static(s)), &url);
        set("sid=test; Secure; HttpOnly; Path=/api");
        assert_eq!(store.cookies(&url).unwrap(), "sid=test");
        assert!(store.cookies(&url.join("/other").unwrap()).is_none());
        assert!(
            store
                .cookies(&Url::parse("https://localhost:9001/api/test").unwrap())
                .is_none()
        );
        assert!(SessionCookies::default().cookies(&url).is_none());
        set("sid=; Secure; Path=/api; Max-Age=0");
        assert!(store.cookies(&url).is_none());
        set("sid=again; Path=/");
        set("lang=en; Path=/");
        store.forget("https://localhost:9000", Some("sid"));
        assert_eq!(store.cookies(&url).unwrap(), "lang=en");
    }
}
