use insomnia_domain::{Collection, Workspace};
use uuid::Uuid;

pub fn find_collection_mut(collections: &mut [Collection], id: Uuid) -> Option<&mut Collection> {
    for collection in collections {
        if collection.id == id {
            return Some(collection);
        }

        if let Some(found) = find_collection_mut(&mut collection.collections, id) {
            return Some(found);
        }
    }

    None
}

pub fn remove_collection(collections: &mut Vec<Collection>, id: Uuid) -> bool {
    if let Some(index) = collections.iter().position(|c| c.id == id) {
        collections.remove(index);
        return true;
    }

    for collection in collections {
        if remove_collection(&mut collection.collections, id) {
            return true;
        }
    }

    false
}

pub fn find_workspace_collection_mut(
    workspace: &mut Workspace,
    id: Uuid,
) -> Option<&mut Collection> {
    find_collection_mut(&mut workspace.collections, id)
}
