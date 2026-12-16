use insomnia_domain::{Request, Workspace};
use uuid::Uuid;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

use super::helpers::find_request_mut;

pub struct UpdateRequest<R> {
    repository: R,
}

impl<R: WorkspaceRepository> UpdateRequest<R> {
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

        let collection =
            super::helpers::find_collection_mut(&mut workspace.collections, collection_id)
                .ok_or_else(|| StorageError::Other("Collection not found".into()))?;

        let existing = find_request_mut(std::slice::from_mut(collection), request.id)
            .ok_or_else(|| StorageError::Other("Request not found".into()))?;

        *existing = request;

        self.repository.save(&workspace).await
    }
}
