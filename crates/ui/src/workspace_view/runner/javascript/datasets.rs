//! Disposable dataset queries in the worker. No connection to workspace storage.
use rusqlite::{
    Connection,
    config::DbConfig,
    hooks::{AuthAction, AuthContext, Authorization},
    limits::Limit::*,
    params_from_iter,
    types::Value as Sql,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

#[derive(Deserialize, serde::Serialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Dataset {
    tables: BTreeMap<String, Vec<BTreeMap<String, Value>>>,
    #[serde(default)]
    views: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    columns: BTreeMap<String, Vec<String>>,
}

impl Dataset {
    pub fn add_view(&mut self, name: &str, bytes: &[u8]) -> Result<(), &'static str> {
        if self.views.contains_key(name) || self.views.len() >= 4 {
            return Err("Duplicate or excess Postman view");
        }
        const BAD: &str = "Invalid Postman view result";
        let value: Value = serde_json::from_slice(bytes).map_err(|_| BAD)?;
        if value["ok"] == false || value.get("error").is_some_and(|e| !e.is_null()) {
            return Err(BAD);
        }
        let result = value
            .get("result")
            .or_else(|| value.get("data"))
            .unwrap_or(&value);
        let rows = result.get("rows").unwrap_or(result).as_array().ok_or(BAD)?;
        let names = result
            .get("columns")
            .or_else(|| value.get("columns"))
            .and_then(Value::as_array)
            .map(|cols| {
                cols.iter()
                    .map(|v| {
                        v.as_str()
                            .or_else(|| v["name"].as_str())
                            .map(str::to_owned)
                            .ok_or(BAD)
                    })
                    .collect::<Result<Vec<_>, _>>()
            })
            .transpose()?
            .unwrap_or_default();
        if names.iter().collect::<BTreeSet<_>>().len() != names.len()
            || names.len() > 128
            || rows.len() > 4096
        {
            return Err(BAD);
        }
        let mut table = vec![];
        for row in rows {
            let fields: BTreeMap<String, Value> = match row {
                Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
                Value::Array(values) if !names.is_empty() && values.len() == names.len() => {
                    names.iter().cloned().zip(values.iter().cloned()).collect()
                }
                _ => return Err(BAD),
            };
            if fields.is_empty() || fields.values().any(|v| bind(v).is_none()) {
                return Err(BAD);
            }
            table.push(fields);
        }
        if table.is_empty() && names.is_empty() {
            return Err(BAD);
        }
        let key = if self.tables.is_empty() {
            "rows".to_owned()
        } else {
            format!("rows_{}", self.tables.len() + 1)
        };
        if self.tables.contains_key(&key) {
            return Err(BAD);
        }
        self.views
            .insert(name.into(), format!("SELECT * FROM {key}"));
        self.tables.insert(key.clone(), table);
        self.columns.insert(key, names);
        Ok(())
    }
}

#[derive(Deserialize)]
struct Input {
    #[serde(default)]
    datasets: BTreeMap<String, Dataset>,
    #[serde(default)]
    variables: BTreeMap<String, String>,
}

#[derive(Deserialize)]
struct Query {
    dataset: String,
    method: String,
    statement: String,
    params: Option<Vec<Value>>,
    source: Option<String>,
}

const MAX: usize = 256 * 1024;

// This limit is process-wide. Set it in the short-lived worker only.
pub(super) fn limit_worker() -> Option<()> {
    let n: i64 = Connection::open_in_memory()
        .ok()?
        .query_row("PRAGMA hard_heap_limit=33554432", [], |row| row.get(0))
        .ok()?;
    (n > 0 && n <= 33554432).then_some(())
}

fn bind(value: &Value) -> Option<Sql> {
    Some(match value {
        Value::Null => Sql::Null,
        Value::String(s) => Sql::Text(s.clone()),
        Value::Bool(b) => Sql::Integer(i64::from(*b)),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Sql::Integer(i)
            } else {
                Sql::Real(n.as_f64()?)
            }
        }
        _ => return None,
    })
}

fn quote(s: &str) -> Option<String> {
    if s.is_empty() || s.len() > 128 || s.chars().any(char::is_control) {
        return None;
    }
    Some(format!("\"{}\"", s.replace('"', "\"\"")))
}

