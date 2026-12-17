use super::{Value, actions::Actions, name_ok};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::workspace_view::runner) struct Range {
    pointer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    min: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    max: Option<f64>,
}

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub(in crate::workspace_view::runner) struct Rules {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    numbers: Vec<Range>,
    #[serde(skip_serializing_if = "Actions::empty")]
    pub(in crate::workspace_view::runner) actions: Actions,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub(in crate::workspace_view::runner) captures: BTreeMap<String, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    schema: Option<Value>,
    #[serde(skip)]
    compiled: OnceLock<Arc<jsonschema::Validator>>,
}
impl PartialEq for Rules {
    fn eq(&self, other: &Self) -> bool {
        self.actions == other.actions
            && self.numbers == other.numbers
            && self.captures == other.captures
            && self.schema == other.schema
    }
}

pub(super) fn pointer_ok(path: &str) -> bool {
    path.len() <= 4096
        && path.starts_with('/')
        && !path
            .match_indices('~')
            .any(|(i, _)| !matches!(path.as_bytes().get(i + 1), Some(b'0' | b'1')))
}
pub(super) fn scalar(v: &Value) -> Result<String, &'static str> {
    match v {
        Value::String(s) => Ok(s.clone()),
        Value::Number(_) | Value::Bool(_) => Ok(v.to_string()),
        _ => Err("Expected a JSON scalar"),
    }
}
pub(super) fn capture(v: String, status: u16) -> Result<String, &'static str> {
    if !(200..300).contains(&status)
        || v.is_empty()
        || v.len() > 4096
        || v.contains(['\n', '\r', '\0'])
    {
        return Err("Cannot pass this value");
    }
    Ok(v)
}
impl Rules {
    pub(in crate::workspace_view::runner) fn empty(&self) -> bool {
        self.no_json() && self.actions.empty()
    }
    pub(super) fn no_json(&self) -> bool {
        self.numbers.is_empty() && self.captures.is_empty() && self.schema.is_none()
    }
    pub(in crate::workspace_view::runner) fn portable(&self) -> bool {
        fn structural(s: &Value) -> bool {
            s.is_boolean()
                || s.as_object().is_some_and(|obj| {
                    obj.iter().all(|(k, v)| match k.as_str() {
                        "type" | "minimum" | "maximum" | "minItems" | "maxItems" | "minLength"
                        | "maxLength" | "required" => true,
                        "properties" => v.as_object().is_some_and(|p| p.values().all(structural)),
                        "items" | "additionalProperties" => structural(v),
                        _ => false,
                    })
                })
        }
        self.schema.as_ref().is_none_or(structural)
    }
    pub(super) fn validate(&self) -> Result<(), &'static str> {
        if self.captures.len() > 16
            || self.numbers.len() > 32
            || serde_json::to_vec(self).map_or(true, |v| v.len() > 64 * 1024)
        {
            return Err("Too many JSON rules or schema too large");
        }
        for (k, v) in &self.captures {
            if !pointer_ok(v) || !name_ok(k) {
                return Err("Invalid output name or JSON pointer");
            }
        }
        for r in &self.numbers {
            if !pointer_ok(&r.pointer)
                || (r.min.is_none() && r.max.is_none())
                || r.min.zip(r.max).is_some_and(|(lo, hi)| lo > hi)
                || r.min
                    .into_iter()
                    .chain(r.max)
                    .any(|n| !n.is_finite() || n.abs() > 9007199254740991.0)
            {
                return Err("Invalid numeric range");
            }
        }
        if let Some(schema) = &self.schema
            && self.compiled.get().is_none()
        {
            let validator =
                crate::contracts::compile(schema).map_err(|_| "Invalid or external JSON Schema")?;
            let _ = self.compiled.set(Arc::new(validator));
        }
        Ok(())
    }
    pub(super) fn evaluate(
        &self,
        json: &Value,
        status: u16,
    ) -> Result<Vec<(String, String)>, &'static str> {
        if self.schema.is_some() {
            let validator = self.compiled.get().ok_or("JSON Schema not prepared")?;
            if !validator.is_valid(json) {
                return Err("JSON Schema mismatch");
            }
        }
        for r in &self.numbers {
            let value = json
                .pointer(&r.pointer)
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite() && n.abs() <= 9007199254740991.0)
                .ok_or("Expected a JSON number in range")?;
            if r.min.is_some_and(|min| value < min) || r.max.is_some_and(|max| value > max) {
                return Err("JSON number outside range");
            }
        }
        self.captures
            .iter()
            .map(|(key, path)| {
                let v = json.pointer(path).ok_or("JSON field missing")?;
                Ok((key.clone(), capture(scalar(v)?, status)?))
            })
            .collect()
    }
}
