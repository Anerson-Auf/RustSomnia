use uuid::Uuid;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

use super::collection_helpers::find_workspace_collection_mut;

pub struct RenameCollection<R> {
    repository: R,
}

impl<R: WorkspaceRepository> RenameCollection<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn execute(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
        name: impl Into<String>,
    ) -> Result<(), StorageError> {
        let mut workspace = self
            .repository
            .find_by_id(workspace_id)
            .await?
            .ok_or_else(|| StorageError::Other("Workspace not found".into()))?;

        let collection = find_workspace_collection_mut(&mut workspace, collection_id)
            .ok_or_else(|| StorageError::Other("Collection not found".into()))?;

        collection.name = name.into();

        self.repository.save(&workspace).await
    }
}
