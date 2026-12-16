use insomnia_domain::{Collection, Workspace};
use uuid::Uuid;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

pub struct CreateCollection<R> {
    repository: R,
}

impl<R: WorkspaceRepository> CreateCollection<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn execute(
        &self,
        workspace_id: Uuid,
        name: impl Into<String>,
    ) -> Result<Collection, StorageError> {
        let mut workspace: Workspace = self
            .repository
            .find_by_id(workspace_id)
            .await?
            .ok_or_else(|| StorageError::Other("Workspace not found".into()))?;

        let collection = Collection::new(name);

        workspace.collections.push(collection.clone());

        self.repository.save(&workspace).await?;

        Ok(collection)
    }
}