fn load(data: &Dataset, source: Option<&str>) -> Option<Connection> {
    let mut db = Connection::open_in_memory().ok()?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)
        .ok()?;
    db.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)
        .ok()?;
    db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA max_page_count=2048;")
        .ok()?;
    for (limit, size) in [
        (SQLITE_LIMIT_ATTACHED, 0),
        (SQLITE_LIMIT_LENGTH, MAX as i32),
        (SQLITE_LIMIT_SQL_LENGTH, 16384),
        (SQLITE_LIMIT_COLUMN, 128),
        (SQLITE_LIMIT_EXPR_DEPTH, 40),
        (SQLITE_LIMIT_COMPOUND_SELECT, 8),
        (SQLITE_LIMIT_VDBE_OP, 16384),
        (SQLITE_LIMIT_VARIABLE_NUMBER, 128),
        (SQLITE_LIMIT_LIKE_PATTERN_LENGTH, 256),
    ] {
        db.set_limit(limit, size).ok()?;
    }
    if data.tables.len() > 32 || source.is_some_and(|s| !data.tables.contains_key(s)) {
        return None;
    }
    for (name, rows) in &data.tables {
        if source.is_some_and(|s| s != name) {
            continue;
        }
        let columns = rows
            .iter()
            .flat_map(|r| r.keys())
            .chain(data.columns.get(name).into_iter().flatten())
            .collect::<BTreeSet<_>>();
        let name = quote(name)?;
        if columns.is_empty() || columns.len() > 128 || rows.len() > 10000 {
            return None;
        }
        let names = columns
            .iter()
            .map(|k| quote(k))
            .collect::<Option<Vec<_>>>()?
            .join(",");
        db.execute(&format!("CREATE TABLE {name} ({names})"), [])
            .ok()?;
        let params = vec!["?"; columns.len()].join(",");
        let mut insert = db
            .prepare(&format!("INSERT INTO {name} VALUES ({params})"))
            .ok()?;
        for row in rows {
            let values = columns
                .iter()
                .map(|&k| bind(row.get(k).unwrap_or(&Value::Null)))
                .collect::<Option<Vec<_>>>()?;
            insert.execute(params_from_iter(values)).ok()?;
        }
    }
    db.execute_batch("PRAGMA query_only=ON").ok()?;
    let allowed = data.tables.keys().cloned().collect::<BTreeSet<_>>();
    db.authorizer(Some(move |ctx: AuthContext<'_>| {
        let permit = match ctx.action {
            AuthAction::Select => true,
            AuthAction::Read { table_name, .. } => allowed.contains(table_name),
            AuthAction::Function { function_name } => matches!(
                function_name.to_ascii_lowercase().as_str(),
                "abs"
                    | "avg"
                    | "coalesce"
                    | "count"
                    | "ifnull"
                    | "length"
                    | "lower"
                    | "max"
                    | "min"
                    | "nullif"
                    | "round"
                    | "substr"
                    | "substring"
                    | "sum"
                    | "total"
                    | "trim"
                    | "upper"
                    | "like"
                    | "glob"
                    | "typeof"
            ),
            _ => false,
        };
        if permit {
            Authorization::Allow
        } else {
            Authorization::Deny
        }
    }))
    .ok()?;
    let deadline = Instant::now() + Duration::from_millis(100);
    let mut ticks = 0;
    db.progress_handler(
        1000,
        Some(move || {
            ticks += 1;
            ticks > 1000 || Instant::now() >= deadline
        }),
    )
    .ok()?;
    Some(db)
}

fn execute(data: &Dataset, query: Query) -> Option<String> {
    let sql = match query.method.as_str() {
        "executeQuery" => &query.statement,
        "executeView" => data.views.get(&query.statement)?,
        _ => return None,
    };
    let args = query
        .params
        .unwrap_or_default()
        .iter()
        .map(bind)
        .collect::<Option<Vec<_>>>()?;
    let db = load(data, query.source.as_deref())?;
    let mut stmt = db.prepare(sql).ok()?;
    if !stmt.readonly() || stmt.column_count() == 0 {
        return None;
    }
    let names = stmt
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    if names.iter().collect::<BTreeSet<_>>().len() != names.len() {
        return None;
    }
    let mut result = stmt.query(params_from_iter(args)).ok()?;
    let mut rows = Vec::new();
    let mut bytes = 0;
    while let Some(row) = result.next().ok()? {
        let mut object = serde_json::Map::new();
        for (i, key) in names.iter().enumerate() {
            let v = match row.get::<_, Sql>(i).ok()? {
                Sql::Integer(i) => json!(i),
                Sql::Text(s) => Value::String(s),
                Sql::Null => Value::Null,
                Sql::Real(r) => json!(r),
                Sql::Blob(_) => return None,
            };
            bytes += key.len() + serde_json::to_string(&v).ok()?.len() + 4;
            if bytes > MAX || rows.len() >= 4096 {
                return None;
            }
            object.insert(key.clone(), v);
        }
        rows.push(object);
    }
    let text = json!({"columns":names,"rows":rows}).to_string();
    (text.len() <= MAX).then_some(text)
}

