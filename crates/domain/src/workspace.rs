use uuid::Uuid;

use crate::{Collection, Environment, Request};
use std::collections::{HashMap, HashSet};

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
    /// These entries contain only the fields used for navigation and search.
    pub unloaded: HashSet<Uuid>,
    pub environments: Vec<Environment>,
    pub active_environment: Option<Uuid>,
}

impl Workspace {
    /// Apply a complete batch only if it still belongs to the displayed tree.
    pub fn install_details(&mut self, values: Vec<(Uuid, Request)>) -> bool {
        let count = values.len();
        let mut batch: HashMap<_, _> = values
            .into_iter()
            .map(|(folder, r)| (r.id, (folder, r)))
            .collect();
        if batch.len() != count || !batch.keys().all(|id| self.unloaded.contains(id)) {
            return false;
        }
        fn gather<'a>(
            nodes: &'a mut [Collection],
            batch: &HashMap<Uuid, (Uuid, Request)>,
            result: &mut Vec<&'a mut Request>,
        ) {
            for group in nodes {
                for slot in &mut group.requests {
                    if let Some((folder, r)) = batch.get(&slot.id)
                        && *folder == group.id
                        && r.name == slot.name
                        && r.url == slot.url
                        && r.method == slot.method
                    {
                        result.push(slot);
                    }
                }
                gather(&mut group.collections, batch, result);
            }
        }
        let mut slots = Vec::with_capacity(count);
        gather(&mut self.collections, &batch, &mut slots);
        if slots.len() != count {
            return false;
        }
        for slot in slots {
            self.unloaded.remove(&slot.id);
            *slot = batch.remove(&slot.id).unwrap().1;
        }
        true
    }

    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: Uuid::new_v4(),
            name: name.into(),
            collections: Vec::new(),
            unloaded: HashSet::new(),
            environments: Vec::new(),
            active_environment: None,
        }
    }
}
