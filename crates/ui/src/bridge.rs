use std::{future::Future, pin::Pin, sync::Arc};

use insomnia_application::{
    contracts::{ExecutionResponse, StorageError},
    ports::RequestPlacement,
    use_cases::ExecuteRequestError,
};
use insomnia_domain::{Collection, Environment, Request, Workspace};
use uuid::Uuid;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Copy, Default)]
pub enum UpdateProgress {
    #[default]
    Connecting,
    Downloading {
        bytes: u64,
        total: Option<u64>,
        bytes_per_second: u64,
    },
    Verifying,
}

/// Dropping a prepared update discards the staged files without restarting.
pub type ApplyUpdate = Box<dyn FnOnce() -> Result<(), String> + Send>;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct SessionScope(pub Uuid, pub Option<Uuid>);

pub enum StreamEvent {
    Connected(String),
    Incoming(String),
    Outgoing(String),
    Closed(String),
}

pub struct StreamChannels {
    pub events: tokio::sync::mpsc::Sender<StreamEvent>,
    pub messages: tokio::sync::mpsc::Receiver<String>,
    pub timeout: std::time::Duration,
}

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Transport {
    pub origin: String,
    pub proxy: String,
    pub identity: String,
    pub ca: String,
    pub oauth: Option<Uuid>,
}
pub struct Login {
    pub authorize: String,
    pub token: String,
    pub client: String,
    pub scopes: String,
    pub issuer: String,
}
pub mod cloud;

pub trait AppServices: Send + Sync + 'static {
    fn postman_cloud(
        &self,
        job: cloud::Job,
    ) -> BoxFuture<'_, Result<cloud::Response, &'static str>>;
    fn temporary_http(&self) -> SharedServices;
    fn script_cookies(
        &self,
        origin: &str,
        method: &str,
        args: &serde_json::Value,
    ) -> Result<serde_json::Value, &'static str>;
    fn edit_workspace(
        &self,
        workspace: Uuid,
        edit: insomnia_application::ports::WorkspaceEdit,
    ) -> BoxFuture<'_, Result<insomnia_application::ports::WorkspaceEdit, StorageError>>;
    fn mcp_access(&self, grant: Uuid) -> BoxFuture<'_, Result<String, String>>;
    fn login(
        &self,
        config: Login,
        open: tokio::sync::oneshot::Sender<String>,
    ) -> BoxFuture<'_, Result<Uuid, String>>;
    fn fetch_spec(&self, url: String) -> BoxFuture<'_, Result<Vec<u8>, String>>;
    fn read_local(&self, key: &str) -> Result<Option<String>, String>;
    fn write_local(&self, key: &str, value: String) -> Result<(), String>;
    /// Atomically replace the recovery index. None retains an existing encrypted part.
    fn write_recovery(
        &self,
        index: String,
        parts: Vec<(Uuid, Option<String>)>,
    ) -> Result<(), String>;
    fn cookies(&self, scope: SessionScope) -> Vec<(String, Vec<String>)>;
    fn forget_cookies(&self, scope: SessionScope, origin: &str, name: Option<&str>);
    fn stream(
        &self,
        workspace: Uuid,
        request: Request,
        environment: Option<Environment>,
        channels: StreamChannels,
    ) -> BoxFuture<'_, Result<(), String>>;
    fn window_ready(&self) -> Option<(String, bool)>;
    fn check_updates(&self, manual: bool) -> BoxFuture<'_, Result<Option<String>, String>>;
    fn postpone_update(&self, version: String) -> BoxFuture<'_, Result<(), String>>;
    fn prepare_update(
        &self,
        version: String,
        progress: tokio::sync::watch::Sender<UpdateProgress>,
    ) -> BoxFuture<'_, Result<ApplyUpdate, String>>;
    fn workspace_index(
        &self,
        id: Uuid,
        open: Vec<Uuid>,
    ) -> BoxFuture<'_, Result<Workspace, StorageError>>;
    fn request_details(
        &self,
        id: Uuid,
        requests: Vec<Uuid>,
    ) -> BoxFuture<'_, Result<Vec<(Uuid, Request)>, StorageError>>;
    fn load_workspace(&self, id: Uuid) -> BoxFuture<'_, Result<Workspace, StorageError>>;
    fn create_workspace(&self, name: String) -> BoxFuture<'_, Result<Workspace, StorageError>>;
    fn create_collection(
        &self,
        workspace_id: Uuid,
        name: String,
    ) -> BoxFuture<'_, Result<Collection, StorageError>>;
    fn create_nested_collection(
        &self,
        workspace_id: Uuid,
        parent_id: Uuid,
        name: String,
    ) -> BoxFuture<'_, Result<Collection, StorageError>>;
    fn delete_collection(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
    ) -> BoxFuture<'_, Result<(), StorageError>>;
    fn create_request(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
        request: Request,
    ) -> BoxFuture<'_, Result<(), StorageError>>;
    fn update_request(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
        request: Request,
    ) -> BoxFuture<'_, Result<(), StorageError>>;
    fn move_request(&self, placement: RequestPlacement) -> BoxFuture<'_, Result<(), StorageError>>;
    fn delete_request(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
        request_id: Uuid,
    ) -> BoxFuture<'_, Result<(), StorageError>>;
    fn save_workspace(&self, workspace: Workspace) -> BoxFuture<'_, Result<(), StorageError>>;
    fn execute_request(
        &self,
        workspace: Uuid,
        request: Request,
        environment: Option<Environment>,
        options: Option<Transport>,
        capture: ResponseCapture,
    ) -> BoxFuture<'_, Result<ExecutionResponse, ExecuteRequestError>>;
}

pub type SharedServices = Arc<dyn AppServices>;

#[derive(Clone, Copy)]
pub enum ResponseCapture {
    Full,
    Preview(usize),
}
