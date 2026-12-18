use insomnia_ui::bridge::{SessionScope, StreamChannels};
use std::path::{Path, PathBuf};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use insomnia_ui::bridge::{AppServices, ApplyUpdate, BoxFuture, UpdateProgress};
use uuid::Uuid;

use insomnia_application::{
    contracts::{ExecutionResponse, StorageError},
    ports::{RequestPlacement, WorkspaceRepository},
    use_cases::{
        CreateCollection, CreateNestedCollection, CreateRequest, CreateWorkspace, DeleteCollection,
        DeleteRequest, DeleteWorkspace, ExecuteRequest, ExecuteRequestError, GetWorkspaces,
        MoveRequest, RenameCollection, RenameWorkspace, UpdateRequest,
    },
};
use insomnia_domain::{Collection, Environment, Request, Workspace};
use insomnia_protocol_http::HttpExecutorAdapter;
use insomnia_request_engine::RequestEngine;
use insomnia_storage::{SqliteStorageError, SqliteWorkspaceRepository};

mod profiles;

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn script_sessions_never_share_or_publish_cookies() {
        let app = AppContainer::in_memory().unwrap();
        let first = app.temporary_http();
        let next = app.temporary_http();
        let origin = "https://example.test";
        let args = json!([{"key":"sample","value":"1","domain":"example.test","path":"/"}]);
        assert!(app.script_cookies(origin, "putCookie", &args).is_err());
        first.script_cookies(origin, "putCookie", &args).unwrap();
        assert_eq!(
            first
                .script_cookies(origin, "getAllCookies", &json!([]))
                .unwrap()[0]["value"],
            "1"
        );
        assert_eq!(
            next.script_cookies(origin, "getAllCookies", &json!([]))
                .unwrap(),
            json!([])
        );
        assert!(app.sessions.lock().unwrap().is_empty());
    }
}

pub struct AppContainer {
    pub storage: SqliteWorkspaceRepository,
    pub http_executor: HttpExecutorAdapter,
    sessions: Mutex<HashMap<SessionScope, Arc<RequestEngine>>>,
    profiles: profiles::Clients,
    temporary: Option<Arc<RequestEngine>>,
}

impl AppContainer {
    fn session(&self, scope: SessionScope) -> Arc<RequestEngine> {
        if let Some(engine) = &self.temporary {
            return engine.clone();
        }
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions
            .entry(scope)
            .or_insert_with(|| {
                let engine = RequestEngine::new();
                #[cfg(windows)]
                {
                    let key = format!(
                        "cookies-v1/{}/{}",
                        scope.0,
                        scope.1.map(|id| id.to_string()).unwrap_or_default()
                    );
                    let db = self.storage.clone();
                    if let Ok(data) = db.read_local(&key) {
                        engine.cookies().persist(data.as_deref(), move |json| {
                            if let Err(e) = db.write_local(&key, json) {
                                eprintln!("Cannot persist cookies: {e}")
                            }
                        });
                    }
                }
                Arc::new(engine)
            })
            .clone()
    }

    pub fn new(db_path: impl AsRef<Path>) -> Result<Self, SqliteStorageError> {
        let storage = SqliteWorkspaceRepository::open(db_path)?;
        let engine = RequestEngine::new();
        let http_executor = HttpExecutorAdapter::new(engine);

        Ok(Self {
            storage,
            http_executor,
            sessions: Mutex::default(),
            profiles: Default::default(),
            temporary: None,
        })
    }

    pub fn in_memory() -> Result<Self, SqliteStorageError> {
        let storage = SqliteWorkspaceRepository::open_in_memory()?;
        let engine = RequestEngine::new();
        let http_executor = HttpExecutorAdapter::new(engine);

        Ok(Self {
            storage,
            http_executor,
            sessions: Mutex::default(),
            profiles: Default::default(),
            temporary: None,
        })
    }

    pub async fn startup(
        &self,
        preferred: Option<Uuid>,
    ) -> Result<insomnia_domain::WorkspaceStartup, StorageError> {
        self.resume(preferred, Vec::new()).await
    }

    pub async fn resume(
        &self,
        preferred: Option<Uuid>,
        open: Vec<Uuid>,
    ) -> Result<insomnia_domain::WorkspaceStartup, StorageError> {
        let mut directory = self.storage.workspace_directory().await?;
        let active = if let Some(row) = directory
            .iter()
            .find(|row| Some(row.id) == preferred)
            .or_else(|| directory.first())
        {
            self.storage
                .workspace_index(
                    row.id,
                    if preferred == Some(row.id) {
                        open
                    } else {
                        Vec::new()
                    },
                )
                .await?
        } else {
            let ws = self.create_workspace().execute("Default Workspace").await?;
            directory.push((&ws).into());
            ws
        };
        Ok(insomnia_domain::WorkspaceStartup { directory, active })
    }

