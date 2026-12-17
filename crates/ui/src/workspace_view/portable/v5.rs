use super::*;

fn pairs(items: &mut Value) -> Value {
    let Some(rows) = items.as_array_mut() else {
        return json!([]);
    };
    for p in rows.iter_mut() {
        if let Some(obj) = p.as_object_mut()
            && let Some(key) = obj.remove("key")
        {
            obj.insert("name".into(), key);
        }
    }
    items.take()
}

// Only translate values after the shared template exporter has removed literals.
pub(super) fn request(id: Uuid, mut item: Value) -> Value {
    let name = item["name"].take();
    let r = &mut item["request"];
    let mut node = json!({
        "name":name,
        "meta":{"id":format!("req_{}",id.simple())},
        "method":r["method"].take(),
        "url":r["url"]["raw"].take(),
        "headers":pairs(&mut r["header"]),
        "parameters":pairs(&mut r["url"]["query"])
    });
    if r["body"].is_object() {
        let mime = if r["body"]["options"]["raw"]["language"] == "json" {
            "application/json"
        } else {
            "text/plain"
        };
        node["body"] = json!({"mimeType":mime,"text":r["body"]["raw"].take()});
    }
    let auth = &r["auth"];
    if let Some(kind) = auth["type"].as_str() {
        let mut result = json!({"type":kind});
        for p in auth[kind].as_array().into_iter().flatten() {
            if let Some(key) = p["key"].as_str() {
                if key == "in" {
                    result["addTo"] = if p["value"] == "query" {
                        json!("queryParams")
                    } else {
                        json!("header")
                    }
                } else {
                    result[key] = p["value"].clone()
                }
            }
        }
        node["authentication"] = result
    }
    node
}

pub(in crate::workspace_view) fn encode_v5(
    workspace: Uuid,
    groups: &[Collection],
    names: bool,
) -> Result<(Vec<u8>, usize, usize), &'static str> {
    let mut export = Export {
        names,
        insomnia: true,
        items: 2,
        ..Default::default()
    };
    let collection = export.folders(groups, 1)?;
    if export.count == 0 {
        return Err("No saved HTTP requests to export");
    }
    let vars: serde_json::Map<String, Value> = export
        .vars
        .into_iter()
        .map(|name| (name, Value::String(String::new())))
        .collect();
    let doc = json!({
        "type":"collection.insomnia.rest/5.0","schema_version":"5.1",
        "name":"HTTP collection","meta":{"id":format!("wrk_{}",workspace.simple())},
        "collection":collection,
        "environments":{"name":"Base Environment","meta":{"id":format!("env_{}",workspace.simple())},"data":vars}
    });
    let text = serde_yaml_ng::to_string(&doc).map_err(|_| "Could not export collection")?;
    if text.len() > 16 * 1024 * 1024 {
        return Err("Collection template is too large");
    }
    Ok((text.into_bytes(), export.count, export.omitted))
}
