use insomnia_domain::Workspace;

use crate::{contracts::StorageError, ports::WorkspaceRepository};

pub struct CreateWorkspace<R> {
    repository: R,
}

impl<R: WorkspaceRepository> CreateWorkspace<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn execute(&self, name: impl Into<String>) -> Result<Workspace, StorageError> {
        let workspace = Workspace::new(name);

        self.repository.save(&workspace).await?;

        Ok(workspace)
    }
}
