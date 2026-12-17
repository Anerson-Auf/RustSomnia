use rusqlite::Connection;

pub(crate) const SCHEMA_VERSION: i32 = 2;

pub(crate) fn apply_pragmas(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "
        PRAGMA journal_mode = WAL;
        PRAGMA synchronous = NORMAL;
        PRAGMA foreign_keys = ON;
        PRAGMA busy_timeout = 5000;
        PRAGMA temp_store = MEMORY;
        PRAGMA mmap_size = 268435456;
        PRAGMA cache_size = -16384;
        ",
    )
}

pub(crate) fn migrate(conn: &mut Connection) -> rusqlite::Result<()> {
    let current_version: i32 = conn.query_row("PRAGMA user_version;", [], |row| row.get(0))?;

    if current_version >= SCHEMA_VERSION {
        return Ok(());
    }

    let tx = conn.transaction()?;

    if current_version < 1 {
        tx.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS workspaces (
                id TEXT PRIMARY KEY NOT NULL,
                name TEXT NOT NULL,
                active_environment_id TEXT,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            ) WITHOUT ROWID;

            CREATE TABLE IF NOT EXISTS environments (
                id TEXT PRIMARY KEY NOT NULL,
                workspace_id TEXT NOT NULL,
                name TEXT NOT NULL,
                position INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE
            ) WITHOUT ROWID;

            CREATE INDEX IF NOT EXISTS idx_environments_workspace
                ON environments(workspace_id, position);

            CREATE TABLE IF NOT EXISTS environment_variables (
                environment_id TEXT NOT NULL,
                key TEXT NOT NULL,
                value TEXT NOT NULL,
                enabled INTEGER NOT NULL,
                secret INTEGER NOT NULL,
                PRIMARY KEY (environment_id, key),
                FOREIGN KEY (environment_id) REFERENCES environments(id) ON DELETE CASCADE
            ) WITHOUT ROWID;

            CREATE TABLE IF NOT EXISTS collections (
                id TEXT PRIMARY KEY NOT NULL,
                workspace_id TEXT NOT NULL,
                parent_id TEXT,
                name TEXT NOT NULL,
                position INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE,
                FOREIGN KEY (parent_id) REFERENCES collections(id) ON DELETE CASCADE
            ) WITHOUT ROWID;

            CREATE INDEX IF NOT EXISTS idx_collections_workspace
                ON collections(workspace_id, parent_id, position);

            CREATE TABLE IF NOT EXISTS requests (
                id TEXT PRIMARY KEY NOT NULL,
                workspace_id TEXT NOT NULL,
                collection_id TEXT NOT NULL,
                name TEXT NOT NULL,
                method TEXT NOT NULL,
                url TEXT NOT NULL,
                headers_json TEXT NOT NULL,
                query_json TEXT NOT NULL,
                body_json TEXT,
                auth_json TEXT,
                position INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (workspace_id) REFERENCES workspaces(id) ON DELETE CASCADE,
                FOREIGN KEY (collection_id) REFERENCES collections(id) ON DELETE CASCADE
            ) WITHOUT ROWID;

            CREATE INDEX IF NOT EXISTS idx_requests_workspace
                ON requests(workspace_id, collection_id, position);

            PRAGMA user_version = 1;
            ",
        )?;
    }

    if current_version < 2 {
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS local_state (
            key TEXT PRIMARY KEY, payload BLOB NOT NULL
        ) WITHOUT ROWID;
        PRAGMA user_version = 2;",
        )?;
    }
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrades_v1_without_replacing_workspace_data() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("PRAGMA user_version=1; CREATE TABLE workspaces(id TEXT PRIMARY KEY, name TEXT); INSERT INTO workspaces VALUES('one','Original');").unwrap();
        migrate(&mut c).unwrap();
        c.execute("INSERT INTO local_state VALUES('check',x'AB')", [])
            .unwrap();
        migrate(&mut c).unwrap();
        assert_eq!(
            c.query_row("SELECT name FROM workspaces WHERE id='one'", [], |row| {
                row.get::<_, String>(0)
            })
            .unwrap(),
            "Original"
        );
        assert_eq!(
            c.query_row("SELECT count(*) FROM local_state", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
}
