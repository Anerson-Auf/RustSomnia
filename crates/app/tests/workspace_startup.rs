use insomnia_app::bootstrap::AppContainer;
use insomnia_application::ports::WorkspaceRepository;
use insomnia_domain::{Collection, Workspace};
use insomnia_ui::bridge::AppServices;
use uuid::Uuid;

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
