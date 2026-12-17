use insomnia_app::bootstrap::AppContainer;
use insomnia_application::ports::WorkspaceRepository;
use insomnia_domain::{Collection, Workspace};
use insomnia_ui::bridge::AppServices;
use uuid::Uuid;

#[tokio::test]
async fn details_are_loaded_only_for_open_tabs_or_selected_requests() {
    use insomnia_domain::{Auth, Body, Header, Headers, QueryParam, Request, SomniaMethod};
    let app = AppContainer::in_memory().unwrap();
    let mut ws = Workspace::new("Library");
    let mut folder = Collection::new("Examples");
    let mut ids = Vec::new();
    for i in 0..3 {
        let id = Uuid::new_v4();
        ids.push(id);
        folder.requests.push(Request {
            id,
            name: i.to_string(),
            method: SomniaMethod::Post,
            url: format!("https://example.test/{i}"),
            headers: Headers {
                entries: vec![Header {
                    name: "X-Test".into(),
                    value: i.to_string(),
                    enabled: true,
                }],
            },
            query: vec![QueryParam {
                name: "q".into(),
                value: "ok".into(),
                enabled: true,
            }],
            auth: Some(Auth::Bearer {
                token: "fixture".into(),
            }),
            body: Some(Body::Raw("x".repeat(131072))),
        });
    }
    ws.collections.push(folder);
    app.storage.save(&ws).await.unwrap();
    let mut active = app
        .resume(Some(ws.id), vec![ids[0], ids[0], Uuid::new_v4()])
        .await
        .unwrap()
        .active;
    assert_eq!(active.unloaded.len(), 2);
    let list = &active.collections[0].requests;
    assert!(list[0].auth.is_some() && list[0].body.is_some());
    assert_eq!(list[1].url, "https://example.test/1");
    assert!(
        list[1].headers.entries.is_empty()
            && list[1].body.is_none()
            && list[1].auth.is_none()
            && list[1].query.is_empty()
    );
    assert!(app.storage.save(&active).await.is_err());
    assert!(
        app.request_details(Uuid::new_v4(), ids.clone())
            .await
            .is_err()
    );
    assert!(
        app.request_details(ws.id, vec![ids[1], Uuid::new_v4()])
            .await
            .is_err()
    );
    let mut rows = app.request_details(ws.id, ids[1..].to_vec()).await.unwrap();
    rows[0].0 = Uuid::new_v4();
    assert!(!active.install_details(rows));
    assert_eq!(active.unloaded.len(), 2);
    assert!(active.install_details(app.request_details(ws.id, ids[1..].to_vec()).await.unwrap()));
    assert!(active.unloaded.is_empty());
    app.storage.save(&active).await.unwrap();
    let full = app.load_workspace(ws.id).await.unwrap();
    for (i, r) in full.collections[0].requests.iter().enumerate() {
        assert_eq!(r.headers.entries[0].value, i.to_string());
        assert_eq!(r.query[0].value, "ok");
        assert!(matches!(&r.body,Some(Body::Raw(s)) if s.len()==131072));
        assert!(matches!(&r.auth,Some(Auth::Bearer{token}) if token=="fixture"));
    }
}

#[tokio::test]
async fn bulk_reads_preserve_unopened_templates_across_an_edit() {
    use insomnia_domain::{Body, Headers, Request, SomniaMethod};
    let app = AppContainer::in_memory().unwrap();
    let mut ws = Workspace::new("Export");
    let mut folder = Collection::new("Orders");
    for i in 0..5 {
        folder.requests.push(Request {
            id: Uuid::new_v4(),
            name: i.to_string(),
            method: SomniaMethod::Post,
            url: "https://example.test/".into(),
            headers: Headers { entries: vec![] },
            body: Some(Body::Raw(format!("body-{i}"))),
            query: vec![],
            auth: None,
        });
    }
    let folder_id = folder.id;
    let first = folder.requests[0].id;
    ws.collections.push(folder);
    app.storage.save(&ws).await.unwrap();
    let mut view = app.workspace_index(ws.id, vec![first]).await.unwrap();
    let edited = &mut view.collections[0].requests[0];
    edited.body = Some(Body::Raw("edited".into()));
    app.storage
        .update_request(ws.id, folder_id, edited.clone())
        .await
        .unwrap();
    let ids = view.unloaded.iter().copied().collect();
    let rows = app.request_details(view.id, ids).await.unwrap();
    assert!(view.install_details(rows));
    assert!(view.unloaded.is_empty());
    let saved = app.load_workspace(ws.id).await.unwrap();
    assert_eq!(
        serde_json::to_vec(&view.collections).unwrap(),
        serde_json::to_vec(&saved.collections).unwrap()
    );
}

#[tokio::test]
async fn startup_creates_once_and_resumes_the_requested_workspace() {
    let app = AppContainer::in_memory().unwrap();
    let first = app.startup(None).await.unwrap();
    assert_eq!(first.active.name, "Default Workspace");
    assert_eq!(first.directory.len(), 1);
    let id = first.active.id;
    assert_eq!(
        app.startup(Some(Uuid::new_v4())).await.unwrap().active.id,
        id
    );
    let mut second = Workspace::new("Second");
    second.collections.push(Collection::new("Orders"));
    app.storage.save(&second).await.unwrap();
    let loaded = app.startup(Some(second.id)).await.unwrap();
    assert_eq!(loaded.directory.len(), 2);
    assert_eq!(loaded.active.collections[0].name, "Orders");
    assert_eq!(
        app.load_workspace(id).await.unwrap().name,
        first.active.name
    );
    assert!(app.load_workspace(Uuid::new_v4()).await.is_err());
    let fallback = app.startup(Some(Uuid::new_v4())).await.unwrap();
    assert_eq!(fallback.active.id, fallback.directory[0].id);
}
