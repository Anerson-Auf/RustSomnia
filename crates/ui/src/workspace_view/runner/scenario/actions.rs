use super::super::*;
use super::{name_ok, rules::capture};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Before {
    Uuid,
    UnixSeconds,
}
#[derive(Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum After {
    RequestId,
    ETag,
    Status,
}

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::workspace_view::runner) struct Actions {
    before: BTreeMap<String, Before>,
    after: BTreeMap<String, After>,
}
impl Actions {
    pub(in crate::workspace_view::runner) fn empty(&self) -> bool {
        self.before.is_empty() && self.after.is_empty()
    }
    pub(super) fn validate(&self) -> Result<(), &'static str> {
        if self.before.len() + self.after.len() > 12
            || self
                .before
                .keys()
                .chain(self.after.keys())
                .any(|s| !name_ok(s) || !s.starts_with("hook_") || s.len() <= 5)
            || self.before.keys().any(|k| self.after.contains_key(k))
        {
            return Err("Use up to 12 unique hook_ names");
        }
        Ok(())
    }
    pub(super) fn outputs(&self) -> impl Iterator<Item = &str> {
        self.after.keys().map(String::as_str)
    }
    pub(in crate::workspace_view::runner) fn prepare(&self, env: &mut Environment) {
        for (name, op) in &self.before {
            let value = match op {
                Before::Uuid => Uuid::new_v4().to_string(),
                Before::UnixSeconds => time::OffsetDateTime::now_utc().unix_timestamp().to_string(),
            };
            env.variables.insert(
                name.clone(),
                EnvironmentValue {
                    value,
                    enabled: true,
                    secret: true,
                },
            );
        }
    }
    pub(in crate::workspace_view::runner) fn before(&self) -> bool {
        !self.before.is_empty()
    }

    pub(super) fn collect(
        &self,
        r: &ExecutionResponse,
    ) -> Result<Vec<(String, String)>, &'static str> {
        self.after
            .iter()
            .map(|(key, action)| {
                let header = |name: &str| {
                    r.headers
                        .iter()
                        .find(|h| h.name.eq_ignore_ascii_case(name))
                        .map(|h| h.value.clone())
                        .ok_or("Action response header missing")
                };
                let value = match action {
                    After::Status => r.status.to_string(),
                    After::RequestId => header("x-request-id")?,
                    After::ETag => header("etag")?,
                };
                if value.contains("{{") {
                    return Err("Invalid action output");
                }
                Ok((key.clone(), capture(value, r.status)?))
            })
            .collect()
    }
}

pub(in crate::workspace_view::runner) fn destination(r: &Request) -> Result<(), &'static str> {
    let uses_hook = |s: &str| {
        s.split("{{")
            .skip(1)
            .any(|s| s.trim_start().starts_with("hook_"))
    };
    let authority = r.url.split_once("://").map_or(r.url.as_str(), |(_, s)| s);
    if r.url
        .split_once("://")
        .is_some_and(|(scheme, _)| uses_hook(scheme))
        || uses_hook(authority.split(['/', '?', '#']).next().unwrap_or_default())
        || r.headers.entries.iter().any(|h| {
            h.enabled
                && (uses_hook(&h.name)
                    || (h.name.eq_ignore_ascii_case("host") && uses_hook(&h.value)))
        })
        || matches!(&r.auth,Some(Auth::ApiKey{location:ApiKeyLocation::Header,key,value}) if uses_hook(key) || key.eq_ignore_ascii_case("host") && uses_hook(value))
    {
        return Err("Keep action variables out of the server address and header names");
    }
    Ok(())
}

#[test]
fn action_types_and_destinations_are_bounded() {
    let actions: Actions = serde_json::from_str(r#"{"after":{"hook_cache":"e_tag"}}"#).unwrap();
    actions.validate().unwrap();
    assert!(serde_json::from_str::<Actions>(r#"{"before":{"hook_token":"exec"}}"#).is_err());
    let mut r = transfer::blank();
    for url in ["https://{{hook_trace}}/x", "{{hook_trace}}://local/"] {
        r.url = url.to_owned();
        assert!(destination(&r).is_err())
    }
    r.url = "https://local/{{hook_key}}".into();
    assert!(destination(&r).is_ok())
}
