use uuid::Uuid;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

pub struct RenameWorkspace<R> {
    repository: R,
}

impl<R: WorkspaceRepository> RenameWorkspace<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn execute(&self, id: Uuid, name: impl Into<String>) -> Result<(), StorageError> {
        let mut workspace = self
            .repository
            .find_by_id(id)
            .await?
            .ok_or_else(|| StorageError::Other("Workspace not found".into()))?;

        workspace.name = name.into();

        self.repository.save(&workspace).await
    }
}