    pub fn execute_request(&self) -> ExecuteRequest<HttpExecutorAdapter> {
        ExecuteRequest::new(self.http_executor.clone())
    }

    pub fn get_workspaces(&self) -> GetWorkspaces<SqliteWorkspaceRepository> {
        GetWorkspaces::new(self.storage.clone())
    }

    pub fn create_workspace(&self) -> CreateWorkspace<SqliteWorkspaceRepository> {
        CreateWorkspace::new(self.storage.clone())
    }

    pub fn rename_workspace(&self) -> RenameWorkspace<SqliteWorkspaceRepository> {
        RenameWorkspace::new(self.storage.clone())
    }

    pub fn delete_workspace(&self) -> DeleteWorkspace<SqliteWorkspaceRepository> {
        DeleteWorkspace::new(self.storage.clone())
    }

    pub fn create_collection(&self) -> CreateCollection<SqliteWorkspaceRepository> {
        CreateCollection::new(self.storage.clone())
    }

    pub fn create_nested_collection(&self) -> CreateNestedCollection<SqliteWorkspaceRepository> {
        CreateNestedCollection::new(self.storage.clone())
    }

    pub fn rename_collection(&self) -> RenameCollection<SqliteWorkspaceRepository> {
        RenameCollection::new(self.storage.clone())
    }

    pub fn delete_collection(&self) -> DeleteCollection<SqliteWorkspaceRepository> {
        DeleteCollection::new(self.storage.clone())
    }

    pub fn create_request(&self) -> CreateRequest<SqliteWorkspaceRepository> {
        CreateRequest::new(self.storage.clone())
    }

    pub fn update_request(&self) -> UpdateRequest<SqliteWorkspaceRepository> {
        UpdateRequest::new(self.storage.clone())
    }

    pub fn delete_request(&self) -> DeleteRequest<SqliteWorkspaceRepository> {
        DeleteRequest::new(self.storage.clone())
    }

    pub fn move_request(&self) -> MoveRequest<SqliteWorkspaceRepository> {
        MoveRequest::new(self.storage.clone())
    }
}

pub fn default_database_path() -> PathBuf {
    if let Ok(custom) = std::env::var("INSOMNIA_NATIVE_DB_PATH") {
        return PathBuf::from(custom);
    }

    #[cfg(target_os = "windows")]
    if let Ok(app_data) = std::env::var("APPDATA") {
        return PathBuf::from(app_data)
            .join("insomnia-native")
            .join("data.sqlite3");
    }

    #[cfg(not(target_os = "windows"))]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("insomnia-native")
            .join("data.sqlite3");
    }

    PathBuf::from("insomnia-native.sqlite3")
}

impl AppServices for AppContainer {
    fn postman_cloud(
        &self,
        job: insomnia_ui::bridge::cloud::Job,
    ) -> BoxFuture<'_, Result<insomnia_ui::bridge::cloud::Response, &'static str>> {
        Box::pin(crate::cloud::desktop(job))
    }

    fn temporary_http(&self) -> insomnia_ui::bridge::SharedServices {
        Arc::new(Self {
            storage: self.storage.clone(),
            http_executor: self.http_executor.clone(),
            sessions: Mutex::default(),
            profiles: Default::default(),
            temporary: Some(Arc::new(RequestEngine::new())),
        })
    }

