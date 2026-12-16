use insomnia_domain::{Request, Workspace};
use uuid::Uuid;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

use super::helpers::find_collection_mut;

pub struct CreateRequest<R> {
    repository: R,
}

impl<R: WorkspaceRepository> CreateRequest<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn execute(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
        request: Request,
    ) -> Result<(), StorageError> {
        let mut workspace: Workspace = self
            .repository
            .find_by_id(workspace_id)
            .await?
            .ok_or_else(|| StorageError::Other("Workspace not found".into()))?;

        let collection = find_collection_mut(&mut workspace.collections, collection_id)
            .ok_or_else(|| StorageError::Other("Collection not found".into()))?;

        collection.requests.push(request);

        self.repository.save(&workspace).await
    }
}
