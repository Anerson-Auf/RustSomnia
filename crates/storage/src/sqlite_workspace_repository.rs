use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

use insomnia_application::{
    contracts::StorageError,
    ports::{RequestPlacement, WorkspaceRepository},
};
use insomnia_domain::{Collection, Environment, EnvironmentValue, Request, Workspace};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use uuid::Uuid;

mod edits;
#[cfg(test)]
mod request_moves;

use crate::{
    codec::{
        deserialize_auth, deserialize_body, deserialize_headers, deserialize_query, method_to_str,
        serialize_auth, serialize_body, serialize_headers, serialize_query, str_to_method,
    },
    schema::{apply_pragmas, migrate},
    secrets,
};

#[derive(Debug, thiserror::Error)]
pub enum SqliteStorageError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Corrupted database record: {0}")]
    Corrupted(String),

    #[error("The request or one of its folders has moved or been deleted")]
    StaleMove,

    #[error("Background task failed: {0}")]
    Join(#[from] tokio::task::JoinError),
}

impl From<SqliteStorageError> for StorageError {
    fn from(err: SqliteStorageError) -> Self {
        match err {
            SqliteStorageError::Corrupted(msg) => StorageError::CorruptedData(msg),
            SqliteStorageError::Serialization(e) => StorageError::CorruptedData(e.to_string()),
            other => StorageError::Other(other.to_string()),
        }
    }
}

#[derive(Clone)]
pub struct SqliteWorkspaceRepository {
    conn: Arc<Mutex<Connection>>,
}

impl SqliteWorkspaceRepository {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, SqliteStorageError> {
        if let Some(parent) = path.as_ref().parent()
            && !parent.as_os_str().is_empty()
        {
            let _ = std::fs::create_dir_all(parent);
        }

        let mut conn = Connection::open(path)?;
        apply_pragmas(&conn)?;
        migrate(&mut conn)?;
        conn.set_prepared_statement_cache_capacity(64);

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    pub async fn workspace_directory(
        &self,
    ) -> Result<Vec<insomnia_domain::WorkspaceSummary>, StorageError> {
        self.run_blocking(|conn| {
            let mut query = conn
                .prepare_cached("SELECT id,name FROM workspaces ORDER BY created_at ASC,id ASC")?;
            let mut rows = query.query([])?;
            let mut entries = Vec::new();
            while let Some(row) = rows.next()? {
                entries.push(insomnia_domain::WorkspaceSummary {
                    id: parse_uuid(&row.get::<_, String>(0)?, "workspaces.id")?,
                    name: row.get(1)?,
                });
            }
            Ok(entries)
        })
        .await
    }

