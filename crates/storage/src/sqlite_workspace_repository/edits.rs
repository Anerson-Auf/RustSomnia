use super::*;
use insomnia_application::ports::WorkspaceEdit;

fn stale() -> SqliteStorageError {
    SqliteStorageError::Corrupted("The item moved, changed or no longer exists".into())
}

fn one(rows: usize) -> Result<(), SqliteStorageError> {
    if rows == 1 { Ok(()) } else { Err(stale()) }
}

fn add_folder(
    tx: &Transaction<'_>,
    ws: &str,
    id: Uuid,
    parent: Option<Uuid>,
    name: &str,
) -> Result<(), SqliteStorageError> {
    one(tx.execute(
        "INSERT INTO collections(id,workspace_id,parent_id,name,position)
         SELECT ?1,?2,?3,?4,COALESCE((SELECT MAX(position)+1 FROM collections
         WHERE workspace_id=?2 AND parent_id IS ?3),0)
         WHERE ?3 IS NULL OR EXISTS (SELECT 1 FROM collections WHERE workspace_id=?2 AND id=?3)",
        params![id.to_string(), ws, parent.map(|p| p.to_string()), name],
    )?)
}

fn put_variable(
    tx: &Transaction<'_>,
    ws: &str,
    env: &str,
    key: &str,
    v: &EnvironmentValue,
) -> Result<(), SqliteStorageError> {
    let value = if v.secret {
        secrets::seal(v.value.clone())?
    } else {
        v.value.clone()
    };
    one(tx.prepare_cached(
        "INSERT INTO environment_variables(environment_id,key,value,enabled,secret)
         SELECT ?1,?2,?3,?4,?5 WHERE EXISTS(SELECT 1 FROM environments WHERE id=?1 AND workspace_id=?6)
         ON CONFLICT(environment_id,key) DO UPDATE SET value=excluded.value,enabled=excluded.enabled,secret=excluded.secret"
    )?.execute(params![env,key,value,v.enabled,v.secret,ws])?)
}

fn select(tx: &Transaction<'_>, ws: &str, id: Option<Uuid>) -> Result<(), SqliteStorageError> {
    one(tx.execute(
        "UPDATE workspaces SET active_environment_id=?2 WHERE id=?1 AND
         (?2 IS NULL OR EXISTS(SELECT 1 FROM environments WHERE id=?2 AND workspace_id=?1))",
        params![ws, id.map(|i| i.to_string())],
    )?)
}

fn apply(tx: &Transaction<'_>, ws: &str, edit: &WorkspaceEdit) -> Result<(), SqliteStorageError> {
    use WorkspaceEdit::*;
    match edit {
        AddFolder { id, parent, name } => add_folder(tx, ws, *id, *parent, name)?,
        RenameFolder(id, name) => one(tx.execute(
            "UPDATE collections SET name=?1 WHERE workspace_id=?2 AND id=?3",
            params![name, ws, id.to_string()],
        )?)?,
        MoveFolder(id, parent) => {
            let parent = parent.map(|i| i.to_string());
            // Walk the destination's ancestors inside the write transaction to reject cycles.
            one(tx.execute(
                "WITH RECURSIVE ancestors(id,parent_id) AS (
                    SELECT id,parent_id FROM collections WHERE id=?3 AND workspace_id=?1
                    UNION SELECT c.id,c.parent_id FROM collections c JOIN ancestors a
                      ON c.id=a.parent_id WHERE c.workspace_id=?1)
                 UPDATE collections SET parent_id=?3, position=COALESCE((SELECT MAX(position)+1
                   FROM collections WHERE workspace_id=?1 AND parent_id IS ?3),0)
                 WHERE workspace_id=?1 AND id=?2 AND (?3 IS NULL OR EXISTS(SELECT 1 FROM ancestors))
                   AND NOT EXISTS(SELECT 1 FROM ancestors WHERE id=?2)",
                params![ws, id.to_string(), parent],
            )?)?;
        }
        DeleteEmptyFolder(id) => one(tx.execute(
            "DELETE FROM collections WHERE workspace_id=?1 AND id=?2
             AND NOT EXISTS(SELECT 1 FROM collections WHERE parent_id=?2)
             AND NOT EXISTS(SELECT 1 FROM requests WHERE collection_id=?2)",
            params![ws, id.to_string()],
        )?)?,
        AddRequest {
            folder,
            create_folder,
            request,
        } => {
            if *create_folder {
                add_folder(tx, ws, *folder, None, "Requests")?;
            }
            let col = folder.to_string();
            let position: i64 = tx
                .query_row(
                    "SELECT COALESCE((SELECT MAX(position)+1 FROM requests
                 WHERE workspace_id=?1 AND collection_id=?2),0)
                 FROM collections WHERE workspace_id=?1 AND id=?2",
                    params![ws, col],
                    |row| row.get(0),
                )
                .optional()?
                .ok_or_else(stale)?;
            let mut statement = tx.prepare_cached(INSERT_REQUEST)?;
            insert_request(&mut statement, ws, &col, position, request)?;
        }
        DeleteRequest { folder, request } => one(tx.execute(
            "DELETE FROM requests WHERE workspace_id=?1 AND collection_id=?2 AND id=?3",
            params![ws, folder.to_string(), request.to_string()],
        )?)?,
        SelectEnvironment(id) => select(tx, ws, *id)?,
        SaveEnvironment(environment) => {
            let id = environment.id.to_string();
            one(tx.execute(
                "INSERT INTO environments(id,workspace_id,name,position)
                 VALUES(?1,?2,?3,(SELECT COALESCE(MAX(position)+1,0) FROM environments WHERE workspace_id=?2))
                 ON CONFLICT(id) DO UPDATE SET name=excluded.name WHERE environments.workspace_id=?2",
                params![id,ws,environment.name])?)?;
            tx.execute(
                "DELETE FROM environment_variables WHERE environment_id=?1",
                [&id],
            )?;
            for (key, value) in &environment.variables {
                put_variable(tx, ws, &id, key, value)?;
            }
            select(tx, ws, Some(environment.id))?;
        }
        SetVariable(id, key, v) => put_variable(tx, ws, &id.to_string(), key, v)?,
    }
    one(tx.execute(
        "UPDATE workspaces SET updated_at=?1 WHERE id=?2",
        params![now_unix_ms(), ws],
    )?)
}

impl SqliteWorkspaceRepository {
    pub async fn edit_workspace(
        &self,
        workspace: Uuid,
        edit: WorkspaceEdit,
    ) -> Result<WorkspaceEdit, StorageError> {
        self.run_blocking(move |conn| {
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            apply(&tx, &workspace.to_string(), &edit)?;
            tx.commit()?;
            Ok(edit)
        })
        .await
    }
}

#[cfg(test)]
mod tests;
