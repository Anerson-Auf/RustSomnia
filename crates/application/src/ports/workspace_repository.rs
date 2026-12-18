use uuid::Uuid;

use insomnia_domain::{Environment, EnvironmentValue, Request, Workspace};

use crate::contracts::StorageError;

/// A single desktop edit. A new request may create the first root folder in the same commit.
pub enum WorkspaceEdit {
    AddFolder {
        id: Uuid,
        parent: Option<Uuid>,
        name: String,
    },
    RenameFolder(Uuid, String),
    MoveFolder(Uuid, Option<Uuid>),
    DeleteEmptyFolder(Uuid),
    AddRequest {
        folder: Uuid,
        create_folder: bool,
        request: Box<Request>,
    },
    DeleteRequest {
        folder: Uuid,
        request: Uuid,
    },
    SelectEnvironment(Option<Uuid>),
    SaveEnvironment(Environment),
    SetVariable(Uuid, String, EnvironmentValue),
}

#[derive(Clone, Copy, Debug)]
pub struct RequestPlacement {
    pub workspace: Uuid,
    pub request: Uuid,
    pub source: Uuid,
    pub target: Uuid,
    /// Insert before this request in the target folder, or append when absent.
    pub before: Option<Uuid>,
}

/// Only the background move operation requires a Send future.
pub trait WorkspaceRepository {
    fn find_all(&self) -> impl Future<Output = Result<Vec<Workspace>, StorageError>>;

    fn find_by_id(&self, id: Uuid)
    -> impl Future<Output = Result<Option<Workspace>, StorageError>>;

    fn save(&self, workspace: &Workspace) -> impl Future<Output = Result<(), StorageError>>;

    /// Move only if the request still belongs to the source in this workspace.
    fn move_request(
        &self,
        placement: RequestPlacement,
    ) -> impl Future<Output = Result<(), StorageError>> + Send;

    fn delete(&self, id: Uuid) -> impl Future<Output = Result<(), StorageError>>;
}