    pub fn open_in_memory() -> Result<Self, SqliteStorageError> {
        let mut conn = Connection::open_in_memory()?;
        apply_pragmas(&conn)?;
        migrate(&mut conn)?;
        conn.set_prepared_statement_cache_capacity(64);

        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    // Short, atomic writes for local preferences and recovery snapshots.
    // Call on a worker thread during editing. Never persist secrets unprotected.
    #[cfg(windows)]
    pub fn write_local(&self, key: &str, value: String) -> Result<(), String> {
        let data = secrets::crypt(value.into_bytes(), true).map_err(|e| e.to_string())?;
        self.conn
            .lock()
            .map_err(|_| "Database unavailable")?
            .execute(
                "INSERT INTO local_state(key,payload) VALUES (?1,?2)
            ON CONFLICT(key) DO UPDATE SET payload=excluded.payload",
                params![key, data],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }
    #[cfg(windows)]
    pub fn read_local(&self, key: &str) -> Result<Option<String>, String> {
        let bytes: Option<Vec<u8>> = self
            .conn
            .lock()
            .map_err(|_| "Database unavailable")?
            .query_row("SELECT payload FROM local_state WHERE key=?1", [key], |r| {
                r.get(0)
            })
            .optional()
            .map_err(|e| e.to_string())?;
        bytes
            .map(|b| {
                String::from_utf8(secrets::crypt(b, false).map_err(|e| e.to_string())?)
                    .map_err(|_| "Invalid local state".to_owned())
            })
            .transpose()
    }
    #[cfg(not(windows))]
    pub fn read_local(&self, _: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    #[cfg(not(windows))]
    pub fn write_local(&self, _: &str, _: String) -> Result<(), String> {
        Err("Encrypted local storage requires Windows".into())
    }

    pub async fn update_request(
        &self,
        workspace: Uuid,
        folder: Uuid,
        request: Request,
    ) -> Result<(), StorageError> {
        self.run_blocking(move |conn| {
            let headers = secrets::seal(serialize_headers(&request.headers)?)?;
            let auth = serialize_auth(request.auth.as_ref())?
                .map(secrets::seal)
                .transpose()?;
            let tx = conn.transaction()?;
            let changed = tx.execute(
                "UPDATE requests SET name=?1, method=?2, url=?3, headers_json=?4,
                     query_json=?5, body_json=?6, auth_json=?7
                 WHERE workspace_id=?8 AND collection_id=?9 AND id=?10",
                params![
                    request.name,
                    method_to_str(&request.method),
                    request.url,
                    headers,
                    serialize_query(&request.query)?,
                    serialize_body(request.body.as_ref())?,
                    auth,
                    workspace.to_string(),
                    folder.to_string(),
                    request.id.to_string()
                ],
            )?;
            if changed != 1 {
                return Err(SqliteStorageError::Corrupted(
                    "Request was moved or deleted".into(),
                ));
            }
            tx.execute(
                "UPDATE workspaces SET updated_at=?1 WHERE id=?2",
                params![now_unix_ms(), workspace.to_string()],
            )?;
            tx.commit()?;
            Ok(())
        })
        .await
    }

    pub async fn maintenance(&self) -> Result<(), StorageError> {
        self.run_blocking(|conn| {
            conn.execute_batch(
                "
                PRAGMA optimize;
                PRAGMA wal_checkpoint(TRUNCATE);
                ",
            )?;
            Ok(())
        })
        .await
    }

    async fn run_blocking<F, T>(&self, job: F) -> Result<T, StorageError>
    where
        F: FnOnce(&mut Connection) -> Result<T, SqliteStorageError> + Send + 'static,
        T: Send + 'static,
    {
        let conn = Arc::clone(&self.conn);
        tokio::task::spawn_blocking(move || {
            let mut guard = conn
                .lock()
                .map_err(|_| SqliteStorageError::Corrupted("Database mutex poisoned".into()))?;
            job(&mut guard)
        })
        .await
        .map_err(SqliteStorageError::from)?
        .map_err(StorageError::from)
    }
}

impl WorkspaceRepository for SqliteWorkspaceRepository {
    async fn find_all(&self) -> Result<Vec<Workspace>, StorageError> {
        self.run_blocking(load_all_workspaces).await
    }

    async fn find_by_id(&self, id: Uuid) -> Result<Option<Workspace>, StorageError> {
        self.run_blocking(move |conn| load_workspace_by_id(conn, id))
            .await
    }

    async fn save(&self, workspace: &Workspace) -> Result<(), StorageError> {
        let workspace = workspace.clone();
        self.run_blocking(move |conn| save_workspace_tx(conn, &workspace))
            .await
    }

    async fn move_request(&self, placement: RequestPlacement) -> Result<(), StorageError> {
        self.run_blocking(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            let workspace = placement.workspace.to_string();
            let request = placement.request.to_string();
            let target = placement.target.to_string();

            let position = if let Some(before) = placement.before {
                let at: i64 = tx.query_row(
                    "SELECT position FROM requests
                     WHERE workspace_id = ?1 AND collection_id = ?2 AND id = ?3 AND id <> ?4",
                    params![workspace, target, before.to_string(), request],
                    |row| row.get(0),
                ).optional()?.ok_or(SqliteStorageError::StaleMove)?;
                tx.execute(
                    "UPDATE requests SET position = position + 1
                     WHERE workspace_id = ?1 AND collection_id = ?2 AND position >= ?3 AND id <> ?4",
                    params![workspace, target, at, request],
                )?;
                Some(at)
            } else {
                None
            };
            // Positions can have gaps after moves. The existing index covers the last position.
            let changed = tx.execute(
                "UPDATE requests
                 SET collection_id = ?3, position = COALESCE(?5, (
                     SELECT COALESCE(MAX(position) + 1, 0) FROM requests
                     WHERE workspace_id = ?1 AND collection_id = ?3
                 ))
                 WHERE workspace_id = ?1 AND collection_id = ?2 AND id = ?4
                   AND EXISTS (SELECT 1 FROM collections WHERE workspace_id = ?1 AND id = ?3)",
                params![workspace, placement.source.to_string(), target, request, position],
            )?;
            if changed != 1 {
                return Err(SqliteStorageError::StaleMove);
            }
            tx.execute(
                "UPDATE workspaces SET updated_at = ?1 WHERE id = ?2",
                params![now_unix_ms(), workspace],
            )?;
            tx.commit()?;
            Ok(())
        })
        .await
    }

    async fn delete(&self, id: Uuid) -> Result<(), StorageError> {
        self.run_blocking(move |conn| {
            let mut stmt = conn.prepare_cached("DELETE FROM workspaces WHERE id = ?1")?;
            stmt.execute(params![id.to_string()])?;
            Ok(())
        })
        .await
    }
}

fn now_unix_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn parse_uuid(raw: &str, field: &str) -> Result<Uuid, SqliteStorageError> {
    Uuid::parse_str(raw)
        .map_err(|e| SqliteStorageError::Corrupted(format!("Invalid UUID in {field}: {e}")))
}

fn save_workspace_tx(
    conn: &mut Connection,
    workspace: &Workspace,
) -> Result<(), SqliteStorageError> {
    let tx = conn.transaction()?;
    let now = now_unix_ms();
    let workspace_id = workspace.id.to_string();
    let active_env = workspace.active_environment.map(|id| id.to_string());

    {
        let mut upsert_ws = tx.prepare_cached(
            "
            INSERT INTO workspaces (id, name, active_environment_id, created_at, updated_at)
            VALUES (?1, ?2, ?3, ?4, ?4)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                active_environment_id = excluded.active_environment_id,
                updated_at = excluded.updated_at
            ",
        )?;
        upsert_ws.execute(params![workspace_id, workspace.name, active_env, now])?;
    }

    {
        let mut del_envs = tx.prepare_cached("DELETE FROM environments WHERE workspace_id = ?1")?;
        del_envs.execute(params![workspace_id])?;

        let mut del_cols = tx.prepare_cached("DELETE FROM collections WHERE workspace_id = ?1")?;
        del_cols.execute(params![workspace_id])?;
    }

    {
        let mut ins_env = tx.prepare_cached(
            "
            INSERT INTO environments (id, workspace_id, name, position)
            VALUES (?1, ?2, ?3, ?4)
            ",
        )?;
        let mut ins_var = tx.prepare_cached(
            "
            INSERT INTO environment_variables (environment_id, key, value, enabled, secret)
            VALUES (?1, ?2, ?3, ?4, ?5)
            ",
        )?;

        for (env_pos, env) in workspace.environments.iter().enumerate() {
            let env_id = env.id.to_string();
            ins_env.execute(params![env_id, workspace_id, env.name, env_pos as i64])?;

            for (key, val) in &env.variables {
                ins_var.execute(params![
                    env_id,
                    key,
                    if val.secret {
                        secrets::seal(val.value.clone())?
                    } else {
                        val.value.clone()
                    },
                    i32::from(val.enabled),
                    i32::from(val.secret),
                ])?;
            }
        }
    }

    insert_collections_recursive(&tx, &workspace_id, None, &workspace.collections)?;

    tx.commit()?;
    Ok(())
}

const INSERT_REQUEST: &str = "INSERT INTO requests (
    id, workspace_id, collection_id, name, method, url,
    headers_json, query_json, body_json, auth_json, position
) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)";

fn insert_request(
    ins_req: &mut rusqlite::Statement<'_>,
    workspace_id: &str,
    col_id: &str,
    position: i64,
    req: &Request,
) -> Result<(), SqliteStorageError> {
    let headers_json = secrets::seal(serialize_headers(&req.headers)?)?;
    let query_json = serialize_query(&req.query)?;
    let body_json = serialize_body(req.body.as_ref())?;
    let auth_json = serialize_auth(req.auth.as_ref())?
        .map(secrets::seal)
        .transpose()?;

    ins_req.execute(params![
        req.id.to_string(),
        workspace_id,
        col_id,
        req.name,
        method_to_str(&req.method),
        req.url,
        headers_json,
        query_json,
        body_json,
        auth_json,
        position,
    ])?;
    Ok(())
}

fn insert_collections_recursive(
    tx: &Transaction<'_>,
    workspace_id: &str,
    parent_id: Option<&str>,
    collections: &[Collection],
) -> Result<(), SqliteStorageError> {
    let mut ins_col = tx.prepare_cached(
        "
        INSERT INTO collections (id, workspace_id, parent_id, name, position)
        VALUES (?1, ?2, ?3, ?4, ?5)
        ",
    )?;

    let mut ins_req = tx.prepare_cached(INSERT_REQUEST)?;
    for (col_pos, col) in collections.iter().enumerate() {
        let col_id = col.id.to_string();
        ins_col.execute(params![
            col_id,
            workspace_id,
            parent_id,
            col.name,
            col_pos as i64
        ])?;

        for (req_pos, req) in col.requests.iter().enumerate() {
            insert_request(&mut ins_req, workspace_id, &col_id, req_pos as i64, req)?;
        }

        if !col.collections.is_empty() {
            insert_collections_recursive(tx, workspace_id, Some(&col_id), &col.collections)?;
        }
    }

    Ok(())
}

struct RawWorkspaceRow {
    id: Uuid,
    name: String,
    active_environment: Option<Uuid>,
}

struct RawCollectionRow {
    id: Uuid,
    workspace_id: Uuid,
    parent_id: Option<Uuid>,
    name: String,
}

fn load_workspace_by_id(
    conn: &mut Connection,
    id: Uuid,
) -> Result<Option<Workspace>, SqliteStorageError> {
    let ws_id_str = id.to_string();

    let ws_row = {
        let mut stmt = conn.prepare_cached(
            "SELECT id, name, active_environment_id FROM workspaces WHERE id = ?1",
        )?;
        stmt.query_row(params![ws_id_str], |row| {
            let id_str: String = row.get(0)?;
            let name: String = row.get(1)?;
            let active_str: Option<String> = row.get(2)?;
            Ok((id_str, name, active_str))
        })
        .optional()?
    };

    let Some((id_str, name, active_str)) = ws_row else {
        return Ok(None);
    };

    let ws_meta = RawWorkspaceRow {
        id: parse_uuid(&id_str, "workspaces.id")?,
        name,
        active_environment: active_str
            .as_deref()
            .map(|s| parse_uuid(s, "workspaces.active_environment_id"))
            .transpose()?,
    };

    let mut workspaces = assemble_workspaces(conn, vec![ws_meta], Some(&ws_id_str))?;
    Ok(workspaces.pop())
}

fn load_all_workspaces(conn: &mut Connection) -> Result<Vec<Workspace>, SqliteStorageError> {
    let ws_metas = {
        let mut stmt = conn.prepare_cached(
            "SELECT id, name, active_environment_id FROM workspaces ORDER BY created_at ASC, id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            let id_str: String = row.get(0)?;
            let name: String = row.get(1)?;
            let active_str: Option<String> = row.get(2)?;
            Ok((id_str, name, active_str))
        })?;

        let mut list = Vec::new();
        for row in rows {
            let (id_str, name, active_str) = row?;
            list.push(RawWorkspaceRow {
                id: parse_uuid(&id_str, "workspaces.id")?,
                name,
                active_environment: active_str
                    .as_deref()
                    .map(|s| parse_uuid(s, "workspaces.active_environment_id"))
                    .transpose()?,
            });
        }
        list
    };

