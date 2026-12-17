use super::*;
use insomnia_application::use_cases::MoveRequest;
use insomnia_domain::{Body, Headers, SomniaMethod};

pub(super) fn request(name: &str) -> Request {
    Request {
        id: Uuid::new_v4(),
        name: name.into(),
        method: SomniaMethod::Post,
        url: "https://example.test/".into(),
        headers: Headers { entries: vec![] },
        query: vec![],
        body: Some(Body::Raw(name.into())),
        auth: None,
    }
}

#[tokio::test]
async fn appends_in_order_without_rewriting_requests() {
    let repo = SqliteWorkspaceRepository::open_in_memory().unwrap();
    let mut ws = Workspace::new("Store");
    let mut root = Collection::new("Orders");
    let mut child = Collection::new("Archive");
    let (a, b, c) = (request("a"), request("b"), request("c"));
    let (source, target, first, second, third) = (root.id, child.id, a.id, b.id, c.id);
    root.requests.extend([a, b]);
    child.requests.push(c);
    root.collections.push(child);
    ws.collections.push(root);
    repo.save(&ws).await.unwrap();

    repo.conn
        .lock()
        .unwrap()
        .execute_batch(
            "UPDATE workspaces SET updated_at = 0;
             CREATE UNIQUE INDEX unique_positions ON requests(collection_id, position);
             CREATE TRIGGER keep_requests BEFORE DELETE ON requests
             BEGIN SELECT RAISE(ABORT, 'unexpected delete'); END;
             CREATE TRIGGER keep_payload BEFORE UPDATE OF headers_json, body_json, auth_json ON requests
             BEGIN SELECT RAISE(ABORT, 'unexpected payload update'); END;",
        )
        .unwrap();

    let mover = MoveRequest::new(repo.clone());
    mover.execute(ws.id, source, target, first).await.unwrap();
    assert!(mover.execute(ws.id, source, target, first).await.is_err());
    // The source has a gap at position zero. Returning a request must append after b.
    mover.execute(ws.id, target, source, third).await.unwrap();
    mover.execute(ws.id, source, source, second).await.unwrap();

    let loaded = repo.find_by_id(ws.id).await.unwrap().unwrap();
    let root = &loaded.collections[0];
    assert_eq!(root.requests.len(), 2);
    assert_eq!(root.requests[0].id, third);
    assert_eq!(root.requests[1].id, second);
    let archived = &root.collections[0].requests;
    assert_eq!(archived.len(), 1);
    assert_eq!(archived[0].id, first);
    assert!(matches!(&archived[0].body, Some(Body::Raw(s)) if s == "a"));
    let updated: i64 = repo
        .conn
        .lock()
        .unwrap()
        .query_row("SELECT updated_at FROM workspaces", [], |row| row.get(0))
        .unwrap();
    assert!(updated > 0);
}

#[tokio::test]
async fn inserts_before_a_sibling_and_rejects_stale_drops() {
    let repo = SqliteWorkspaceRepository::open_in_memory().unwrap();
    let mut ws = Workspace::new("Store");
    let mut source = Collection::new("Orders");
    let mut target = Collection::new("Archive");
    let [a, b, c] = ["a", "b", "c"].map(request);
    let mut placement = RequestPlacement {
        workspace: ws.id,
        request: a.id,
        source: source.id,
        target: target.id,
        before: Some(b.id),
    };
    let last = c.id;
    source.requests.push(a);
    target.requests.extend([b, c]);
    ws.collections.extend([source, target]);
    repo.save(&ws).await.unwrap();

    repo.move_request(placement).await.unwrap();
    assert!(repo.move_request(placement).await.is_err());
    placement.source = placement.target;
    placement.before = Some(Uuid::new_v4());
    assert!(repo.move_request(placement).await.is_err());
    placement.before = Some(last);
    repo.move_request(placement).await.unwrap();

    let loaded = repo.find_by_id(ws.id).await.unwrap().unwrap();
    assert!(loaded.collections[0].requests.is_empty());
    let names: Vec<_> = loaded.collections[1]
        .requests
        .iter()
        .map(|r| r.name.as_str())
        .collect();
    assert_eq!(names, ["b", "a", "c"]);
}

#[tokio::test]
async fn rejects_stale_parents_and_foreign_folders_and_rolls_back_on_failure() {
    let repo = SqliteWorkspaceRepository::open_in_memory().unwrap();
    let mut ws = Workspace::new("Store");
    let mut other = Workspace::new("Other");
    let mut root = Collection::new("Orders");
    let mut child = Collection::new("Archive");
    let foreign = Collection::new("Foreign");
    let item = request("a");
    let (parent, source, outside, id) = (root.id, child.id, foreign.id, item.id);
    child.requests.push(item);
    root.collections.push(child);
    ws.collections.push(root);
    other.collections.push(foreign);
    repo.save(&ws).await.unwrap();
    repo.save(&other).await.unwrap();
    let mover = MoveRequest::new(repo.clone());
    for (workspace, from, to) in [
        (ws.id, parent, parent),
        (ws.id, source, outside),
        (other.id, source, outside),
        (ws.id, source, Uuid::new_v4()),
    ] {
        assert!(mover.execute(workspace, from, to, id).await.is_err());
    }
    repo.conn
        .lock()
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER fail_timestamp BEFORE UPDATE OF updated_at ON workspaces
             BEGIN SELECT RAISE(ABORT, 'timestamp rejected'); END;",
        )
        .unwrap();
    let error = mover.execute(ws.id, source, parent, id).await.unwrap_err();
    assert!(error.to_string().contains("timestamp rejected"));
    let saved = repo.find_by_id(ws.id).await.unwrap().unwrap();
    assert!(saved.collections[0].requests.is_empty());
    assert_eq!(saved.collections[0].collections[0].requests[0].id, id);
}
