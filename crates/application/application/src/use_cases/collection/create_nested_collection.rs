use insomnia_domain::{Collection, Workspace};
use uuid::Uuid;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

use super::collection_helpers::find_workspace_collection_mut;

pub struct CreateNestedCollection<R> {
    repository: R,
}

impl<R: WorkspaceRepository> CreateNestedCollection<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn execute(
        &self,
        workspace_id: Uuid,
        parent_id: Uuid,
        name: impl Into<String>,
    ) -> Result<Collection, StorageError> {
        let mut workspace: Workspace = self
            .repository
            .find_by_id(workspace_id)
            .await?
            .ok_or_else(|| StorageError::Other("Workspace not found".into()))?;

        let collection = Collection::new(name);

        let parent = find_workspace_collection_mut(&mut workspace, parent_id)
            .ok_or_else(|| StorageError::Other("Parent collection not found".into()))?;

        parent.collections.push(collection.clone());

        self.repository.save(&workspace).await?;

        Ok(collection)
    }
}
