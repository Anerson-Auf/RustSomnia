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

pub trait WorkspaceRepository {
    async fn find_all(&self) -> Result<Vec<Workspace>, StorageError>;

    async fn find_by_id(&self, id: Uuid) -> Result<Option<Workspace>, StorageError>;

    async fn save(&self, workspace: &Workspace) -> Result<(), StorageError>;

    /// Move only if the request still belongs to the source in this workspace.
    fn move_request(
        &self,
        placement: RequestPlacement,
    ) -> impl Future<Output = Result<(), StorageError>> + Send;

    async fn delete(&self, id: Uuid) -> Result<(), StorageError>;
}
