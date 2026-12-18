mod automation;
mod commands;
mod environment;
mod generate;
mod graphql;
pub(crate) mod session;
mod spec_editor;
use session::Desktop;
mod duration;
mod editor;
mod edits;
use insomnia_application::ports::WorkspaceEdit;
mod details;
mod execution;
mod inspector;
mod language;
mod layout;
mod local_mock;
mod media;
use language::tr;
mod git_sync;
mod migration;
mod panels;
mod portable;
mod postman;
mod responses;
mod runner;
use responses::Response;
pub use runner::batch;
pub use runner::javascript::run_script_worker;
mod streams;
mod tab;
mod updates;
use crate::{
    bridge::SharedServices,
    theme::Theme,
    transfer::{self, METHODS, method},
};
use commands::*;
mod single;
use gpui::{
    App, ClipboardItem, Context, Entity, FocusHandle, Focusable, Hsla, KeystrokeEvent, MouseButton,
    MouseMoveEvent, PromptLevel, SharedString, Window, div, prelude::*, px, relative,
};
use gpui_component::{
    Selectable, Sizable,
    button::{Button, ButtonVariants},
    input::{Editor, EditorState, Input, InputEvent, InputState},
};
use insomnia_application::{
    contracts::{ExecutionResponse, StorageError},
    ports::RequestPlacement,
};
use insomnia_domain::*;
use panels::*;
mod mcp;
use std::{collections::HashSet, time::Duration};
use tab::*;
use updates::UpdatePhase;
use uuid::Uuid;
mod grpc;

