use uuid::Uuid;

use crate::{
    contracts::StorageError,
    ports::{RequestPlacement, WorkspaceRepository},
};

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
        self.repository
            .move_request(RequestPlacement {
                workspace: workspace_id,
                request: request_id,
                source: source_collection_id,
                target: target_collection_id,
                before: None,
            })
            .await
    }
}