    fn script_cookies(
        &self,
        origin: &str,
        method: &str,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, &'static str> {
        self.temporary
            .as_ref()
            .ok_or("Missing temporary cookie jar")?
            .cookies()
            .script(origin, method, args)
    }
    fn edit_workspace(
        &self,
        workspace: Uuid,
        edit: insomnia_application::ports::WorkspaceEdit,
    ) -> BoxFuture<'_, Result<insomnia_application::ports::WorkspaceEdit, StorageError>> {
        Box::pin(self.storage.edit_workspace(workspace, edit))
    }

    fn mcp_access(&self, grant: Uuid) -> BoxFuture<'_, Result<String, String>> {
        Box::pin(crate::oauth::access(&self.storage, grant))
    }
    fn login(
        &self,
        config: insomnia_ui::bridge::Login,
        open: tokio::sync::oneshot::Sender<String>,
    ) -> BoxFuture<'_, Result<Uuid, String>> {
        Box::pin(crate::oauth::login(&self.storage, config, open))
    }
    fn fetch_spec(&self, url: String) -> BoxFuture<'_, Result<Vec<u8>, String>> {
        Box::pin(async move {
            let url = reqwest::Url::parse(&url).map_err(|_| "Invalid URL")?;
            if !matches!(url.scheme(), "http" | "https")
                || !url.username().is_empty()
                || url.password().is_some()
            {
                return Err("Use an HTTP(S) URL without credentials".into());
            }
            let client = reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(30))
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|_| "Cannot start HTTP client")?;
            let mut r = client
                .get(url)
                .send()
                .await
                .map_err(|_| "Could not fetch specification")?;
            if !r.status().is_success() {
                return Err(format!(
                    "HTTP {} · use a direct specification URL",
                    r.status()
                ));
            }
            let mut data = Vec::new();
            while let Some(bytes) = r.chunk().await.map_err(|_| "Cannot read document")? {
                if data.len() + bytes.len() > 16 * 1024 * 1024 {
                    return Err("Document exceeds 16 MiB".into());
                }
                data.extend_from_slice(&bytes);
            }
            Ok(data)
        })
    }
    fn read_local(&self, key: &str) -> Result<Option<String>, String> {
        self.storage.read_local(key)
    }
    fn write_local(&self, key: &str, value: String) -> Result<(), String> {
        self.storage.write_local(key, value)
    }
    fn write_recovery(
        &self,
        index: String,
        parts: Vec<(Uuid, Option<String>)>,
    ) -> Result<(), String> {
        self.storage.write_recovery(index, parts)
    }
    fn cookies(&self, scope: SessionScope) -> Vec<(String, Vec<String>)> {
        self.session(scope).cookies().entries()
    }

    fn forget_cookies(&self, scope: SessionScope, origin: &str, name: Option<&str>) {
        if let Some(session) = self
            .sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&scope)
        {
            session.cookies().forget(origin, name);
        }
    }

    fn stream(
        &self,
        workspace: Uuid,
        request: Request,
        environment: Option<Environment>,
        channels: StreamChannels,
    ) -> BoxFuture<'_, Result<(), String>> {
        let engine = self.session(SessionScope(workspace, environment.as_ref().map(|e| e.id)));
        Box::pin(crate::streams::run(engine, request, environment, channels))
    }

    fn window_ready(&self) -> Option<(String, bool)> {
        #[cfg(windows)]
        return crate::updates::windows::window_ready();
        #[cfg(not(windows))]
        None
    }
    fn check_updates(&self, manual: bool) -> BoxFuture<'_, Result<Option<String>, String>> {
        Box::pin(crate::updates::check(manual))
    }
    fn postpone_update(&self, version: String) -> BoxFuture<'_, Result<(), String>> {
        Box::pin(crate::updates::postpone(version))
    }
    fn prepare_update(
        &self,
        version: String,
        progress: tokio::sync::watch::Sender<UpdateProgress>,
    ) -> BoxFuture<'_, Result<ApplyUpdate, String>> {
        Box::pin(crate::updates::prepare(version, progress))
    }
    fn workspace_index(
        &self,
        id: Uuid,
        open: Vec<Uuid>,
    ) -> BoxFuture<'_, Result<Workspace, StorageError>> {
        Box::pin(self.storage.workspace_index(id, open))
    }
    fn request_details(
        &self,
        id: Uuid,
        requests: Vec<Uuid>,
    ) -> BoxFuture<'_, Result<Vec<(Uuid, Request)>, StorageError>> {
        Box::pin(self.storage.request_details(id, requests))
    }
    fn load_workspace(&self, id: Uuid) -> BoxFuture<'_, Result<Workspace, StorageError>> {
        Box::pin(async move {
            self.storage
                .find_by_id(id)
                .await?
                .ok_or_else(|| StorageError::Other("Workspace no longer exists".into()))
        })
    }

    fn create_workspace(&self, name: String) -> BoxFuture<'_, Result<Workspace, StorageError>> {
        let storage = self.storage.clone();
        Box::pin(async move { CreateWorkspace::new(storage).execute(name).await })
    }

    fn create_collection(
        &self,
        workspace_id: Uuid,
        name: String,
    ) -> BoxFuture<'_, Result<Collection, StorageError>> {
        let storage = self.storage.clone();
        Box::pin(async move {
            CreateCollection::new(storage)
                .execute(workspace_id, name)
                .await
        })
    }

    fn create_nested_collection(
        &self,
        workspace_id: Uuid,
        parent_id: Uuid,
        name: String,
    ) -> BoxFuture<'_, Result<Collection, StorageError>> {
        let storage = self.storage.clone();
        Box::pin(async move {
            CreateNestedCollection::new(storage)
                .execute(workspace_id, parent_id, name)
                .await
        })
    }

    fn delete_collection(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
    ) -> BoxFuture<'_, Result<(), StorageError>> {
        let storage = self.storage.clone();
        Box::pin(async move {
            DeleteCollection::new(storage)
                .execute(workspace_id, collection_id)
                .await
        })
    }

    fn create_request(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
        request: Request,
    ) -> BoxFuture<'_, Result<(), StorageError>> {
        let storage = self.storage.clone();
        Box::pin(async move {
            CreateRequest::new(storage)
                .execute(workspace_id, collection_id, request)
                .await
        })
    }

    fn update_request(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
        request: Request,
    ) -> BoxFuture<'_, Result<(), StorageError>> {
        let storage = self.storage.clone();
        Box::pin(async move {
            storage
                .update_request(workspace_id, collection_id, request)
                .await
        })
    }

    fn move_request(&self, placement: RequestPlacement) -> BoxFuture<'_, Result<(), StorageError>> {
        Box::pin(self.storage.move_request(placement))
    }

    fn delete_request(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
        request_id: Uuid,
    ) -> BoxFuture<'_, Result<(), StorageError>> {
        let storage = self.storage.clone();
        Box::pin(async move {
            DeleteRequest::new(storage)
                .execute(workspace_id, collection_id, request_id)
                .await
        })
    }

    fn save_workspace(&self, workspace: Workspace) -> BoxFuture<'_, Result<(), StorageError>> {
        let storage = self.storage.clone();
        Box::pin(async move { storage.save(&workspace).await })
    }

    fn execute_request(
        &self,
        workspace: Uuid,
        mut request: Request,
        environment: Option<Environment>,
        options: Option<insomnia_ui::bridge::Transport>,
        capture: insomnia_ui::bridge::ResponseCapture,
    ) -> BoxFuture<'_, Result<ExecutionResponse, ExecuteRequestError>> {
        Box::pin(async move {
            let scope = SessionScope(workspace, environment.as_ref().map(|e| e.id));
            let mut engine = self.session(scope);
            let mut bound = None;
            if let Some(profile) = options {
                let invalid = |e: String| {
                    ExecuteRequestError::Execution(
                        insomnia_application::contracts::ExecutionError::InvalidRequest(e),
                    )
                };
                bound = Some(profile.origin);
                if !profile.identity.is_empty()
                    || !profile.ca.is_empty()
                    || !profile.proxy.is_empty()
                {
                    let read = |path: String| async move {
                        if path.is_empty() {
                            return Ok(None);
                        }
                        use tokio::io::AsyncReadExt;
                        let mut buf = Vec::new();
                        tokio::fs::File::open(path)
                            .await
                            .map_err(|_| "Cannot open PEM file".to_owned())?
                            .take(1024 * 1024 + 1)
                            .read_to_end(&mut buf)
                            .await
                            .map_err(|_| "Cannot read PEM file".to_owned())?;
                        if buf.len() > 1024 * 1024 {
                            return Err("PEM file exceeds 1 MiB".to_owned());
                        }
                        Ok(Some(buf))
                    };
                    let identity = read(profile.identity).await.map_err(invalid)?;
                    let ca = read(profile.ca).await.map_err(invalid)?;
                    engine = self
                        .profiles
                        .get(
                            scope,
                            &engine,
                            bound.as_deref().unwrap_or_default(),
                            &profile.proxy,
                            identity.as_deref(),
                            ca.as_deref(),
                        )
                        .await
                        .map_err(|_| invalid("Check proxy, CA and client PEM files".into()))?;
                }
                if let Some(id) = profile.oauth {
                    if request
                        .headers
                        .entries
                        .iter()
                        .any(|h| h.enabled && h.name.eq_ignore_ascii_case("Authorization"))
                    {
                        return Err(invalid(
                            "Disable the Authorization header before using OAuth".into(),
                        ));
                    }
                    let token = crate::oauth::access(&self.storage, id)
                        .await
                        .map_err(invalid)?;
                    request.auth = Some(insomnia_domain::Auth::Bearer { token });
                }
            }
            if let insomnia_ui::bridge::ResponseCapture::Preview(limit) = capture {
                engine = Arc::new(engine.preview_only(limit));
            }
            let executor = HttpExecutorAdapter::shared(engine, bound);
            ExecuteRequest::new(executor)
                .execute(&request, environment.as_ref())
                .await
        })
    }
}
