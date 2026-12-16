use insomnia_domain::Workspace;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

pub struct GetWorkspaces<R> {
    repository: R,
}

impl<R: WorkspaceRepository> GetWorkspaces<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn execute(&self) -> Result<Vec<Workspace>, StorageError> {
        self.repository.find_all().await
    }
}
