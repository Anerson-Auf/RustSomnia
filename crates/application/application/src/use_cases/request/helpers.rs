use insomnia_domain::{Collection, Request};
use uuid::Uuid;

pub(super) fn find_collection_mut(
    collections: &mut [Collection],
    id: Uuid,
) -> Option<&mut Collection> {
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

pub(super) fn find_request_mut(
    collections: &mut [Collection],
    request_id: Uuid,
) -> Option<&mut Request> {
    for collection in collections {
        if let Some(request) = collection
            .requests
            .iter_mut()
            .find(|request| request.id == request_id)
        {
            return Some(request);
        }

        if let Some(found) = find_request_mut(&mut collection.collections, request_id) {
            return Some(found);
        }
    }

    None
}

pub(super) fn remove_request(collections: &mut [Collection], request_id: Uuid) -> Option<Request> {
    for collection in collections {
        if let Some(index) = collection
            .requests
            .iter()
            .position(|request| request.id == request_id)
        {
            return Some(collection.requests.remove(index));
        }

        if let Some(found) = remove_request(&mut collection.collections, request_id) {
            return Some(found);
        }
    }

    None
}