type Cx<'a> = Context<'a, InsomniaAppView>;
fn folder_mut(nodes: &mut [Collection], id: Uuid) -> Option<&mut Collection> {
    for node in nodes {
        if node.id == id {
            return Some(node);
        }
        if let Some(found) = folder_mut(&mut node.collections, id) {
            return Some(found);
        }
    }
    None
}
fn locate(nodes: &[Collection], id: Uuid) -> Option<(Uuid, &Request)> {
    for node in nodes {
        if let Some(r) = node.requests.iter().find(|r| r.id == id) {
            return Some((node.id, r));
        }
        if let Some(found) = locate(&node.collections, id) {
            return Some(found);
        }
    }
    None
}
fn remove_request(nodes: &mut [Collection], id: Uuid) -> Option<Request> {
    for node in nodes {
        if let Some(i) = node.requests.iter().position(|r| r.id == id) {
            return Some(node.requests.remove(i));
        }
        if let Some(r) = remove_request(&mut node.collections, id) {
            return Some(r);
        }
    }
    None
}
fn apply_move(nodes: &mut [Collection], placement: RequestPlacement) -> Option<()> {
    // Resolve both positions before removing anything. The source may contain the target.
    let dest = folder_mut(nodes, placement.target)?;
    let mut index = match placement.before {
        Some(id) => dest.requests.iter().position(|r| r.id == id)?,
        None => dest.requests.len(),
    };
    let from = folder_mut(nodes, placement.source)?;
    let old = from
        .requests
        .iter()
        .position(|r| r.id == placement.request)?;
    if placement.source == placement.target && old < index {
        index -= 1;
    }
    let request = from.requests.remove(old);
    folder_mut(nodes, placement.target)?
        .requests
        .insert(index, request);
    Some(())
}
pub struct InsomniaAppView {
    services: SharedServices,
    workspaces: Vec<Workspace>,
    directory: Vec<WorkspaceSummary>,
    workspace: usize,
    tabs: Vec<Tab>,
    tab_scroll: gpui::ScrollHandle,
    active: Option<Uuid>,
    expanded: HashSet<Uuid>,
    root: FocusHandle,
    panel: Option<Panel>,
    request_search: std::cell::RefCell<panels::SearchIndex>,
    login_pending: Option<automation::PendingLogin>,
    notice_id: u64,
    message: Option<(String, bool)>,
    single: Option<single::Single>,
    writing: bool,
    saved_revision: u64,
    git_sync: Option<git_sync::Client>,
    postman: Option<postman::Panel>,
    sidebar: bool,
    inherited: std::cell::OnceCell<Environment>,
    stack: bool,
    left: f32,
    right: f32,
    resize: Option<bool>,
    local_mock: Option<local_mock::LocalMock>,
    desktop: Desktop,
    closed: Vec<session::Opened>,
    state_lock: std::sync::Arc<std::sync::Mutex<session::Writer>>,
    checkpoint: u64,
    last_stamp: Option<u64>,
    recovery_error: bool,
    revision: u64,
    zen: bool,
    full_response: bool,
    timeout: u64,
    mcp: Option<mcp::Tools>,
    update: Option<String>,
    checking: bool,
    update_phase: UpdatePhase,
    held: Option<String>,
    grpc: Option<grpc::Client>,
    runner: Option<runner::Runner>,
    contract: Option<spec_editor::Draft>,
    browser: Option<migration::Browser>,
    repeat: Option<(Uuid, Uuid, Duration)>,
}
impl InsomniaAppView {
    pub(crate) fn new(
        services: SharedServices,
        initial: WorkspaceStartup,
        desktop: Result<Desktop, String>,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        let expanded = initial.active.collections.iter().map(|c| c.id).collect();
        let root = cx.focus_handle();
        w.focus(&root, cx);
        // GPUI dispatches editor keybindings before key-down listeners. Reserve
        // application chords here, leaving editing and IME input to the editor.
        let weak = cx.weak_entity();
        cx.intercept_keystrokes(move |event, window, cx| {
            let _ = weak.update(cx, |v, cx| v.keyboard(event, window, cx));
        })
        .detach();
        let recovery_error = desktop.is_err();
        let desktop = desktop.unwrap_or_default();
        let mut view = Self {
            services,
            workspaces: vec![initial.active],
            directory: initial.directory,
            workspace: 0,
            tabs: vec![],
            tab_scroll: gpui::ScrollHandle::new(),
            active: None,
            expanded,
            root,
            panel: None,
            request_search: Default::default(),
            login_pending: None,
            notice_id: 0,
            message: None,
            single: None,
            writing: false,
            saved_revision: 0,
            git_sync: None,
            postman: None,
            sidebar: true,
            inherited: Default::default(),
            stack: false,
            left: 250.,
            right: 470.,
            resize: None,
            local_mock: None,
            desktop,
            closed: Vec::new(),
            state_lock: Default::default(),
            checkpoint: 0,
            last_stamp: None,
            recovery_error,
            revision: 0,
            zen: false,
            full_response: false,
            timeout: 30,
            mcp: None,
            update: None,
            checking: false,
            update_phase: UpdatePhase::Idle,
            held: None,
            grpc: None,
            runner: None,
            contract: None,
            browser: None,
            repeat: None,
        };
        view.restore(w, cx);
        if recovery_error {
            view.note(
                "Could not open encrypted session. Recovery writes disabled.",
                true,
                cx,
            );
        }
        cx.spawn_in(w, async move |this, cx| {
            loop {
                tokio::time::sleep(Duration::from_millis(1200)).await;
                if this.update_in(cx, |v, w, cx| v.autosave(w, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.defer_in(w, |view, _, cx| {
            if let Some((text, error)) = view.services.window_ready() {
                view.note(text, error, cx);
            }
        });
        view.check_update(false, cx);
        cx.spawn(async move |this, cx| {
            loop {
                tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
                if this.update(cx, |v, cx| v.check_update(false, cx)).is_err() {
                    break;
                }
            }
        })
        .detach();
        view
    }
    fn ws(&self) -> &Workspace {
        &self.workspaces[self.workspace]
    }
    fn scope(&self) -> crate::bridge::SessionScope {
        crate::bridge::SessionScope(self.ws().id, self.environment().map(|e| e.id))
    }
    fn current(&self) -> Option<&Tab> {
        self.tabs.iter().find(|t| Some(t.id) == self.active)
    }
    fn tab(&mut self, id: Uuid) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|t| t.id == id)
    }
    fn changed(&mut self, id: Uuid, cx: &mut Cx) {
        if self.repeat.is_some_and(|r| r.0 == id) {
            self.repeat = None;
        }
        self.defer_restart();
        if self.message.as_ref().is_some_and(|(_, error)| !*error) {
            self.message = None
        }
        if let Some(tab) = self.tab(id) {
            tab.dirty = true;
            tab.revision += 1;
            tab.error = None
        }
        cx.notify();
    }
    fn note(&mut self, message: impl Into<String>, error: bool, cx: &mut Cx) {
        self.message = Some((message.into(), error));
        self.notice_id += 1;
        if !error {
            let id = self.notice_id;
            cx.spawn(async move |this, cx| {
                tokio::time::sleep(Duration::from_secs(5)).await;
                let _ = this.update(cx, |v, cx| {
                    if v.notice_id == id && v.message.is_some() {
                        v.message = None;
                        cx.notify()
                    }
                });
            })
            .detach();
        }
        cx.notify()
    }
    fn select(&mut self, id: Uuid, w: &mut Window, cx: &mut Cx) {
        if self.active != Some(id) {
            self.repeat = None;
        }
        if self.tab(id).is_none() {
            if self.ws().unloaded.contains(&id) {
                let active = self.active;
                return self.fetch_details(
                    vec![id],
                    move |v, w, cx| {
                        if v.active == active
                            && v.panel.is_none()
                            && !v.runner_visible()
                            && v.browser.is_none()
                        {
                            v.select(id, w, cx);
                        }
                    },
                    w,
                    cx,
                );
            }
            let Some((folder, r)) = locate(&self.ws().collections, id) else {
                return;
            };
            let t = Tab::new(r.clone(), Some(folder), true, w, cx);
            self.tabs.push(t);
            self.expanded.insert(folder);
        }
        self.active = Some(id);
        if let Some(i) = self.tabs.iter().position(|tab| tab.id == id) {
            self.tab_scroll.scroll_to_item(i)
        }
        self.message = None;
        w.focus(&self.root, cx);
        cx.notify();
    }
    fn draft(&mut self, req: Request, folder: Option<Uuid>, w: &mut Window, cx: &mut Cx) {
        let t = Tab::new(req, folder, false, w, cx);
        self.repeat = None;
        self.active = Some(t.id);
        self.message = None;
        focus(&t.url, w, cx);
        self.tabs.push(t);
        self.tab_scroll.scroll_to_item(self.tabs.len() - 1);
        cx.notify();
    }
    fn remove_tab(&mut self, id: Uuid, w: &mut Window, cx: &mut Cx) {
        if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
            if self.tabs[i].saved && locate(&self.ws().collections, id).is_some() {
                self.closed.push(session::Opened {
                    id,
                    folder: self.tabs[i].folder,
                    draft: None,
                });
                if self.closed.len() > 24 {
                    self.closed.remove(0);
                }
            }
            self.desktop.pinned.remove(&id);
            if self.repeat.is_some_and(|r| r.0 == id) {
                self.repeat = None;
            }
            self.tabs.remove(i);
            if self.active == Some(id) {
                self.active = self.tabs.get(i).or_else(|| self.tabs.last()).map(|t| t.id);
                w.focus(&self.root, cx);
            }
        }
        cx.notify()
    }
    fn close(&mut self, id: Uuid, w: &mut Window, cx: &mut Cx) {
        if self.writing {
            return self.note("Wait for Save to finish", false, cx);
        }
        let Some(t) = self.tab(id) else { return };
        if !t.dirty {
            return self.remove_tab(id, w, cx);
        }
        let prompt = w.prompt(
            PromptLevel::Warning,
            "Save changes before closing?",
            Some(&read(&t.name, cx)),
            &["Save", "Discard", "Cancel"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            let choice = prompt.await;
            let _ = this.update_in(cx, |v, w, cx| match choice {
                Ok(0) => v.save(id, true, w, cx),
                Ok(1) => v.remove_tab(id, w, cx),
                _ => (),
            });
        })
        .detach();
    }
    pub(crate) fn should_close(&mut self, w: &mut Window, cx: &mut Cx) -> bool {
        if self.runner_busy()
            || self.writing
            || matches!(self.update_phase, UpdatePhase::Restarting)
        {
            self.note("Please wait for the operation to finish", false, cx);
            return false;
        }
        if self.editing_panel()
            || self.contract.as_ref().is_some_and(|s| s.dirty)
            || (self.tabs.iter().any(|t| t.dirty)
                && (self.desktop.no_restore || self.recovery_error || self.desktop.no_drafts))
        {
            let prompt = w.prompt(
                PromptLevel::Warning,
                "Discard unsaved changes and quit?",
                None,
                &["Keep editing", "Discard and quit"],
                cx,
            );
            cx.spawn_in(w, async move |this, cx| {
                if matches!(prompt.await, Ok(1)) {
                    let _ = this.update_in(cx, |v, w, cx| {
                        if v.flush_session(w, cx, true) {
                            cx.quit()
                        }
                    });
                }
            })
            .detach();
            return false;
        }
        self.flush_session(w, cx, false)
    }
    // Keep the tree stable until the write commits. Tabs can still be edited.
    fn write<T: 'static>(
        &mut self,
        operation: impl Future<Output = Result<T, StorageError>> + 'static,
        after: impl FnOnce(&mut Self, T, &mut Window, &mut Cx) + 'static,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.writing {
            return self.note("Save in progress. Try again shortly.", false, cx);
        }
        self.defer_restart();
        self.writing = true;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = operation.await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.writing = false;
                match result {
                    Ok(value) => {
                        v.saved_revision = v.saved_revision.wrapping_add(1);
                        v.inherited.take();
                        v.note("Saved", false, cx);
                        after(v, value, w, cx);
                    }
                    Err(e) => {
                        let message = format!("Save failed. {e}");
                        if v.editing_panel() {
                            return v.panel_error(&message, cx);
                        }
                        v.note(message, true, cx);
                    }
                }
            });
        })
        .detach();
    }
    fn persist(
        &mut self,
        ws: Workspace,
        after: impl FnOnce(&mut Self, &mut Window, &mut Cx) + 'static,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let services = self.services.clone();
        self.write(
            async move {
                services.save_workspace(ws.clone()).await?;
                Ok(ws)
            },
            move |v, ws, w, cx| {
                if let Some(summary) = v.directory.iter_mut().find(|row| row.id == ws.id) {
                    summary.name.clone_from(&ws.name);
                } else {
                    v.directory.push((&ws).into());
                }
                if let Some(index) = v.workspaces.iter().position(|x| x.id == ws.id) {
                    v.workspaces[index] = ws
                } else {
                    v.workspaces.push(ws)
                }
                after(v, w, cx);
                // An import may finish while another tab is being edited. The directory
                // retains its entry even when we cannot activate it immediately.
                if v.workspaces.len() > 2 {
                    let active = v.ws().id;
                    v.workspaces.retain(|ws| ws.id == active);
                    v.workspace = 0;
                }
            },
            w,
            cx,
        )
    }
    fn saved(
        &mut self,
        id: Uuid,
        folder: Uuid,
        rev: u64,
        close: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.expanded.insert(folder);
        if let Some(t) = self.tab(id) {
            t.folder = Some(folder);
            t.saved = true;
            t.dirty = t.revision != rev;
            if close && !t.dirty {
                self.remove_tab(id, w, cx)
            }
        }
        cx.notify()
    }
    fn save(&mut self, id: Uuid, close: bool, w: &mut Window, cx: &mut Cx) {
        if self.writing {
            return self.note("Save in progress. Try again shortly.", false, cx);
        }
        let Some(t) = self.tab(id) else { return };
        let (r, rev, folder, saved) = (t.snapshot(cx), t.revision, t.folder, t.saved);
        if r.name.is_empty() {
            return self.note("Enter a request name", true, cx);
        }
        if !saved {
            if folder.is_none() && !self.ws().collections.is_empty() {
                return self.show(Menu::Destination(id, close), w, cx);
            }
            let dest = folder.unwrap_or_else(Uuid::new_v4);
            return self.edit(
                WorkspaceEdit::AddRequest {
                    folder: dest,
                    create_folder: folder.is_none(),
                    request: Box::new(r),
                },
                move |v, w, cx| v.saved(id, dest, rev, close, w, cx),
                w,
                cx,
            );
        }
        let Some(folder) = folder else { return };
        let ws = self.ws().id;
        let services = self.services.clone();
        self.writing = true;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = services.update_request(ws, folder, r.clone()).await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.writing = false;
                if let Err(e) = result {
                    return v.note(format!("Save failed · {e}"), true, cx);
                }
                if let Some(parent) = folder_mut(&mut v.workspaces[v.workspace].collections, folder)
                    && let Some(old) = parent.requests.iter_mut().find(|x| x.id == id)
                {
                    v.saved_revision = v.saved_revision.wrapping_add(1);
                    *old = r
                }
                v.saved(id, folder, rev, close, w, cx);
                let changed = v.tab(id).is_some_and(|t| t.dirty);
                v.note(
                    if changed {
                        "Previous revision saved · newer changes pending"
                    } else {
                        "Saved"
                    },
                    false,
                    cx,
                );
            });
        })
        .detach()
    }
    fn move_folder(&mut self, id: Uuid, parent: Option<Uuid>, w: &mut Window, cx: &mut Cx) {
        if parent == Some(id) {
            return;
        }
        if let Some(parent) = parent
            && edits::folder(&self.ws().collections, id)
                .is_some_and(|node| edits::folder(&node.collections, parent).is_some())
        {
            return self.note("A folder cannot contain itself", true, cx);
        }
        self.edit(
            WorkspaceEdit::MoveFolder(id, parent),
            move |v, _, _| {
                if let Some(parent) = parent {
                    v.expanded.insert(parent);
                }
            },
            w,
            cx,
        )
    }
    fn move_to(
        &mut self,
        id: Uuid,
        source: Uuid,
        target: Uuid,
        before: Option<Uuid>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if before == Some(id) {
            return;
        }
        let placement = RequestPlacement {
            workspace: self.ws().id,
            request: id,
            source,
            target,
            before,
        };
        let services = self.services.clone();
        self.write(
            async move { services.move_request(placement).await },
            move |v, (), _, cx| {
                let nodes = &mut v.workspaces[v.workspace].collections;
                if apply_move(nodes, placement).is_none() {
                    return v.note("Request moved. Restart to reload the workspace.", true, cx);
                }
                if let Some(t) = v.tab(id) {
                    t.folder = Some(target)
                }
                v.expanded.insert(target);
            },
            w,
            cx,
        )
    }
    fn delete(&mut self, id: Uuid, w: &mut Window, cx: &mut Cx) {
        let prompt = w.prompt(
            PromptLevel::Warning,
            "Delete this request and its unsaved changes?",
            None,
            &["Cancel", "Delete"],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if matches!(prompt.await, Ok(1)) {
                let _ = this.update_in(cx, |v, w, cx| {
                    if let Some((folder, _)) = locate(&v.ws().collections, id) {
                        v.edit(
                            WorkspaceEdit::DeleteRequest {
                                folder,
                                request: id,
                            },
                            move |v, w, cx| v.remove_tab(id, w, cx),
                            w,
                            cx,
                        )
                    }
                });
            }
        })
        .detach()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn move_preserves_the_request_on_missing_or_stale_folders() {
        let mut root = Collection::new("Orders");
        let child = Collection::new("Archive");
        let (source, target) = (root.id, child.id);
        root.collections.push(child);
        let request = transfer::blank();
        let id = request.id;
        root.requests.push(request);
        let mut nodes = [root];

        let mut placement = RequestPlacement {
            workspace: Uuid::new_v4(),
            request: id,
            source,
            target: Uuid::new_v4(),
            before: None,
        };
        assert!(apply_move(&mut nodes, placement).is_none());
        assert_eq!(locate(&nodes, id).unwrap().0, source);
        placement.target = target;
        apply_move(&mut nodes, placement).unwrap();
        placement.target = source;
        assert!(apply_move(&mut nodes, placement).is_none());
        assert!(nodes[0].requests.is_empty());
        assert_eq!(locate(&nodes, id).unwrap().0, target);
        placement.source = target;
        apply_move(&mut nodes, placement).unwrap();
        assert_eq!(nodes[0].requests[0].id, id);
    }

    #[test]
    fn dropping_before_a_later_request_accounts_for_the_removed_row() {
        let mut folder = Collection::new("Orders");
        let [a, b, c] = std::array::from_fn(|_| transfer::blank());
        let ids = [a.id, b.id, c.id];
        let mut placement = RequestPlacement {
            workspace: Uuid::new_v4(),
            request: a.id,
            source: folder.id,
            target: folder.id,
            before: Some(Uuid::new_v4()),
        };
        folder.requests.extend([a, b, c]);
        let mut nodes = [folder];
        assert!(apply_move(&mut nodes, placement).is_none());
        placement.before = Some(ids[2]);
        apply_move(&mut nodes, placement).unwrap();
        let order: Vec<_> = nodes[0].requests.iter().map(|r| r.id).collect();
        assert_eq!(order, [ids[1], ids[0], ids[2]]);
    }
}
