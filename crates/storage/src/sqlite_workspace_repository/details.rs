use super::*;
use insomnia_domain::Headers;

impl SqliteWorkspaceRepository {
    pub async fn workspace_index(
        &self,
        id: Uuid,
        open: Vec<Uuid>,
    ) -> Result<Workspace, StorageError> {
        self.run_blocking(move |conn| {
            let mut ws = load_workspace_by_id(conn, id, true)?.ok_or_else(stale)?;
            let ids: std::collections::HashSet<_> = open
                .into_iter()
                .filter(|i| ws.unloaded.contains(i))
                .collect();
            if !ids.is_empty() {
                let rows = read(
                    conn,
                    Some(&id.to_string()),
                    false,
                    Some(ids.iter().copied().collect()),
                )?;
                if rows.len() != ids.len() || !ws.install_details(rows) {
                    return Err(stale());
                }
            }
            Ok(ws)
        })
        .await
    }

    pub async fn request_details(
        &self,
        workspace: Uuid,
        ids: Vec<Uuid>,
    ) -> Result<Vec<(Uuid, Request)>, StorageError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        self.run_blocking(move |conn| {
            let n = ids.len();
            let rows = read(conn, Some(&workspace.to_string()), false, Some(ids))?;
            if rows.len() != n {
                return Err(stale());
            }
            Ok(rows)
        })
        .await
    }
}

fn stale() -> SqliteStorageError {
    SqliteStorageError::Corrupted("Request selection changed. Reopen the workspace".into())
}

pub(super) fn read(
    conn: &Connection,
    workspace: Option<&str>,
    outline: bool,
    ids: Option<Vec<Uuid>>,
) -> Result<Vec<(Uuid, Request)>, SqliteStorageError> {
    // The outline SELECT must not fetch overflow pages for bodies or protected fields.
    let mut sql = String::from("SELECT id,collection_id,name,method,url");
    if !outline {
        sql.push_str(",headers_json,query_json,body_json,auth_json");
    }
    sql.push_str(" FROM requests");
    if workspace.is_some() {
        sql.push_str(" WHERE workspace_id=?1");
    }
    if ids.is_some() {
        sql.push_str(" AND id IN (SELECT value FROM json_each(?2))");
    } else {
        sql.push_str(" ORDER BY position ASC");
    }
    let mut statement = conn.prepare_cached(&sql)?;
    let selection = ids
        .map(|v| serde_json::to_string(&v.into_iter().map(|id| id.to_string()).collect::<Vec<_>>()))
        .transpose()?;
    let mut rows = match (workspace, selection) {
        (Some(ws), Some(list)) => statement.query(params![ws, list])?,
        (Some(ws), None) => statement.query([ws])?,
        (None, _) => statement.query([])?,
    };
    let mut result = Vec::new();
    while let Some(row) = rows.next()? {
        let id = parse_uuid(
            row.get_ref(0)?.as_str().map_err(|_| stale())?,
            "requests.id",
        )?;
        let folder = parse_uuid(
            row.get_ref(1)?.as_str().map_err(|_| stale())?,
            "requests.collection_id",
        )?;
        let method =
            str_to_method(&row.get::<_, String>(3)?).map_err(SqliteStorageError::Corrupted)?;
        let mut r = Request {
            id,
            name: row.get(2)?,
            method,
            url: row.get(4)?,
            headers: Headers {
                entries: Vec::new(),
            },
            query: Vec::new(),
            body: None,
            auth: None,
        };
        if !outline {
            r.headers = deserialize_headers(&secrets::open(row.get(5)?)?)?;
            r.query = deserialize_query(&row.get::<_, String>(6)?)?;
            r.body = deserialize_body(row.get::<_, Option<String>>(7)?.as_deref())?;
            r.auth = deserialize_auth(
                row.get::<_, Option<String>>(8)?
                    .map(secrets::open)
                    .transpose()?
                    .as_deref(),
            )?;
        }
        result.push((folder, r));
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use insomnia_domain::{Body, SomniaMethod};

    fn sample(n: usize) -> Workspace {
        let mut ws = Workspace::new("Library");
        let mut folder = insomnia_domain::Collection::new("Requests");
        for i in 0..n {
            folder.requests.push(Request {
                name: format!("Request {i}"),
                id: Uuid::new_v4(),
                method: SomniaMethod::Post,
                url: "https://example.test/".into(),
                headers: Headers { entries: vec![] },
                query: Vec::new(),
                body: Some(Body::Raw("x".repeat(32768))),
                auth: None,
            });
        }
        ws.collections.push(folder);
        ws
    }

    #[tokio::test]
    async fn damaged_body_is_isolated_until_selected() {
        let repo = SqliteWorkspaceRepository::open_in_memory().unwrap();
        let ws = sample(2);
        let id = ws.collections[0].requests[1].id;
        repo.save(&ws).await.unwrap();
        repo.conn
            .lock()
            .unwrap()
            .execute(
                "UPDATE requests SET body_json='{' WHERE id=?1",
                [id.to_string()],
            )
            .unwrap();
        let view = repo
            .workspace_index(ws.id, vec![ws.collections[0].requests[0].id])
            .await
            .unwrap();
        assert_eq!(view.unloaded.len(), 1);
        assert!(repo.request_details(ws.id, vec![id]).await.is_err());
        assert!(repo.save(&view).await.is_err());
    }

    #[tokio::test]
    #[ignore = "timing comparison"]
    async fn time_request_outline() {
        let repo = SqliteWorkspaceRepository::open_in_memory().unwrap();
        let ws = sample(1000);
        repo.save(&ws).await.unwrap();
        let mut times = [Vec::new(), Vec::new()];
        for i in 0..6 {
            for j in 0..2 {
                let mode = (i + j) % 2;
                let start = std::time::Instant::now();
                let view = if mode == 0 {
                    repo.find_by_id(ws.id).await.unwrap().unwrap()
                } else {
                    repo.workspace_index(ws.id, vec![ws.collections[0].requests[0].id])
                        .await
                        .unwrap()
                };
                let elapsed = start.elapsed();
                assert_eq!(
                    view.collections[0]
                        .requests
                        .iter()
                        .filter(|r| r.body.is_some())
                        .count(),
                    if mode == 0 { 1000 } else { 1 }
                );
                if i > 0 {
                    times[mode].push(elapsed);
                }
            }
        }
        for (name, t) in ["full", "one tab"].into_iter().zip(&mut times) {
            t.sort();
            println!("{name} median {:?}", t[2]);
        }
    }
}
