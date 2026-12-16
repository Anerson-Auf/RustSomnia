use std::path::PathBuf;

use insomnia_application::{
    ports::WorkspaceRepository,
    use_cases::{
        CreateCollection, CreateNestedCollection, CreateRequest, CreateWorkspace, DeleteCollection,
        DeleteRequest, GetWorkspaces, MoveRequest, RenameCollection, RenameWorkspace,
        UpdateRequest,
    },
};
use insomnia_domain::{
    ApiKeyLocation, Auth, Body, Environment, EnvironmentValue, FormField, Header, Headers,
    MultipartField, MultipartValue, QueryParam, Request, SomniaMethod, Workspace,
};
use insomnia_storage::SqliteWorkspaceRepository;
use uuid::Uuid;

#[tokio::test]
async fn persists_full_workspace_tree_roundtrip() {
    let repo = SqliteWorkspaceRepository::open_in_memory().unwrap();

    let mut ws = Workspace::new("Backend API");

    let mut env = Environment::new("Staging");
    env.variables.insert(
        "base_url".into(),
        EnvironmentValue {
            value: "https://staging.example.com".into(),
            enabled: true,
            secret: false,
        },
    );
    env.variables.insert(
        "api_token".into(),
        EnvironmentValue {
            value: "super-secret".into(),
            enabled: true,
            secret: true,
        },
    );
    ws.active_environment = Some(env.id);
    ws.environments.push(env);

    repo.save(&ws).await.unwrap();

    let root = CreateCollection::new(repo.clone())
        .execute(ws.id, "Users")
        .await
        .unwrap();
    let nested = CreateNestedCollection::new(repo.clone())
        .execute(ws.id, root.id, "Profile")
        .await
        .unwrap();

    let req = Request {
        id: Uuid::new_v4(),
        name: "Upload Avatar".into(),
        method: SomniaMethod::Post,
        url: "{{base_url}}/users/avatar".into(),
        headers: Headers {
            entries: vec![Header {
                name: "X-Trace".into(),
                value: "123".into(),
                enabled: true,
            }],
        },
        query: vec![QueryParam {
            name: "version".into(),
            value: "2".into(),
            enabled: true,
        }],
        body: Some(Body::Multipart(vec![
            MultipartField {
                name: "title".into(),
                value: MultipartValue::Text("avatar".into()),
                enabled: true,
            },
            MultipartField {
                name: "file".into(),
                value: MultipartValue::File(PathBuf::from("avatar.png")),
                enabled: false,
            },
        ])),
        auth: Some(Auth::ApiKey {
            key: "X-API-Key".into(),
            value: "{{api_token}}".into(),
            location: ApiKeyLocation::Header,
        }),
    };

    CreateRequest::new(repo.clone())
        .execute(ws.id, nested.id, req.clone())
        .await
        .unwrap();

    let loaded = repo.find_by_id(ws.id).await.unwrap().unwrap();
    assert_eq!(loaded.name, "Backend API");
    assert_eq!(loaded.active_environment, ws.active_environment);
    assert_eq!(loaded.environments.len(), 1);
    assert_eq!(
        loaded.environments[0].variables["api_token"].value,
        "super-secret"
    );
    assert!(loaded.environments[0].variables["api_token"].secret);

    assert_eq!(loaded.collections.len(), 1);
    assert_eq!(loaded.collections[0].name, "Users");
    assert_eq!(loaded.collections[0].collections.len(), 1);
    assert_eq!(loaded.collections[0].collections[0].name, "Profile");

    let saved_req = &loaded.collections[0].collections[0].requests[0];
    assert_eq!(saved_req.id, req.id);
    assert_eq!(saved_req.method, SomniaMethod::Post);
    assert_eq!(saved_req.headers.entries.len(), 1);
    assert_eq!(saved_req.query.len(), 1);
}

#[tokio::test]
async fn works_with_all_application_use_cases() {
    let repo = SqliteWorkspaceRepository::open_in_memory().unwrap();

    let ws = CreateWorkspace::new(repo.clone())
        .execute("Initial")
        .await
        .unwrap();
    RenameWorkspace::new(repo.clone())
        .execute(ws.id, "Renamed")
        .await
        .unwrap();

    let c1 = CreateCollection::new(repo.clone())
        .execute(ws.id, "Auth")
        .await
        .unwrap();
    let c2 = CreateCollection::new(repo.clone())
        .execute(ws.id, "Billing")
        .await
        .unwrap();

    RenameCollection::new(repo.clone())
        .execute(ws.id, c1.id, "Authentication")
        .await
        .unwrap();

    let mut req = Request {
        id: Uuid::new_v4(),
        name: "Login".into(),
        method: SomniaMethod::Post,
        url: "https://example.com/login".into(),
        headers: Headers { entries: vec![] },
        query: vec![],
        body: Some(Body::Form(vec![FormField {
            name: "user".into(),
            value: "admin".into(),
            enabled: true,
        }])),
        auth: None,
    };
    let req_id = req.id;

    CreateRequest::new(repo.clone())
        .execute(ws.id, c1.id, req.clone())
        .await
        .unwrap();

    req.name = "Login v2".into();
    UpdateRequest::new(repo.clone())
        .execute(ws.id, c1.id, req)
        .await
        .unwrap();

    MoveRequest::new(repo.clone())
        .execute(ws.id, c1.id, c2.id, req_id)
        .await
        .unwrap();

    DeleteRequest::new(repo.clone())
        .execute(ws.id, c2.id, req_id)
        .await
        .unwrap();

    DeleteCollection::new(repo.clone())
        .execute(ws.id, c1.id)
        .await
        .unwrap();

    let all = GetWorkspaces::new(repo.clone()).execute().await.unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].name, "Renamed");
    assert_eq!(all[0].collections.len(), 1);
    assert_eq!(all[0].collections[0].id, c2.id);
    assert!(all[0].collections[0].requests.is_empty());

    repo.maintenance().await.unwrap();
}
