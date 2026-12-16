use std::{future::Future, pin::Pin, sync::Arc};

use insomnia_application::{
    contracts::{ExecutionResponse, StorageError},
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

pub trait AppServices: Send + Sync + 'static {
    fn window_ready(&self) -> Option<(String, bool)>;
    fn check_updates(&self, manual: bool) -> BoxFuture<'_, Result<Option<String>, String>>;
    fn postpone_update(&self, version: String) -> BoxFuture<'_, Result<(), String>>;
    fn prepare_update(
        &self,
        version: String,
        progress: tokio::sync::watch::Sender<UpdateProgress>,
    ) -> BoxFuture<'_, Result<ApplyUpdate, String>>;
    fn load_workspaces(&self) -> BoxFuture<'_, Result<Vec<Workspace>, StorageError>>;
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
    fn delete_request(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
        request_id: Uuid,
    ) -> BoxFuture<'_, Result<(), StorageError>>;
    fn save_workspace(&self, workspace: Workspace) -> BoxFuture<'_, Result<(), StorageError>>;
    fn execute_request(
        &self,
        request: Request,
        environment: Option<Environment>,
    ) -> BoxFuture<'_, Result<ExecutionResponse, ExecuteRequestError>>;
}

pub type SharedServices = Arc<dyn AppServices>;
