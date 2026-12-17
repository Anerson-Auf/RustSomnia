use insomnia_domain::Collection;
use serde_json::Value;
use std::collections::HashMap;
mod structure;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Overlap {
    pub id: String,
    pub field: &'static str,
    context: String,
    pub(super) deleted_on_remote: Option<bool>,
}

fn conflict(id: &str, field: &'static str) -> Overlap {
    Overlap {
        id: id.to_owned(),
        field,
        context: String::new(),
        deleted_on_remote: None,
    }
}
fn short(id: &str) -> &str {
    id.get(..8).unwrap_or(id)
}
fn pick<'a, T: PartialEq>(base: &T, local: &'a T, remote: &'a T) -> Option<&'a T> {
    if local == remote || remote == base {
        Some(local)
    } else if local == base {
        Some(remote)
    } else {
        None
    }
}

pub(super) type Decisions = HashMap<Overlap, bool>;

impl Overlap {
    pub fn can_select(&self) -> bool {
        self.field != "format"
    }
    pub fn structural(&self) -> bool {
        !self.context.is_empty()
    }
    pub fn description(&self) -> String {
        let mut summary = format!("{} {}", short(&self.id), self.field);
        if self.structural() {
            summary.push_str("  ");
            summary.push_str(&self.context);
        }
        summary
    }
    fn deletion_on(mut self, remote: bool) -> Self {
        if self.field == "delete/edit" {
            self.deleted_on_remote = Some(remote);
        }
        self
    }
    fn decide(mut self, decisions: &Decisions, context: String) -> Result<bool, Self> {
        self.context = context;
        decisions.get(&self).copied().ok_or(self)
    }
}

fn merge_item(
    id: &str,
    base: &Value,
    local: &Value,
    remote: &Value,
    decisions: &Decisions,
    move_with_data: Option<bool>,
) -> Result<Value, Overlap> {
    let choose = |field: &'static str, key: &str| -> Result<Value, Overlap> {
        if let Some(value) = pick(&base[key], &local[key], &remote[key]) {
            return Ok(value.clone());
        }
        let overlap = conflict(id, field);
        match decisions.get(&overlap) {
            Some(true) => Ok(remote[key].clone()),
            Some(false) => Ok(local[key].clone()),
            None => Err(overlap),
        }
    };
    let mut result = serde_json::json!({"id":id});
    if base.get("requests").is_some() {
        result["name"] = choose("folder name", "name")?;
    } else {
        if let Some(side) = move_with_data {
            let mut selected = if side { remote.clone() } else { local.clone() };
            selected["name"] = choose("name", "name")?;
            return Ok(selected);
        }
        // Never combine a changed destination with payloads or credentials from the other side.
        if local["url"] != remote["url"] {
            let sensitive = ["method", "auth", "headers", "query", "body"];
            if sensitive.iter().any(|k| {
                local[*k] != remote[*k]
                    && ((local["url"] != base["url"] && remote[*k] != base[*k])
                        || (remote["url"] != base["url"] && local[*k] != base[*k]))
            }) {
                let overlap = conflict(id, "destination");
                let Some(use_remote) = decisions.get(&overlap) else {
                    return Err(overlap);
                };
                let mut selected = if *use_remote {
                    remote.clone()
                } else {
                    local.clone()
                };
                selected["name"] = choose("name", "name")?;
                return Ok(selected);
            }
        }
        for field in ["name", "method", "url", "headers", "query", "auth", "body"] {
            result[field] = choose(field, field)?;
        }
    }
    Ok(result)
}

pub(super) fn combine(
    decisions: &Decisions,
    base: &[Collection],
    local: &[Collection],
    remote: &[Collection],
) -> Result<Vec<Collection>, Overlap> {
    let view =
        |tree: &[Collection]| serde_json::to_value(tree).map_err(|_| conflict("root", "format"));
    let (b, l, r) = (view(base)?, view(local)?, view(remote)?);
    let merged = structure::merge(
        decisions,
        b.as_array().unwrap(),
        l.as_array().unwrap(),
        r.as_array().unwrap(),
    )?;
    serde_json::from_value(Value::Array(merged)).map_err(|_| conflict("root", "format"))
}
