use insomnia_domain::Collection;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Overlap {
    pub id: String,
    pub field: &'static str,
}

fn conflict(id: &str, field: &'static str) -> Overlap {
    Overlap {
        id: id.to_owned(),
        field,
    }
}

fn index(list: &[Value]) -> HashMap<&str, &Value> {
    list.iter()
        .map(|v| (v["id"].as_str().unwrap(), v))
        .collect()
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

fn ids(list: &[Value]) -> Vec<&str> {
    list.iter().map(|v| v["id"].as_str().unwrap()).collect()
}

fn sequence<'a>(
    parent: &str,
    base: &[&str],
    local: &[&'a str],
    remote: &[&'a str],
) -> Result<Vec<&'a str>, Overlap> {
    if local == remote || remote == base {
        return Ok(local.to_vec());
    }
    if local == base {
        return Ok(remote.to_vec());
    }
    if local.starts_with(base) && remote.starts_with(base) {
        let mut ids = local.to_vec();
        let seen: HashSet<_> = local.iter().copied().collect();
        ids.extend(
            remote[base.len()..]
                .iter()
                .copied()
                .filter(|id| !seen.contains(id)),
        );
        return Ok(ids);
    }
    Err(conflict(parent, "order"))
}

pub(super) type Decisions = HashMap<Overlap, bool>;

impl Overlap {
    pub fn can_select(&self) -> bool {
        matches!(
            self.field,
            "name"
                | "folder name"
                | "url"
                | "method"
                | "auth"
                | "headers"
                | "query"
                | "body"
                | "destination"
        )
    }
    pub fn description(&self) -> String {
        format!(
            "{} {}",
            self.id.chars().take(8).collect::<String>(),
            self.field
        )
    }
}

fn list(
    decisions: &Decisions,
    parent: &str,
    base: &[Value],
    local: &[Value],
    remote: &[Value],
) -> Result<Vec<Value>, Overlap> {
    let order = sequence(parent, &ids(base), &ids(local), &ids(remote))?;
    let b = index(base);
    let l = index(local);
    let r = index(remote);
    for (id, old) in &b {
        match (l.get(id), r.get(id)) {
            (None, Some(kept)) | (Some(kept), None) if kept != old => {
                return Err(conflict(id, "delete/edit"));
            }
            _ => {}
        }
    }
    order
        .into_iter()
        .map(|id| match (b.get(id), l.get(id), r.get(id)) {
            (None, Some(a), Some(b)) if a != b => Err(conflict(id, "new item")),
            (None, Some(item), _) | (None, _, Some(item)) => Ok((*item).clone()),
            (Some(old), Some(a), Some(b)) => merge_item(id, old, a, b, decisions),
            _ => Err(conflict(id, "move")),
        })
        .collect()
}

fn merge_item(
    id: &str,
    base: &Value,
    local: &Value,
    remote: &Value,
    decisions: &Decisions,
) -> Result<Value, Overlap> {
    if let Some(value) = pick(base, local, remote) {
        return Ok(value.clone());
    }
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
        for key in ["requests", "collections"] {
            result[key] = Value::Array(list(
                decisions,
                id,
                base[key].as_array().unwrap(),
                local[key].as_array().unwrap(),
                remote[key].as_array().unwrap(),
            )?);
        }
        result["name"] = choose("folder name", "name")?;
    } else {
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
    let merged = list(
        decisions,
        "root",
        b.as_array().unwrap(),
        l.as_array().unwrap(),
        r.as_array().unwrap(),
    )?;
    serde_json::from_value(Value::Array(merged)).map_err(|_| conflict("root", "format"))
}
