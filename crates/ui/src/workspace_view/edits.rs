use super::*;
use insomnia_application::ports::WorkspaceEdit;

pub(super) fn folder(nodes: &[Collection], id: Uuid) -> Option<&Collection> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let Some(found) = folder(&node.collections, id) {
            return Some(found);
        }
    }
    None
}

fn take(nodes: &mut Vec<Collection>, id: Uuid) -> Option<Collection> {
    if let Some(pos) = nodes.iter().position(|f| f.id == id) {
        return Some(nodes.remove(pos));
    }
    nodes.iter_mut().find_map(|f| take(&mut f.collections, id))
}

fn children(ws: &mut Workspace, parent: Option<Uuid>) -> Option<&mut Vec<Collection>> {
    match parent {
        None => Some(&mut ws.collections),
        Some(id) => Some(&mut folder_mut(&mut ws.collections, id)?.collections),
    }
}

fn apply(ws: &mut Workspace, edit: WorkspaceEdit) -> Option<()> {
    use WorkspaceEdit::*;
    match edit {
        AddFolder { id, parent, name } => {
            children(ws, parent)?.push(Collection {
                id,
                name,
                requests: vec![],
                collections: vec![],
            });
        }
        RenameFolder(id, name) => folder_mut(&mut ws.collections, id)?.name = name,
        MoveFolder(id, parent) => {
            if let Some(dest) = parent {
                let moving = folder(&ws.collections, id)?;
                if id == dest || folder(&moving.collections, dest).is_some() {
                    return None;
                }
                folder(&ws.collections, dest)?;
            }
            let node = take(&mut ws.collections, id)?;
            children(ws, parent)?.push(node);
        }
        DeleteEmptyFolder(id) => {
            take(&mut ws.collections, id)?;
        }
        AddRequest {
            folder,
            create_folder,
            request,
        } => {
            if create_folder {
                ws.collections.push(Collection {
                    id: folder,
                    name: "Requests".into(),
                    requests: vec![*request],
                    collections: vec![],
                });
            } else {
                folder_mut(&mut ws.collections, folder)?
                    .requests
                    .push(*request);
            }
        }
        DeleteRequest { request, .. } => {
            remove_request(&mut ws.collections, request)?;
            ws.unloaded.remove(&request);
        }
        SelectEnvironment(id) => ws.active_environment = id,
        SaveEnvironment(env) => {
            ws.active_environment = Some(env.id);
            if let Some(old) = ws.environments.iter_mut().find(|e| e.id == env.id) {
                *old = env
            } else {
                ws.environments.push(env)
            }
        }
        SetVariable(id, key, value) => {
            ws.environments
                .iter_mut()
                .find(|e| e.id == id)?
                .variables
                .insert(key, value);
        }
    }
    Some(())
}

impl InsomniaAppView {
    pub(super) fn edit(
        &mut self,
        edit: WorkspaceEdit,
        after: impl FnOnce(&mut Self, &mut Window, &mut Cx) + 'static,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let workspace = self.ws().id;
        let services = self.services.clone();
        self.write(
            async move { services.edit_workspace(workspace, edit).await },
            move |v, edit, w, cx| {
                if v.ws().id != workspace || apply(&mut v.workspaces[v.workspace], edit).is_none() {
                    return v.note(
                        "Changes saved. Reopen this workspace to refresh the tree.",
                        true,
                        cx,
                    );
                }
                after(v, w, cx)
            },
            w,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn move_keeps_nested_requests_and_rejects_cycles() {
        let mut ws = Workspace::new("Store");
        let mut a = Collection::new("Orders");
        let mut b = Collection::new("Items");
        let (root, child) = (a.id, b.id);
        let req = transfer::blank();
        let id = req.id;
        b.requests.push(req);
        a.collections.push(b);
        ws.collections.push(a);
        assert!(apply(&mut ws, WorkspaceEdit::MoveFolder(root, Some(child))).is_none());
        assert!(
            apply(
                &mut ws,
                WorkspaceEdit::MoveFolder(root, Some(Uuid::new_v4()))
            )
            .is_none()
        );
        apply(&mut ws, WorkspaceEdit::MoveFolder(child, None)).unwrap();
        assert_eq!(ws.collections[1].requests[0].id, id);
        assert!(ws.collections[0].collections.is_empty());
    }
}
