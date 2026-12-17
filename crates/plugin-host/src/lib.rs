//! Build checks once per run and reuse them across workers and retries.
pub use insomnia_plugin_api::{ResponseCheck, ResponseMeta};
use std::ops::RangeInclusive;
use std::sync::Arc;
mod wasm;
pub use wasm::{Access, MAX_MODULE_BYTES, WasmCheck};

struct Entry {
    name: Option<Arc<str>>,
    check: Box<dyn ResponseCheck>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Failure {
    pub name: Option<Arc<str>>,
    pub reason: &'static str,
}

#[derive(Default)]
pub struct Checks(Vec<Entry>);

impl Checks {
    pub fn http(status: &str, media_type: &str) -> Result<Self, &'static str> {
        let range = status_range(status.trim()).ok_or("Use a status like 201, 2xx or 200-399")?;
        let mut checks = Self::default();
        checks.add(Status(range));
        let media_type = media_type.trim();
        if !media_type.is_empty() {
            if !valid_type(media_type) {
                return Err("Use a media type like application/json");
            }
            checks.add(MediaType(media_type.to_owned()));
        }
        Ok(checks)
    }

    pub fn add(&mut self, check: impl ResponseCheck + 'static) {
        self.0.push(Entry {
            name: None,
            check: Box::new(check),
        });
    }

    pub fn add_plugin(&mut self, name: &str, check: WasmCheck) {
        self.0.push(Entry {
            name: Some(name.into()),
            check: Box::new(check),
        });
    }

    pub fn failure(&self, status: u16, content_type: Option<&str>) -> Option<&'static str> {
        self.evaluate(status, content_type)
            .map(|failure| failure.reason)
    }

    pub fn evaluate(&self, status: u16, content_type: Option<&str>) -> Option<Failure> {
        let media_type = content_type
            .map(|s| s.split(';').next().unwrap_or_default().trim())
            .filter(|s| valid_type(s));
        let response = ResponseMeta { status, media_type };
        self.0.iter().find_map(|entry| {
            entry.check.failure(response).map(|reason| Failure {
                name: entry.name.clone(),
                reason,
            })
        })
    }
}

struct Status(RangeInclusive<u16>);
impl ResponseCheck for Status {
    fn failure(&self, response: ResponseMeta<'_>) -> Option<&'static str> {
        (!self.0.contains(&response.status)).then_some("Unexpected status")
    }
}

struct MediaType(String);
impl ResponseCheck for MediaType {
    fn failure(&self, response: ResponseMeta<'_>) -> Option<&'static str> {
        match response.media_type {
            Some(t) if t.eq_ignore_ascii_case(&self.0) => None,
            _ => Some("Unexpected Content-Type"),
        }
    }
}

fn status_range(input: &str) -> Option<RangeInclusive<u16>> {
    fn code(s: &str) -> Option<u16> {
        let s = s.trim();
        (s.len() == 3).then_some(())?;
        s.parse().ok().filter(|n| (100..=599).contains(n))
    }
    if let [digit @ b'1'..=b'5', b'x' | b'X', b'x' | b'X'] = input.as_bytes() {
        let first = u16::from(digit - b'0') * 100;
        return Some(first..=first + 99);
    }
    let (a, b) = input.split_once('-').unwrap_or((input, input));
    let range = code(a)?..=code(b)?;
    (!range.is_empty()).then_some(range)
}

fn valid_type(value: &str) -> bool {
    fn name(s: &str) -> bool {
        (1..=127).contains(&s.len())
            && s.as_bytes()[0].is_ascii_alphanumeric()
            && s.bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"!#$&^_.+-".contains(&c))
    }
    value
        .split_once('/')
        .is_some_and(|(a, b)| name(a) && name(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_family_and_inclusive_range() {
        for (input, a, b) in [
            ("404", 404, 404),
            ("2xx", 200, 299),
            ("200 - 399", 200, 399),
        ] {
            let checks = Checks::http(input, "").unwrap();
            for s in 100..=599 {
                assert_eq!(checks.failure(s, None).is_none(), (a..=b).contains(&s));
            }
        }
        for invalid in [
            "",
            "099",
            "6xx",
            "600",
            "2",
            "200-100",
            "301-",
            "200-300-401",
            "2x0",
        ] {
            assert!(Checks::http(invalid, "").is_err());
        }
    }

    #[test]
    fn media_type_ignores_parameters_and_case() {
        let checks = Checks::http("2XX", "application/problem+json").unwrap();
        assert_eq!(
            checks.failure(201, Some("Application/Problem+JSON ; charset=utf-8")),
            None
        );
        for value in [
            None,
            Some("text/plain"),
            Some("application/problem+json-extra"),
        ] {
            assert_eq!(checks.failure(201, value), Some("Unexpected Content-Type"));
        }
        for invalid in [
            "json",
            "text/",
            "text/*",
            "a/b/c",
            "text/html; charset=utf-8",
            "a/b c",
        ] {
            assert!(Checks::http("200", invalid).is_err());
        }
    }

    #[test]
    fn custom_check_receives_only_normalized_metadata() {
        struct NoPlainText;
        impl ResponseCheck for NoPlainText {
            fn failure(&self, response: ResponseMeta<'_>) -> Option<&'static str> {
                (response.media_type == Some("text/plain")).then_some("Plain text")
            }
        }
        let mut checks = Checks::http("2xx", "").unwrap();
        checks.add(NoPlainText);
        let header = Some("text/plain; charset=utf-8");
        assert_eq!(checks.failure(200, header), Some("Plain text"));
        assert_eq!(checks.failure(500, header), Some("Unexpected status"));
    }
}