    if ws_metas.is_empty() {
        return Ok(Vec::new());
    }

    assemble_workspaces(conn, ws_metas, None)
}

/// Загружает дерево без проблемы N+1: 4 плоских запроса по индексам и сборка графа в памяти за O(N).
fn assemble_workspaces(
    conn: &mut Connection,
    ws_metas: Vec<RawWorkspaceRow>,
    single_ws_id: Option<&str>,
) -> Result<Vec<Workspace>, SqliteStorageError> {
    // 1. Загружаем переменные окружения
    let mut vars_by_env: HashMap<Uuid, HashMap<String, EnvironmentValue>> = HashMap::new();
    {
        if let Some(ws_id) = single_ws_id {
            let mut stmt = conn.prepare_cached(
                "
                SELECT ev.environment_id, ev.key, ev.value, ev.enabled, ev.secret
                FROM environment_variables ev
                INNER JOIN environments e ON e.id = ev.environment_id
                WHERE e.workspace_id = ?1
                ",
            )?;
            let rows = stmt.query_map(params![ws_id], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i32>(3)?,
                    row.get::<_, i32>(4)?,
                ))
            })?;
            for row in rows {
                let (env_id_str, key, value, enabled, secret) = row?;
                let env_id = parse_uuid(&env_id_str, "environment_variables.environment_id")?;
                vars_by_env.entry(env_id).or_default().insert(
                    key,
                    EnvironmentValue {
                        value: if secret != 0 {
                            secrets::open(value)?
                        } else {
                            value
                        },
                        enabled: enabled != 0,
                        secret: secret != 0,
                    },
                );
            }
        } else {
            let mut stmt = conn.prepare_cached(
                "SELECT environment_id, key, value, enabled, secret FROM environment_variables",
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i32>(3)?,
                    row.get::<_, i32>(4)?,
                ))
            })?;
            for row in rows {
                let (env_id_str, key, value, enabled, secret) = row?;
                let env_id = parse_uuid(&env_id_str, "environment_variables.environment_id")?;
                vars_by_env.entry(env_id).or_default().insert(
                    key,
                    EnvironmentValue {
                        value: if secret != 0 {
                            secrets::open(value)?
                        } else {
                            value
                        },
                        enabled: enabled != 0,
                        secret: secret != 0,
                    },
                );
            }
        }
    }

    // 2. Загружаем окружения
    let mut envs_by_ws: HashMap<Uuid, Vec<Environment>> = HashMap::new();
    {
        let query = if single_ws_id.is_some() {
            "SELECT id, workspace_id, name FROM environments WHERE workspace_id = ?1 ORDER BY position ASC"
        } else {
            "SELECT id, workspace_id, name FROM environments ORDER BY position ASC"
        };
        let mut stmt = conn.prepare_cached(query)?;
        let mut collect_env =
            |row: &rusqlite::Row<'_>| -> rusqlite::Result<(String, String, String)> {
                Ok((row.get(0)?, row.get(1)?, row.get(2)?))
            };

        let raw_envs: Vec<(String, String, String)> = if let Some(ws_id) = single_ws_id {
            stmt.query_map(params![ws_id], &mut collect_env)?
                .collect::<Result<_, _>>()?
        } else {
            stmt.query_map([], &mut collect_env)?
                .collect::<Result<_, _>>()?
        };

        for (id_str, ws_id_str, name) in raw_envs {
            let id = parse_uuid(&id_str, "environments.id")?;
            let ws_id = parse_uuid(&ws_id_str, "environments.workspace_id")?;
            let variables = vars_by_env.remove(&id).unwrap_or_default();
            envs_by_ws.entry(ws_id).or_default().push(Environment {
                id,
                name,
                variables,
            });
        }
    }

    let mut requests_by_col: HashMap<Uuid, Vec<Request>> = HashMap::new();
    {
        let query = if single_ws_id.is_some() {
            "
            SELECT id, collection_id, name, method, url, headers_json, query_json, body_json, auth_json
            FROM requests
            WHERE workspace_id = ?1
            ORDER BY position ASC
            "
        } else {
            "
            SELECT id, collection_id, name, method, url, headers_json, query_json, body_json, auth_json
            FROM requests
            ORDER BY position ASC
            "
        };
        let mut stmt = conn.prepare_cached(query)?;
        let mut map_req = |row: &rusqlite::Row<'_>| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, Option<String>>(7)?,
                row.get::<_, Option<String>>(8)?,
            ))
        };

        let raw_reqs = if let Some(ws_id) = single_ws_id {
            stmt.query_map(params![ws_id], &mut map_req)?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            stmt.query_map([], &mut map_req)?
                .collect::<Result<Vec<_>, _>>()?
        };

        for (
            id_str,
            col_id_str,
            name,
            method_str,
            url,
            headers_raw,
            query_raw,
            body_raw,
            auth_raw,
        ) in raw_reqs
        {
            let id = parse_uuid(&id_str, "requests.id")?;
            let col_id = parse_uuid(&col_id_str, "requests.collection_id")?;
            let method = str_to_method(&method_str).map_err(SqliteStorageError::Corrupted)?;
            let headers = deserialize_headers(&secrets::open(headers_raw)?)?;
            let query = deserialize_query(&query_raw)?;
            let body = deserialize_body(body_raw.as_deref())?;
            let auth = deserialize_auth(auth_raw.map(secrets::open).transpose()?.as_deref())?;

            requests_by_col.entry(col_id).or_default().push(Request {
                id,
                name,
                method,
                url,
                headers,
                query,
                body,
                auth,
            });
        }
    }

    // 4. Загружаем коллекции и собираем иерархию произвольной глубины
    let mut raw_cols: Vec<RawCollectionRow> = Vec::new();
    {
        let query = if single_ws_id.is_some() {
            "SELECT id, workspace_id, parent_id, name FROM collections WHERE workspace_id = ?1 ORDER BY position ASC"
        } else {
            "SELECT id, workspace_id, parent_id, name FROM collections ORDER BY position ASC"
        };
        let mut stmt = conn.prepare_cached(query)?;
        let mut map_col = |row: &rusqlite::Row<'_>| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
                row.get::<_, String>(3)?,
            ))
        };

        let rows = if let Some(ws_id) = single_ws_id {
            stmt.query_map(params![ws_id], &mut map_col)?
                .collect::<Result<Vec<_>, _>>()?
        } else {
            stmt.query_map([], &mut map_col)?
                .collect::<Result<Vec<_>, _>>()?
        };

        for (id_str, ws_id_str, parent_str, name) in rows {
            raw_cols.push(RawCollectionRow {
                id: parse_uuid(&id_str, "collections.id")?,
                workspace_id: parse_uuid(&ws_id_str, "collections.workspace_id")?,
                parent_id: parent_str
                    .as_deref()
                    .map(|s| parse_uuid(s, "collections.parent_id"))
                    .transpose()?,
                name,
            });
        }
    }

    let mut children_by_parent: HashMap<Option<Uuid>, Vec<RawCollectionRow>> = HashMap::new();
    for col in raw_cols {
        children_by_parent
            .entry(col.parent_id)
            .or_default()
            .push(col);
    }

    let root_cols = children_by_parent.remove(&None).unwrap_or_default();
    let mut root_cols_by_ws: HashMap<Uuid, Vec<Collection>> = HashMap::new();

    for raw_root in root_cols {
        let ws_id = raw_root.workspace_id;
        let built = build_collection_tree(raw_root, &mut children_by_parent, &mut requests_by_col);
        root_cols_by_ws.entry(ws_id).or_default().push(built);
    }

    let workspaces = ws_metas
        .into_iter()
        .map(|meta| Workspace {
            id: meta.id,
            name: meta.name,
            collections: root_cols_by_ws.remove(&meta.id).unwrap_or_default(),
            environments: envs_by_ws.remove(&meta.id).unwrap_or_default(),
            active_environment: meta.active_environment,
        })
        .collect();

    Ok(workspaces)
}

