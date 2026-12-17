use uuid::Uuid;

use crate::{Collection, Environment};

#[derive(Clone, Debug)]
pub struct WorkspaceSummary {
    pub id: Uuid,
    pub name: String,
}

impl From<&Workspace> for WorkspaceSummary {
    fn from(workspace: &Workspace) -> Self {
        Self {
            id: workspace.id,
            name: workspace.name.clone(),
        }
    }
}

pub struct WorkspaceStartup {
    pub directory: Vec<WorkspaceSummary>,
    pub active: Workspace,
}

#[derive(Debug, Clone)]
pub struct Workspace {
    pub id: Uuid,
    pub name: String,
    pub collections: Vec<Collection>,
    pub environments: Vec<Environment>,
    pub active_environment: Option<Uuid>,
}

impl Workspace {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            collections: Vec::new(),
            environments: Vec::new(),
            active_environment: None,
        }
    }
}
