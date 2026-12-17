use uuid::Uuid;

use insomnia_domain::Workspace;

use crate::contracts::StorageError;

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
