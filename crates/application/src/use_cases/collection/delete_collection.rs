use uuid::Uuid;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

use super::collection_helpers::remove_collection;

pub struct DeleteCollection<R> {
    repository: R,
}

impl<R: WorkspaceRepository> DeleteCollection<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn execute(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
    ) -> Result<(), StorageError> {
        let mut workspace = self
            .repository
            .find_by_id(workspace_id)
            .await?
            .ok_or_else(|| StorageError::Other("Workspace not found".into()))?;

        if !remove_collection(&mut workspace.collections, collection_id) {
            return Err(StorageError::Other("Collection not found".into()));
        }

        self.repository.save(&workspace).await
    }
}
