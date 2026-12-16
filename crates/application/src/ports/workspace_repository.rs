use uuid::Uuid;

use insomnia_domain::Workspace;

use crate::contracts::StorageError;

pub trait WorkspaceRepository {
    async fn find_all(&self) -> Result<Vec<Workspace>, StorageError>;

    async fn find_by_id(&self, id: Uuid) -> Result<Option<Workspace>, StorageError>;

    async fn save(&self, workspace: &Workspace) -> Result<(), StorageError>;

    async fn delete(&self, id: Uuid) -> Result<(), StorageError>;
}
