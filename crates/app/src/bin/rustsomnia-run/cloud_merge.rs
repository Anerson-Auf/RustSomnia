//! Three-way reconciliation for full-replacement Postman API writes.
use super::{Result, Value};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const CONFLICT: &str =
    "Conflicting Postman edits. Review both copies and use --resolve local or remote";
#[derive(Clone, Copy, PartialEq, Default)]
pub(super) enum Choice {
    #[default]
    Stop,
    Local,
    Remote,
}

fn index<'a>(rows: &'a [Value], key: &str) -> Option<(Vec<&'a str>, BTreeMap<&'a str, &'a Value>)> {
    let mut order = Vec::new();
    let mut items = BTreeMap::new();
    for row in rows {
        let id = row.get(key)?.as_str()?;
        if id.is_empty() || items.insert(id, row).is_some() {
            return None;
        }
        order.push(id);
    }
    Some((order, items))
}

fn identity(field: &str) -> Option<&'static str> {
    match field {
        "item" | "response" => Some("id"),
        "values" | "variable" => Some("key"),
        _ => None,
    }
}

pub(super) fn merge(
    base: Option<&Value>,
    local: Option<&Value>,
    remote: Option<&Value>,
    field: &str,
    choice: Choice,
) -> Result<Option<Value>> {
    if local == remote || remote == base {
        return Ok(local.cloned());
    }
    if local == base {
        return Ok(remote.cloned());
    }
    if let (Some(Value::Object(b)), Some(Value::Object(l)), Some(Value::Object(r))) =
        (base, local, remote)
    {
        let keys = b
            .keys()
            .chain(l.keys())
            .chain(r.keys())
            .collect::<BTreeSet<_>>();
        let mut out = serde_json::Map::new();
        for k in keys {
            if let Some(value) = merge(b.get(k), l.get(k), r.get(k), k, choice)? {
                out.insert(k.clone(), value);
            }
        }
        return Ok(Some(Value::Object(out)));
    }
    // Never zip arrays by position. Inserting a folder must not reassign the
    // other side's request or silently change the order of collection scripts.
    if let (Some(Value::Array(b)), Some(Value::Array(l)), Some(Value::Array(r))) =
        (base, local, remote)
        && let Some(key) = identity(field)
        && let (Some((bo, b)), Some((lo, l)), Some((ro, r))) =
            (index(b, key), index(l, key), index(r, key))
    {
        let order = if lo == ro || ro == bo {
            &lo
        } else if lo == bo {
            &ro
        } else {
            // A structural conflict may involve a move between two parents.
            // Applying only half a move would leave duplicate request IDs.
            return match choice {
                Choice::Local => Ok(local.cloned()),
                Choice::Remote => Ok(remote.cloned()),
                Choice::Stop => Err(CONFLICT),
            };
        };
        let mut out = Vec::new();
        let mut ids = order.clone();
        let mut seen: BTreeSet<_> = order.iter().copied().collect();
        for id in lo.iter().chain(ro.iter()) {
            if seen.insert(*id) {
                ids.push(id);
            }
        }
        for id in ids {
            let item = merge(
                b.get(id).copied(),
                l.get(id).copied(),
                r.get(id).copied(),
                "",
                choice,
            )?;
            if let Some(item) = item {
                out.push(item);
            }
        }
        return Ok(Some(Value::Array(out)));
    }
    match choice {
        Choice::Local => Ok(local.cloned()),
        Choice::Remote => Ok(remote.cloned()),
        Choice::Stop => Err(CONFLICT),
    }
}

pub(super) fn removed(old: &Value, new: &Value, field: &str) -> bool {
    if old == new {
        return false;
    }
    match (old, new) {
        (Value::Object(a), Value::Object(b)) => a
            .iter()
            .any(|(k, v)| b.get(k).is_none_or(|n| removed(v, n, k))),
        (Value::Array(a), Value::Array(b)) => {
            if let Some(key) = identity(field)
                && let (Some((_, left)), Some((_, right))) = (index(a, key), index(b, key))
            {
                return left
                    .iter()
                    .any(|(id, v)| right.get(id).is_none_or(|n| removed(v, n, "")));
            }
            b.len() < a.len() || a.iter().zip(b).any(|(v, n)| removed(v, n, ""))
        }
        (Value::Array(_) | Value::Object(_), _) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn reorder_and_edits_follow_item_ids() {
        let b = json!([{"id":"a","name":"A","request":"old"},{"id":"b"}]);
        let l = json!([{"id":"b"},{"id":"a","name":"New","request":"old"}]);
        let r = json!([{"id":"a","name":"A","request":"GET"},{"id":"b"}]);
        let merged = merge(Some(&b), Some(&l), Some(&r), "item", Choice::Stop)
            .unwrap()
            .unwrap();
        assert_eq!(
            merged,
            json!([{"id":"b"},{"id":"a","name":"New","request":"GET"}])
        );
        assert!(!removed(&r, &merged, "item"));
        assert!(removed(&r, &json!([{"id":"b"}]), "item"));
    }

    #[test]
    fn deleted_variable_and_remote_edit_require_a_choice() {
        let b = json!([{"key":"a","value":"1"}]);
        let l = json!([]);
        let r = json!([{"key":"a","value":"2"}]);
        let go = |c| merge(Some(&b), Some(&l), Some(&r), "values", c);
        assert_eq!(go(Choice::Stop), Err(CONFLICT));
        assert_eq!(go(Choice::Local).unwrap(), Some(l.clone()));
        assert_eq!(go(Choice::Remote).unwrap(), Some(r.clone()));
    }
}
