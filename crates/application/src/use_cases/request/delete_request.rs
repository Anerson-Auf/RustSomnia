use insomnia_domain::Workspace;
use uuid::Uuid;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

use super::helpers::remove_request;

pub struct DeleteRequest<R> {
    repository: R,
}

impl<R: WorkspaceRepository> DeleteRequest<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn execute(
        &self,
        workspace_id: Uuid,
        collection_id: Uuid,
        request_id: Uuid,
    ) -> Result<(), StorageError> {
        let mut workspace: Workspace = self
            .repository
            .find_by_id(workspace_id)
            .await?
            .ok_or_else(|| StorageError::Other("Workspace not found".into()))?;

        let collection =
            super::helpers::find_collection_mut(&mut workspace.collections, collection_id)
                .ok_or_else(|| StorageError::Other("Collection not found".into()))?;

        remove_request(std::slice::from_mut(collection), request_id)
            .ok_or_else(|| StorageError::Other("Request not found".into()))?;

        self.repository.save(&workspace).await
    }
}
