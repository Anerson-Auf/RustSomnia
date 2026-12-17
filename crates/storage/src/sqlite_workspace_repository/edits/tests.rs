use super::super::request_moves::request;
use super::*;
use WorkspaceEdit::*;

#[tokio::test]
async fn folder_changes_keep_payloads_and_reject_stale_destinations() {
    let db = SqliteWorkspaceRepository::open_in_memory().unwrap();
    let mut ws = Workspace::new("Store");
    let other = Workspace::new("Other");
    let mut root = Collection::new("Root");
    let a = root.id;
    let b = Uuid::new_v4();
    root.requests.push(request("protected"));
    ws.collections.push(root);
    db.save(&ws).await.unwrap();
    db.save(&other).await.unwrap();
    db.conn.lock().unwrap().execute_batch(
        "CREATE TRIGGER keep_data BEFORE DELETE ON requests BEGIN SELECT RAISE(ABORT,'rewritten'); END;
         CREATE TRIGGER keep_bytes BEFORE UPDATE ON requests BEGIN SELECT RAISE(ABORT,'rewritten'); END;"
    ).unwrap();
    db.edit_workspace(
        ws.id,
        AddFolder {
            id: b,
            parent: Some(a),
            name: "B".into(),
        },
    )
    .await
    .unwrap();
    db.edit_workspace(ws.id, RenameFolder(a, "Orders".into()))
        .await
        .unwrap();
    assert!(
        db.edit_workspace(other.id, RenameFolder(a, "Wrong".into()))
            .await
            .is_err()
    );
    assert!(
        db.edit_workspace(ws.id, MoveFolder(a, Some(b)))
            .await
            .is_err()
    );
    assert!(
        db.edit_workspace(ws.id, MoveFolder(a, Some(Uuid::new_v4())))
            .await
            .is_err()
    );
    assert!(
        db.edit_workspace(ws.id, DeleteEmptyFolder(a))
            .await
            .is_err()
    );
    db.edit_workspace(ws.id, MoveFolder(b, None)).await.unwrap();
    db.edit_workspace(ws.id, MoveFolder(a, Some(b)))
        .await
        .unwrap();
    assert!(
        db.edit_workspace(ws.id, DeleteEmptyFolder(b))
            .await
            .is_err()
    );
    let saved = db.find_by_id(ws.id).await.unwrap().unwrap();
    assert_eq!(saved.collections.len(), 1);
    let nested = &saved.collections[0].collections[0];
    assert_eq!(nested.name, "Orders");
    assert_eq!(nested.requests[0].name, "protected");
    db.edit_workspace(ws.id, MoveFolder(a, None)).await.unwrap();
    db.edit_workspace(ws.id, DeleteEmptyFolder(b))
        .await
        .unwrap();
    assert!(
        db.edit_workspace(ws.id, DeleteEmptyFolder(b))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn first_save_is_atomic_and_append_survives_position_gaps() {
    let db = SqliteWorkspaceRepository::open_in_memory().unwrap();
    let ws = Workspace::new("Store");
    db.save(&ws).await.unwrap();
    let folder = Uuid::new_v4();
    let a = request("a");
    let id = a.id;
    let add = |folder, create_folder, request| AddRequest {
        folder,
        create_folder,
        request: Box::new(request),
    };
    db.edit_workspace(ws.id, add(folder, true, a.clone()))
        .await
        .unwrap();
    assert!(
        db.edit_workspace(ws.id, add(Uuid::new_v4(), true, a))
            .await
            .is_err()
    );
    db.edit_workspace(ws.id, add(folder, false, request("b")))
        .await
        .unwrap();
    db.edit_workspace(
        ws.id,
        DeleteRequest {
            folder,
            request: id,
        },
    )
    .await
    .unwrap();
    db.edit_workspace(ws.id, add(folder, false, request("c")))
        .await
        .unwrap();
    let saved = db.find_by_id(ws.id).await.unwrap().unwrap();
    assert_eq!(saved.collections.len(), 1);
    assert_eq!(
        saved.collections[0]
            .requests
            .iter()
            .map(|r| r.name.as_str())
            .collect::<Vec<_>>(),
        ["b", "c"]
    );
}

#[tokio::test]
async fn environments_and_captures_are_scoped_and_sealed() {
    let db = SqliteWorkspaceRepository::open_in_memory().unwrap();
    let ws = Workspace::new("Store");
    let other = Workspace::new("Other");
    for w in [&ws, &other] {
        db.save(w).await.unwrap();
    }
    let mut env = Environment::new("Test");
    let value = |s: &str| EnvironmentValue {
        value: s.into(),
        enabled: true,
        secret: true,
    };
    env.variables.insert("id".into(), value("old"));
    let id = env.id;
    db.edit_workspace(ws.id, SaveEnvironment(env.clone()))
        .await
        .unwrap();
    assert!(
        db.edit_workspace(other.id, SaveEnvironment(env))
            .await
            .is_err()
    );
    assert!(
        db.edit_workspace(other.id, SelectEnvironment(Some(id)))
            .await
            .is_err()
    );
    assert!(
        db.edit_workspace(other.id, SetVariable(id, "id".into(), value("foreign")))
            .await
            .is_err()
    );
    db.edit_workspace(ws.id, SetVariable(id, "id".into(), value("sample")))
        .await
        .unwrap();
    let loaded = db.find_by_id(ws.id).await.unwrap().unwrap();
    assert_eq!(loaded.active_environment, Some(id));
    assert_eq!(loaded.environments[0].variables["id"].value, "sample");
    #[cfg(windows)]
    assert_ne!(
        db.conn
            .lock()
            .unwrap()
            .query_row("SELECT value FROM environment_variables", [], |row| row
                .get::<_, String>(
                0
            ))
            .unwrap(),
        "sample"
    );
    db.edit_workspace(ws.id, SelectEnvironment(None))
        .await
        .unwrap();
    assert!(
        db.find_by_id(ws.id)
            .await
            .unwrap()
            .unwrap()
            .active_environment
            .is_none()
    );
}