fn build_collection_tree(
    raw: RawCollectionRow,
    children_by_parent: &mut HashMap<Option<Uuid>, Vec<RawCollectionRow>>,
    requests_by_col: &mut HashMap<Uuid, Vec<Request>>,
) -> Collection {
    let sub_rows = children_by_parent.remove(&Some(raw.id)).unwrap_or_default();
    let collections = sub_rows
        .into_iter()
        .map(|child| build_collection_tree(child, children_by_parent, requests_by_col))
        .collect();

    Collection {
        id: raw.id,
        name: raw.name,
        requests: requests_by_col.remove(&raw.id).unwrap_or_default(),
        collections,
    }
}

#[cfg(all(test, windows))]
mod local_tests {
    use super::*;
    #[test]
    fn encrypted_state_is_separate_and_replaceable() {
        let db = SqliteWorkspaceRepository::open_in_memory().unwrap();
        assert_eq!(db.read_local("tabs").unwrap(), None);
        db.write_local("tabs", "old".into()).unwrap();
        db.write_local("tabs", "secret-draft".into()).unwrap();
        assert_eq!(
            db.read_local("tabs").unwrap().as_deref(),
            Some("secret-draft")
        );
        assert_eq!(db.read_local("cookies").unwrap(), None);
        let b: Vec<u8> = db
            .conn
            .lock()
            .unwrap()
            .query_row("select payload from local_state", [], |r| r.get(0))
            .unwrap();
        assert!(!b.windows(12).any(|x| x == b"secret-draft"));
    }
}

#[cfg(test)]
mod directory_tests {
    use super::*;
    #[tokio::test]
    async fn directory_and_selected_workspace_skip_unrelated_payloads() {
        let db = SqliteWorkspaceRepository::open_in_memory().unwrap();
        let first = Workspace::new("One");
        let second = Workspace::new("Two");
        db.save(&first).await.unwrap();
        db.save(&second).await.unwrap();
        db.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE workspaces SET active_environment_id='unreadable',created_at=1 WHERE id=?1",
                [second.id.to_string()],
            )
            .unwrap();
        let directory = db.workspace_directory().await.unwrap();
        assert_eq!(directory.len(), 2);
        assert_eq!(directory[0].id, second.id);
        assert_eq!(directory[1].name, "One");
        assert_eq!(db.find_by_id(first.id).await.unwrap().unwrap().name, "One");
        assert!(db.find_by_id(second.id).await.is_err());
    }
}
