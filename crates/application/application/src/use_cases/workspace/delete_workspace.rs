use uuid::Uuid;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

pub struct DeleteWorkspace<R> {
    repository: R,
}

impl<R: WorkspaceRepository> DeleteWorkspace<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn execute(&self, id: Uuid) -> Result<(), StorageError> {
        self.repository.delete(id).await
    }
}
