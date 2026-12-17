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
        let name = quote(name)?;
        let columns = rows.iter().flat_map(|r| r.keys()).collect::<BTreeSet<_>>();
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
