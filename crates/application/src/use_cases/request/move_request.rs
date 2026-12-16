use insomnia_domain::Workspace;
use uuid::Uuid;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

use super::helpers::{find_collection_mut, remove_request};

pub struct MoveRequest<R> {
    repository: R,
}

impl<R: WorkspaceRepository> MoveRequest<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn execute(
        &self,
        workspace_id: Uuid,
        source_collection_id: Uuid,
        target_collection_id: Uuid,
        request_id: Uuid,
    ) -> Result<(), StorageError> {
        let mut workspace: Workspace = self
            .repository
            .find_by_id(workspace_id)
            .await?
            .ok_or_else(|| StorageError::Other("Workspace not found".into()))?;

        if find_collection_mut(&mut workspace.collections, source_collection_id).is_none() {
            return Err(StorageError::Other("Source collection not found".into()));
        }

        if find_collection_mut(&mut workspace.collections, target_collection_id).is_none() {
            return Err(StorageError::Other("Target collection not found".into()));
        }

        let source = find_collection_mut(&mut workspace.collections, source_collection_id)
            .expect("source collection was checked above");

        let request = remove_request(std::slice::from_mut(source), request_id)
            .ok_or_else(|| StorageError::Other("Request not found in source collection".into()))?;

        let target = find_collection_mut(&mut workspace.collections, target_collection_id)
            .expect("target collection was checked above");

        target.requests.push(request);

        self.repository.save(&workspace).await
    }
}