pub(super) fn handler(raw: &str) -> Option<impl Fn(String) -> Option<String> + use<>> {
    let mut input: Input = serde_json::from_str(raw).ok()?;
    let row: BTreeMap<_, _> = input
        .variables
        .into_iter()
        .filter_map(|(k, v)| Some((k.strip_prefix("row.")?.to_owned(), Value::String(v))))
        .collect();
    if !row.is_empty() {
        input
            .datasets
            .entry("runner".into())
            .or_default()
            .tables
            .insert("iteration".into(), vec![row]);
    }
    let count = std::cell::Cell::new(0);
    Some(move |raw: String| {
        if raw.len() > MAX || count.get() >= 16 {
            return None;
        }
        count.set(count.get() + 1);
        let q: Query = serde_json::from_str(&raw).ok()?;
        execute(input.datasets.get(&q.dataset)?, q)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_queries_accept_row_objects_arrays_and_empty_results() {
        for raw in [
            r#"{"data":{"columns":["id"],"rows":[[5]]}}"#,
            r#"[{"id":5}]"#,
            r#"{"columns":[{"name":"id"}],"rows":[]}"#,
        ] {
            let mut data = Dataset::default();
            data.add_view("orders", raw.as_bytes()).unwrap();
            let result = execute(
                &data,
                Query {
                    dataset: "shop".into(),
                    method: "executeView".into(),
                    statement: "orders".into(),
                    params: None,
                    source: None,
                },
            )
            .unwrap();
            assert!(result.contains("\"id\""));
            assert_eq!(result.contains('5'), raw.contains('5'));
        }
        assert!(
            Dataset::default()
                .add_view("orders", br#"{"ok":false,"error":"private"}"#)
                .is_err()
        );
    }

    #[test]
    fn selects_two_snapshots_by_name_and_joins_them_locally() {
        let mut data = Dataset::default();
        data.add_view("orders", br#"[{"id":7,"product":4}]"#)
            .unwrap();
        data.add_view("products", br#"[{"id":4,"title":"Tea"}]"#)
            .unwrap();
        assert!(data.add_view("orders", br#"[{"id":3}]"#).is_err());
        let run = |method: &str, statement: &str| {
            execute(
                &data,
                Query {
                    dataset: "shop".into(),
                    method: method.into(),
                    statement: statement.into(),
                    params: None,
                    source: None,
                },
            )
            .unwrap()
        };
        assert!(run("executeView", "orders").contains("\"id\":7"));
        assert!(run("executeView", "products").contains("Tea"));
        let joined = run(
            "executeQuery",
            "SELECT title FROM rows JOIN rows_2 ON rows.product = rows_2.id",
        );
        assert_eq!(joined, r#"{"columns":["title"],"rows":[{"title":"Tea"}]}"#);
    }

    #[test]
    fn only_reads_supplied_rows_and_binds_parameters() {
        let query = handler(r#"{"variables":{"row.id":"one"}}"#).unwrap();
        let sql = |s: &str| {
            query(json!({"dataset":"runner","method":"executeQuery","statement":s}).to_string())
        };
        assert_eq!(
            sql("SELECT id FROM iteration").unwrap(),
            r#"{"columns":["id"],"rows":[{"id":"one"}]}"#
        );
        for bad in [
            "ATTACH ':memory:' AS other",
            "PRAGMA database_list",
            "DELETE FROM iteration RETURNING *",
            "SELECT name FROM sqlite_schema",
            "SELECT load_extension('missing')",
            "SELECT randomblob(10)",
            "WITH RECURSIVE seq(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM seq) SELECT sum(x) FROM seq",
        ] {
            assert!(sql(bad).is_none(), "{bad}");
        }
    }
}
