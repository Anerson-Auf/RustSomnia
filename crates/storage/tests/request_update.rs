use insomnia_application::ports::WorkspaceRepository;
use insomnia_domain::{Body, Collection, Headers, Request, SomniaMethod, Workspace};
use insomnia_storage::SqliteWorkspaceRepository;
use uuid::Uuid;

#[tokio::test]
async fn saving_two_requests_keeps_both_edits_and_rejects_wrong_parent() {
    let repo = SqliteWorkspaceRepository::open_in_memory().unwrap();
    let mut ws = Workspace::new("Development");
    let mut folder = Collection::new("API");
    let id = folder.id;
    let mut a = Request {
        id: Uuid::new_v4(),
        method: SomniaMethod::Get,
        name: "a".into(),
        url: "https://example.test/".into(),
        headers: Headers { entries: vec![] },
        query: vec![],
        body: None,
        auth: None,
    };
    let mut b = a.clone();
    b.id = Uuid::new_v4();
    b.name = "b".into();
    folder.requests.extend([a.clone(), b.clone()]);
    ws.collections.push(folder);
    repo.save(&ws).await.unwrap();
    a.name = "new a".into();
    b.body = Some(Body::Raw("new b".into()));
    let (left, right) = tokio::join!(
        repo.update_request(ws.id, id, a.clone()),
        repo.update_request(ws.id, id, b)
    );
    left.unwrap();
    right.unwrap();
    a.name = "wrong".into();
    assert!(repo.update_request(ws.id, Uuid::new_v4(), a).await.is_err());
    let saved = repo.find_by_id(ws.id).await.unwrap().unwrap();
    let requests = &saved.collections[0].requests;
    assert_eq!(requests[0].name, "new a");
    assert!(matches!(&requests[1].body,Some(Body::Raw(s)) if s=="new b"));
}
