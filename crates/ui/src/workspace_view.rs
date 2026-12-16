use std::collections::HashSet;

use gpui::{
    App, Context, Entity, Hsla, InteractiveElement, IntoElement, MouseButton, MouseMoveEvent,
    MouseUpEvent, ParentElement, Render, SharedString, Styled, Window, div, prelude::*, px,
};
use insomnia_application::contracts::ExecutionResponse;
use insomnia_domain::{
    ApiKeyLocation, Auth, Body, Collection, Environment, Header, Headers, QueryParam, Request,
    SomniaMethod, Workspace,
};
use uuid::Uuid;

use crate::{bridge::SharedServices, text_field::TextField, theme::Theme};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RequestTab {
    Params,
    Headers,
    Body,
    Auth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResponseTab {
    Pretty,
    Raw,
    Headers,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AuthKind {
    None,
    Bearer,
    Basic,
    ApiKey,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResizePane {
    LeftSidebar,
    RightResponse,
}

#[derive(Debug, Clone)]
struct OpenRequestTab {
    collection_id: Uuid,
    request: Request,
    dirty: bool,
}

const METHODS: [SomniaMethod; 7] = [
    SomniaMethod::Get,
    SomniaMethod::Post,
    SomniaMethod::Put,
    SomniaMethod::Patch,
    SomniaMethod::Delete,
    SomniaMethod::Head,
    SomniaMethod::Options,
];

const SIDEBAR_MIN_WIDTH: f32 = 210.0;
const SIDEBAR_MAX_WIDTH: f32 = 520.0;
const RESPONSE_MIN_WIDTH: f32 = 300.0;
const RESPONSE_MAX_WIDTH: f32 = 860.0;

pub struct InsomniaAppView {
    services: SharedServices,
    theme: Theme,

    workspaces: Vec<Workspace>,
    active_workspace_id: Option<Uuid>,
    selected_collection_id: Option<Uuid>,
    selected_request_id: Option<Uuid>,
    expanded_collections: HashSet<Uuid>,

    open_tabs: Vec<OpenRequestTab>,
    active_tab_id: Option<Uuid>,

    sidebar_width: f32,
    response_width: f32,
    resizing_pane: Option<ResizePane>,

    draft_request: Option<Request>,
    name_input: Entity<TextField>,
    url_input: Entity<TextField>,
    body_input: Entity<TextField>,
    new_item_input: Entity<TextField>,

    bearer_input: Entity<TextField>,
    basic_user_input: Entity<TextField>,
    basic_pass_input: Entity<TextField>,
    api_key_name_input: Entity<TextField>,
    api_key_val_input: Entity<TextField>,
    auth_kind: AuthKind,
    api_key_location: ApiKeyLocation,

    param_key_input: Entity<TextField>,
    param_val_input: Entity<TextField>,
    header_key_input: Entity<TextField>,
    header_val_input: Entity<TextField>,

    request_tab: RequestTab,
    response_tab: ResponseTab,

    is_sending: bool,
    last_response: Option<ExecutionResponse>,
    status_banner: Option<(String, bool)>,
}

impl InsomniaAppView {
    pub fn new(
        services: SharedServices,
        initial_workspaces: Vec<Workspace>,
        cx: &mut Context<Self>,
    ) -> Self {
        let name_input = cx.new(|cx| TextField::new(cx, "Request name..."));
        let url_input = cx.new(|cx| TextField::new(cx, "https://api.example.com/v1/users"));
        let body_input = cx.new(|cx| TextField::new(cx, r#"{"hello": "world"}"#).multiline(true));
        let new_item_input = cx.new(|cx| TextField::new(cx, "New folder / request name..."));

        let bearer_input = cx.new(|cx| TextField::new(cx, "Bearer token or {{token}}..."));
        let basic_user_input = cx.new(|cx| TextField::new(cx, "Username..."));
        let basic_pass_input = cx.new(|cx| TextField::new(cx, "Password..."));
        let api_key_name_input = cx.new(|cx| TextField::new(cx, "Header or query key (e.g. X-API-Key)..."));
        let api_key_val_input = cx.new(|cx| TextField::new(cx, "API key value or {{api_key}}..."));

        let param_key_input = cx.new(|cx| TextField::new(cx, "key"));
        let param_val_input = cx.new(|cx| TextField::new(cx, "value"));
        let header_key_input = cx.new(|cx| TextField::new(cx, "Header-Name"));
        let header_val_input = cx.new(|cx| TextField::new(cx, "Header value"));

        let active_workspace_id = initial_workspaces.first().map(|w| w.id);
        let mut expanded = HashSet::new();
        if let Some(ws) = initial_workspaces.first() {
            for col in &ws.collections {
                expanded.insert(col.id);
            }
        }

        let mut view = Self {
            services,
            theme: Theme::default(),
            workspaces: initial_workspaces,
            active_workspace_id,
            selected_collection_id: None,
            selected_request_id: None,
            expanded_collections: expanded,
            open_tabs: Vec::new(),
            active_tab_id: None,
            sidebar_width: 280.0,
            response_width: 460.0,
            resizing_pane: None,
            draft_request: None,
            name_input,
            url_input,
            body_input,
            new_item_input,
            bearer_input,
            basic_user_input,
            basic_pass_input,
            api_key_name_input,
            api_key_val_input,
            auth_kind: AuthKind::None,
            api_key_location: ApiKeyLocation::Header,
            param_key_input,
            param_val_input,
            header_key_input,
            header_val_input,
            request_tab: RequestTab::Params,
            response_tab: ResponseTab::Pretty,
            is_sending: false,
            last_response: None,
            status_banner: None,
        };

        if let Some((col_id, req)) = view
            .active_workspace()
            .and_then(|ws| find_first_request(&ws.collections))
            .map(|(c, r)| (c, r.clone()))
        {
            view.open_or_select_request(col_id, req, cx);
        }

        view
    }

    fn active_workspace(&self) -> Option<&Workspace> {
        let id = self.active_workspace_id?;
        self.workspaces.iter().find(|w| w.id == id)
    }

    fn active_environment(&self) -> Option<Environment> {
        let ws = self.active_workspace()?;
        let env_id = ws.active_environment?;
        ws.environments.iter().find(|e| e.id == env_id).cloned()
    }

    fn load_request_into_editor(&mut self, collection_id: Uuid, req: Request, cx: &mut Context<Self>) {
        self.selected_collection_id = Some(collection_id);
        self.selected_request_id = Some(req.id);
        self.active_tab_id = Some(req.id);
        self.expanded_collections.insert(collection_id);

        self.name_input
            .update(cx, |f, cx| f.set_text(req.name.clone(), cx));
        self.url_input
            .update(cx, |f, cx| f.set_text(req.url.clone(), cx));

        let body_text = match &req.body {
            Some(Body::Json(s)) | Some(Body::Raw(s)) => s.clone(),
            _ => String::new(),
        };
        self.body_input
            .update(cx, |f, cx| f.set_text(body_text, cx));

        match &req.auth {
            None => {
                self.auth_kind = AuthKind::None;
                self.bearer_input.update(cx, |f, cx| f.set_text("", cx));
                self.basic_user_input.update(cx, |f, cx| f.set_text("", cx));
                self.basic_pass_input.update(cx, |f, cx| f.set_text("", cx));
                self.api_key_name_input.update(cx, |f, cx| f.set_text("", cx));
                self.api_key_val_input.update(cx, |f, cx| f.set_text("", cx));
            }
            Some(Auth::Bearer { token }) => {
                self.auth_kind = AuthKind::Bearer;
                self.bearer_input
                    .update(cx, |f, cx| f.set_text(token.clone(), cx));
                self.basic_user_input.update(cx, |f, cx| f.set_text("", cx));
                self.basic_pass_input.update(cx, |f, cx| f.set_text("", cx));
                self.api_key_name_input.update(cx, |f, cx| f.set_text("", cx));
                self.api_key_val_input.update(cx, |f, cx| f.set_text("", cx));
            }
            Some(Auth::Basic { username, password }) => {
                self.auth_kind = AuthKind::Basic;
                self.basic_user_input
                    .update(cx, |f, cx| f.set_text(username.clone(), cx));
                self.basic_pass_input
                    .update(cx, |f, cx| f.set_text(password.clone(), cx));
                self.bearer_input.update(cx, |f, cx| f.set_text("", cx));
                self.api_key_name_input.update(cx, |f, cx| f.set_text("", cx));
                self.api_key_val_input.update(cx, |f, cx| f.set_text("", cx));
            }
            Some(Auth::ApiKey {
                key,
                value,
                location,
            }) => {
                self.auth_kind = AuthKind::ApiKey;
                self.api_key_location = *location;
                self.api_key_name_input
                    .update(cx, |f, cx| f.set_text(key.clone(), cx));
                self.api_key_val_input
                    .update(cx, |f, cx| f.set_text(value.clone(), cx));
                self.bearer_input.update(cx, |f, cx| f.set_text("", cx));
                self.basic_user_input.update(cx, |f, cx| f.set_text("", cx));
                self.basic_pass_input.update(cx, |f, cx| f.set_text("", cx));
            }
        }

        self.draft_request = Some(req);
        self.last_response = None;
        cx.notify();
    }

    fn open_or_select_request(&mut self, collection_id: Uuid, req: Request, cx: &mut Context<Self>) {
        if !self.open_tabs.iter().any(|t| t.request.id == req.id) {
            self.open_tabs.push(OpenRequestTab {
                collection_id,
                request: req.clone(),
                dirty: false,
            });
        }
        self.load_request_into_editor(collection_id, req, cx);
    }

    fn select_tab(&mut self, request_id: Uuid, cx: &mut Context<Self>) {
        if let Some(tab) = self.open_tabs.iter().find(|t| t.request.id == request_id).cloned() {
            self.load_request_into_editor(tab.collection_id, tab.request, cx);
        }
    }

    fn close_tab(&mut self, request_id: Uuid, cx: &mut Context<Self>) {
        let Some(pos) = self.open_tabs.iter().position(|t| t.request.id == request_id) else {
            return;
        };
        self.open_tabs.remove(pos);

        if self.active_tab_id == Some(request_id) {
            if let Some(next_tab) = self
                .open_tabs
                .get(pos)
                .or_else(|| pos.checked_sub(1).and_then(|i| self.open_tabs.get(i)))
                .cloned()
            {
                self.load_request_into_editor(next_tab.collection_id, next_tab.request, cx);
            } else {
                self.active_tab_id = None;
                self.selected_request_id = None;
                self.draft_request = None;
                self.last_response = None;
                cx.notify();
            }
        } else {
            cx.notify();
        }
    }

    fn sync_draft_from_inputs(&mut self, cx: &App) -> Option<Request> {
        let mut req = self.draft_request.clone()?;
        let name = self.name_input.read(cx).text().trim().to_string();
        if !name.is_empty() {
            req.name = name;
        }
        req.url = self.url_input.read(cx).text().trim().to_string();

        let body_str = self.body_input.read(cx).text().to_string();
        if body_str.trim().is_empty() {
            req.body = None;
        } else {
            req.body = Some(Body::Json(body_str));
        }

        req.auth = match self.auth_kind {
            AuthKind::None => None,
            AuthKind::Bearer => {
                let token = self.bearer_input.read(cx).text().trim().to_string();
                if token.is_empty() {
                    None
                } else {
                    Some(Auth::Bearer { token })
                }
            }
            AuthKind::Basic => {
                let username = self.basic_user_input.read(cx).text().to_string();
                let password = self.basic_pass_input.read(cx).text().to_string();
                if username.is_empty() && password.is_empty() {
                    None
                } else {
                    Some(Auth::Basic { username, password })
                }
            }
            AuthKind::ApiKey => {
                let key = self.api_key_name_input.read(cx).text().trim().to_string();
                let value = self.api_key_val_input.read(cx).text().to_string();
                if key.is_empty() && value.is_empty() {
                    None
                } else {
                    Some(Auth::ApiKey {
                        key,
                        value,
                        location: self.api_key_location,
                    })
                }
            }
        };

        self.draft_request = Some(req.clone());
        if let Some(tab) = self.open_tabs.iter_mut().find(|t| t.request.id == req.id) {
            tab.request = req.clone();
            tab.dirty = true;
        }
        Some(req)
    }

    fn cycle_method(&mut self, cx: &mut Context<Self>) {
        if let Some(req) = &mut self.draft_request {
            let idx = METHODS.iter().position(|m| m == &req.method).unwrap_or(0);
            req.method = METHODS[(idx + 1) % METHODS.len()].clone();
            if let Some(tab) = self.open_tabs.iter_mut().find(|t| t.request.id == req.id) {
                tab.request.method = req.method.clone();
                tab.dirty = true;
            }
            cx.notify();
        }
    }

    fn save_current_request(&mut self, cx: &mut Context<Self>) {
        let (Some(ws_id), Some(col_id)) = (self.active_workspace_id, self.selected_collection_id)
        else {
            return;
        };
        let Some(req) = self.sync_draft_from_inputs(cx) else {
            return;
        };
        let saved_req_id = req.id;

        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            let res = services.update_request(ws_id, col_id, req).await;
            let workspaces = services.load_workspaces().await;

            let _ = this.update(cx, |view, cx| {
                match (res, workspaces) {
                    (Ok(()), Ok(list)) => {
                        view.workspaces = list;
                        if let Some(tab) =
                            view.open_tabs.iter_mut().find(|t| t.request.id == saved_req_id)
                        {
                            tab.dirty = false;
                        }
                        view.status_banner = Some(("Saved to SQLite".into(), false));
                    }
                    (Err(e), _) | (_, Err(e)) => {
                        view.status_banner = Some((format!("Save failed: {e}"), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn send_current_request(&mut self, cx: &mut Context<Self>) {
        if self.is_sending {
            return;
        }
        let Some(req) = self.sync_draft_from_inputs(cx) else {
            return;
        };
        let saved_req_id = req.id;
        let env = self.active_environment();
        let ws_col = self.active_workspace_id.zip(self.selected_collection_id);

        self.is_sending = true;
        self.status_banner = None;
        cx.notify();

        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            if let Some((ws_id, col_id)) = ws_col {
                let _ = services.update_request(ws_id, col_id, req.clone()).await;
            }
            let exec_res = services.execute_request(req, env).await;
            let refreshed = services.load_workspaces().await;

            let _ = this.update(cx, |view, cx| {
                view.is_sending = false;
                if let Ok(list) = refreshed {
                    view.workspaces = list;
                }
                if let Some(tab) =
                    view.open_tabs.iter_mut().find(|t| t.request.id == saved_req_id)
                {
                    tab.dirty = false;
                }
                match exec_res {
                    Ok(resp) => {
                        view.last_response = Some(resp);
                        view.status_banner = None;
                    }
                    Err(err) => {
                        view.status_banner = Some((err.to_string(), true));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn create_collection_action(&mut self, cx: &mut Context<Self>) {
        let Some(ws_id) = self.active_workspace_id else {
            return;
        };
        let raw = self.new_item_input.read(cx).text().trim().to_string();
        let name = if raw.is_empty() {
            "New Collection".to_string()
        } else {
            raw
        };
        self.new_item_input.update(cx, |f, cx| f.set_text("", cx));

        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            if let Ok(col) = services.create_collection(ws_id, name).await
                && let Ok(list) = services.load_workspaces().await
            {
                let _ = this.update(cx, |view, cx| {
                    view.workspaces = list;
                    view.expanded_collections.insert(col.id);
                    view.selected_collection_id = Some(col.id);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn create_request_in_collection(&mut self, collection_id: Uuid, cx: &mut Context<Self>) {
        let Some(ws_id) = self.active_workspace_id else {
            return;
        };
        let raw = self.new_item_input.read(cx).text().trim().to_string();
        let name = if raw.is_empty() {
            "New Request".to_string()
        } else {
            raw
        };
        self.new_item_input.update(cx, |f, cx| f.set_text("", cx));

        let new_req = Request {
            id: Uuid::new_v4(),
            name,
            method: SomniaMethod::Get,
            url: "https://httpbin.org/get".into(),
            headers: Headers {
                entries: vec![Header {
                    name: "Accept".into(),
                    value: "application/json".into(),
                    enabled: true,
                }],
            },
            query: Vec::new(),
            body: None,
            auth: None,
        };

        let services = self.services.clone();
        let req_clone = new_req.clone();
        cx.spawn(async move |this, cx| {
            if services
                .create_request(ws_id, collection_id, req_clone.clone())
                .await
                .is_ok()
                && let Ok(list) = services.load_workspaces().await
            {
                let _ = this.update(cx, |view, cx| {
                    view.workspaces = list;
                    view.open_or_select_request(collection_id, req_clone, cx);
                });
            }
        })
        .detach();
    }

    fn delete_request_action(
        &mut self,
        collection_id: Uuid,
        request_id: Uuid,
        cx: &mut Context<Self>,
    ) {
        let Some(ws_id) = self.active_workspace_id else {
            return;
        };
        let services = self.services.clone();
        cx.spawn(async move |this, cx| {
            if services
                .delete_request(ws_id, collection_id, request_id)
                .await
                .is_ok()
                && let Ok(list) = services.load_workspaces().await
            {
                let _ = this.update(cx, |view, cx| {
                    view.workspaces = list;
                    view.open_tabs.retain(|t| t.request.id != request_id);
                    if view.selected_request_id == Some(request_id) {
                        view.selected_request_id = None;
                        view.draft_request = None;
                        view.active_tab_id = None;
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn add_query_param(&mut self, cx: &mut Context<Self>) {
        let key = self.param_key_input.read(cx).text().trim().to_string();
        let val = self.param_val_input.read(cx).text().trim().to_string();
        if key.is_empty() {
            return;
        }
        if let Some(req) = &mut self.draft_request {
            req.query.push(QueryParam {
                name: key,
                value: val,
                enabled: true,
            });
            self.param_key_input.update(cx, |f, cx| f.set_text("", cx));
            self.param_val_input.update(cx, |f, cx| f.set_text("", cx));
            cx.notify();
        }
    }

    fn add_header(&mut self, cx: &mut Context<Self>) {
        let key = self.header_key_input.read(cx).text().trim().to_string();
        let val = self.header_val_input.read(cx).text().trim().to_string();
        if key.is_empty() {
            return;
        }
        if let Some(req) = &mut self.draft_request {
            req.headers.entries.push(Header {
                name: key,
                value: val,
                enabled: true,
            });
            self.header_key_input.update(cx, |f, cx| f.set_text("", cx));
            self.header_val_input.update(cx, |f, cx| f.set_text("", cx));
            cx.notify();
        }
    }

    fn handle_mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(pane) = self.resizing_pane else {
            return;
        };
        let x: f32 = event.position.x.into();
        match pane {
            ResizePane::LeftSidebar => {
                self.sidebar_width = x.clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH);
                cx.notify();
            }
            ResizePane::RightResponse => {
                let win_w: f32 = event.position.x.into();
                // Approximate right width from cursor position; refine using window width in render/event
                let _ = win_w;
            }
        }
    }

    fn handle_mouse_move_with_window(
        &mut self,
        event: &MouseMoveEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.resizing_pane else {
            return;
        };
        let x: f32 = event.position.x.into();
        match pane {
            ResizePane::LeftSidebar => {
                self.sidebar_width = x.clamp(SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH);
                cx.notify();
            }
            ResizePane::RightResponse => {
                let total_w: f32 = window.viewport_size().width.into();
                let next_right = (total_w - x).clamp(RESPONSE_MIN_WIDTH, RESPONSE_MAX_WIDTH);
                self.response_width = next_right;
                cx.notify();
            }
        }
    }

    fn handle_mouse_up(&mut self, _event: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.resizing_pane.take().is_some() {
            cx.notify();
        }
    }

    fn method_color(&self, method: &SomniaMethod) -> Hsla {
        match method {
            SomniaMethod::Get => self.theme.method_get,
            SomniaMethod::Post => self.theme.method_post,
            SomniaMethod::Put => self.theme.method_put,
            SomniaMethod::Patch => self.theme.method_patch,
            SomniaMethod::Delete => self.theme.method_delete,
            SomniaMethod::Head | SomniaMethod::Options => self.theme.method_other,
        }
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let ws_name = self
            .active_workspace()
            .map(|w| w.name.clone())
            .unwrap_or_else(|| "No Workspace".into());

        let env_name = self
            .active_environment()
            .map(|e| e.name)
            .unwrap_or_else(|| "No Environment".into());

        let collections = self
            .active_workspace()
            .map(|w| w.collections.clone())
            .unwrap_or_default();

        div()
            .w(px(self.sidebar_width))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.bg_sidebar)
            .child(
                div()
                    .px_3()
                    .py_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .text_color(theme.text_primary)
                                    .child(ws_name),
                            )
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(theme.bg_elevated)
                                    .text_xs()
                                    .text_color(theme.accent)
                                    .child(env_name),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(div().flex_1().child(self.new_item_input.clone()))
                            .child(
                                div()
                                    .id("btn-new-col")
                                    .px_2p5()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(theme.bg_elevated)
                                    .hover(|s| s.bg(theme.bg_hover).cursor_pointer())
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .child("+ Folder")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.create_collection_action(cx);
                                        }),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .p_2()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .overflow_hidden()
                    .children(
                        collections
                            .into_iter()
                            .map(|col| self.render_collection_node(col, 0, cx)),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .py_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child("SQLite WAL Ready")
                    .child(format!("{}px", self.sidebar_width as i32)),
            )
    }

    fn render_resize_handle(&self, id: &'static str, pane: ResizePane, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let active = self.resizing_pane == Some(pane);
        div()
            .id(id)
            .w(px(4.0))
            .h_full()
            .bg(if active {
                theme.accent
            } else {
                theme.border
            })
            .hover(|s| s.bg(theme.accent).cursor_col_resize())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.resizing_pane = Some(pane);
                    cx.notify();
                }),
            )
    }

    fn render_collection_node(
        &self,
        col: Collection,
        depth: usize,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let theme = self.theme;
        let col_id = col.id;
        let is_expanded = self.expanded_collections.contains(&col_id);
        let indent = px((depth * 14) as f32);

        let mut container = div().flex().flex_col().gap_0p5();

        container = container.child(
            div()
                .id(SharedString::from(format!("col-{col_id}")))
                .pl(indent + px(6.0))
                .pr_1p5()
                .py_1()
                .rounded_md()
                .flex()
                .items_center()
                .justify_between()
                .hover(|s| s.bg(theme.bg_hover).cursor_pointer())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        if this.expanded_collections.contains(&col_id) {
                            this.expanded_collections.remove(&col_id);
                        } else {
                            this.expanded_collections.insert(col_id);
                        }
                        this.selected_collection_id = Some(col_id);
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .text_xs()
                        .font_weight(gpui::FontWeight::MEDIUM)
                        .text_color(theme.text_secondary)
                        .child(if is_expanded { "▾" } else { "▸" })
                        .child(col.name),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("add-req-{col_id}")))
                        .px_1p5()
                        .py_0p5()
                        .rounded_sm()
                        .hover(|s| s.bg(theme.bg_selected))
                        .text_xs()
                        .text_color(theme.text_muted)
                        .child("+")
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.create_request_in_collection(col_id, cx);
                            }),
                        ),
                ),
        );

        if is_expanded {
            for child_col in col.collections {
                container = container.child(self.render_collection_node(child_col, depth + 1, cx));
            }

            for req in col.requests {
                let req_id = req.id;
                let is_selected = self.selected_request_id == Some(req_id);
                let method_label = method_short_label(&req.method);
                let method_col = self.method_color(&req.method);
                let req_clone = req.clone();

                container = container.child(
                    div()
                        .id(SharedString::from(format!("req-{req_id}")))
                        .pl(indent + px(18.0))
                        .pr_1p5()
                        .py_1()
                        .rounded_md()
                        .bg(if is_selected {
                            theme.bg_selected
                        } else {
                            gpui::transparent_black()
                        })
                        .hover(|s| {
                            if is_selected {
                                s.bg(theme.bg_selected).cursor_pointer()
                            } else {
                                s.bg(theme.bg_hover).cursor_pointer()
                            }
                        })
                        .flex()
                        .items_center()
                        .justify_between()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                this.open_or_select_request(col_id, req_clone.clone(), cx);
                            }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .overflow_hidden()
                                .child(
                                    div()
                                        .w(px(36.0))
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::BOLD)
                                        .text_color(method_col)
                                        .child(method_label),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(if is_selected {
                                            theme.text_primary
                                        } else {
                                            theme.text_secondary
                                        })
                                        .child(req.name),
                                ),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("del-req-{req_id}")))
                                .px_1()
                                .rounded_sm()
                                .hover(|s| s.text_color(theme.danger))
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child("×")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.delete_request_action(col_id, req_id, cx);
                                    }),
                                ),
                        ),
                );
            }
        }

        container.into_any_element()
    }

    fn render_tabs_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        div()
            .w_full()
            .h(px(36.0))
            .px_2()
            .bg(theme.bg_sidebar)
            .border_b_1()
            .border_color(theme.border)
            .flex()
            .items_center()
            .gap_1()
            .overflow_hidden()
            .children(self.open_tabs.iter().map(|tab| {
                let req_id = tab.request.id;
                let is_active = self.active_tab_id == Some(req_id);
                let m_label = method_short_label(&tab.request.method);
                let m_col = self.method_color(&tab.request.method);
                let title = if tab.dirty {
                    format!("{} •", tab.request.name)
                } else {
                    tab.request.name.clone()
                };

                div()
                    .id(SharedString::from(format!("tab-{req_id}")))
                    .h(px(28.0))
                    .px_2p5()
                    .rounded_md()
                    .bg(if is_active {
                        theme.bg_selected
                    } else {
                        theme.bg_panel
                    })
                    .border_1()
                    .border_color(if is_active {
                        theme.accent
                    } else {
                        theme.border
                    })
                    .hover(|s| s.bg(theme.bg_hover).cursor_pointer())
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.select_tab(req_id, cx);
                        }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(m_col)
                            .child(m_label),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(if is_active {
                                theme.text_primary
                            } else {
                                theme.text_secondary
                            })
                            .child(title),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("close-tab-{req_id}")))
                            .px_1()
                            .rounded_sm()
                            .hover(|s| s.bg(theme.bg_elevated).text_color(theme.danger))
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child("×")
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.close_tab(req_id, cx);
                                }),
                            ),
                    )
            }))
    }

    fn render_request_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let Some(req) = &self.draft_request else {
            return div()
                .flex_1()
                .h_full()
                .flex()
                .flex_col()
                .bg(theme.bg_app)
                .child(self.render_tabs_bar(cx))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_sm()
                        .text_color(theme.text_muted)
                        .child("Выберите запрос слева или создайте новую коллекцию (+ Folder)"),
                );
        };

        let method_text = method_full_label(&req.method);
        let method_col = self.method_color(&req.method);

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.bg_app)
            .child(self.render_tabs_bar(cx))
            .child(
                div()
                    .px_4()
                    .py_2p5()
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(div().w(px(260.0)).child(self.name_input.clone()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when_some(self.status_banner.as_ref(), |el, (msg, is_err)| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(if *is_err {
                                            theme.danger
                                        } else {
                                            theme.success
                                        })
                                        .child(msg.clone()),
                                )
                            })
                            .child(
                                div()
                                    .id("btn-save-req")
                                    .px_3()
                                    .py_1p5()
                                    .rounded_md()
                                    .bg(theme.bg_elevated)
                                    .border_1()
                                    .border_color(theme.border)
                                    .hover(|s| s.bg(theme.bg_hover).cursor_pointer())
                                    .text_xs()
                                    .font_weight(gpui::FontWeight::MEDIUM)
                                    .text_color(theme.text_primary)
                                    .child("Save")
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|this, _, _, cx| {
                                            this.save_current_request(cx);
                                        }),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .p_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("btn-method")
                            .w(px(84.0))
                            .py_1p5()
                            .px_2p5()
                            .rounded_md()
                            .bg(theme.bg_elevated)
                            .border_1()
                            .border_color(theme.border)
                            .hover(|s| s.bg(theme.bg_hover).cursor_pointer())
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_xs()
                            .font_weight(gpui::FontWeight::BOLD)
                            .text_color(method_col)
                            .child(method_text)
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.cycle_method(cx);
                                }),
                            ),
                    )
                    .child(div().flex_1().child(self.url_input.clone()))
                    .child(
                        div()
                            .id("btn-send")
                            .px_4()
                            .py_1p5()
                            .rounded_md()
                            .bg(theme.accent)
                            .hover(|s| s.bg(theme.accent_hover).cursor_pointer())
                            .text_xs()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(theme.accent_fg)
                            .child(if self.is_sending {
                                "Sending..."
                            } else {
                                "Send"
                            })
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.send_current_request(cx);
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .px_3()
                    .border_b_1()
                    .border_color(theme.border)
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(self.render_req_tab("Params", RequestTab::Params, req.query.len(), cx))
                    .child(self.render_req_tab(
                        "Headers",
                        RequestTab::Headers,
                        req.headers.entries.len(),
                        cx,
                    ))
                    .child(self.render_req_tab("Body", RequestTab::Body, 0, cx))
                    .child(self.render_req_tab("Auth", RequestTab::Auth, 0, cx)),
            )
            .child(
                div()
                    .flex_1()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .overflow_hidden()
                    .child(self.render_request_tab_body(req, cx)),
            )
    }

    fn render_req_tab(
        &self,
        label: &'static str,
        tab: RequestTab,
        count: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme;
        let active = self.request_tab == tab;
        let title = if count > 0 {
            format!("{label} ({count})")
        } else {
            label.to_string()
        };

        div()
            .id(SharedString::from(format!("req-tab-{label}")))
            .px_3()
            .py_2()
            .border_b_2()
            .border_color(if active {
                theme.accent
            } else {
                gpui::transparent_black()
            })
            .hover(|s| s.text_color(theme.text_primary).cursor_pointer())
            .text_xs()
            .font_weight(if active {
                gpui::FontWeight::SEMIBOLD
            } else {
                gpui::FontWeight::NORMAL
            })
            .text_color(if active {
                theme.text_primary
            } else {
                theme.text_secondary
            })
            .child(title)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.request_tab = tab;
                    cx.notify();
                }),
            )
    }

    fn render_auth_kind_button(
        &self,
        id: &'static str,
        label: &'static str,
        kind: AuthKind,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme;
        let selected = self.auth_kind == kind;

        div()
            .id(id)
            .px_2p5()
            .py_1()
            .rounded_md()
            .bg(if selected {
                theme.bg_selected
            } else {
                theme.bg_elevated
            })
            .border_1()
            .border_color(if selected {
                theme.accent
            } else {
                theme.border
            })
            .hover(|s| s.bg(theme.bg_hover).cursor_pointer())
            .text_xs()
            .font_weight(if selected {
                gpui::FontWeight::SEMIBOLD
            } else {
                gpui::FontWeight::NORMAL
            })
            .text_color(if selected {
                theme.text_primary
            } else {
                theme.text_secondary
            })
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.auth_kind = kind;
                    cx.notify();
                }),
            )
    }

    fn render_request_tab_body(&self, req: &Request, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = self.theme;

        match self.request_tab {
            RequestTab::Params => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().child(self.param_key_input.clone()))
                        .child(div().flex_1().child(self.param_val_input.clone()))
                        .child(
                            div()
                                .id("btn-add-param")
                                .px_3()
                                .py_1p5()
                                .rounded_md()
                                .bg(theme.bg_elevated)
                                .hover(|s| s.bg(theme.bg_hover).cursor_pointer())
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child("Add")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| this.add_query_param(cx)),
                                ),
                        ),
                )
                .children(req.query.iter().enumerate().map(|(idx, param)| {
                    let name = param.name.clone();
                    let value = param.value.clone();
                    let enabled = param.enabled;

                    div()
                        .px_3()
                        .py_1p5()
                        .rounded_md()
                        .bg(theme.bg_panel)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("toggle-param-{idx}")))
                                        .cursor_pointer()
                                        .text_color(if enabled {
                                            theme.success
                                        } else {
                                            theme.text_muted
                                        })
                                        .child(if enabled { "ON" } else { "OFF" })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                if let Some(r) = &mut this.draft_request
                                                    && let Some(p) = r.query.get_mut(idx)
                                                {
                                                    p.enabled = !p.enabled;
                                                    cx.notify();
                                                }
                                            }),
                                        ),
                                )
                                .child(div().text_color(theme.text_primary).child(name))
                                .child(div().text_color(theme.text_secondary).child(value)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("rm-param-{idx}")))
                                .px_1p5()
                                .hover(|s| s.text_color(theme.danger).cursor_pointer())
                                .text_color(theme.text_muted)
                                .child("Remove")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        if let Some(r) = &mut this.draft_request
                                            && idx < r.query.len()
                                        {
                                            r.query.remove(idx);
                                            cx.notify();
                                        }
                                    }),
                                ),
                        )
                }))
                .into_any_element(),

            RequestTab::Headers => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(div().flex_1().child(self.header_key_input.clone()))
                        .child(div().flex_1().child(self.header_val_input.clone()))
                        .child(
                            div()
                                .id("btn-add-header")
                                .px_3()
                                .py_1p5()
                                .rounded_md()
                                .bg(theme.bg_elevated)
                                .hover(|s| s.bg(theme.bg_hover).cursor_pointer())
                                .text_xs()
                                .text_color(theme.text_primary)
                                .child("Add")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(|this, _, _, cx| this.add_header(cx)),
                                ),
                        ),
                )
                .children(req.headers.entries.iter().enumerate().map(|(idx, header)| {
                    let name = header.name.clone();
                    let value = header.value.clone();
                    let enabled = header.enabled;

                    div()
                        .px_3()
                        .py_1p5()
                        .rounded_md()
                        .bg(theme.bg_panel)
                        .border_1()
                        .border_color(theme.border)
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .id(SharedString::from(format!("toggle-hdr-{idx}")))
                                        .cursor_pointer()
                                        .text_color(if enabled {
                                            theme.success
                                        } else {
                                            theme.text_muted
                                        })
                                        .child(if enabled { "ON" } else { "OFF" })
                                        .on_mouse_down(
                                            MouseButton::Left,
                                            cx.listener(move |this, _, _, cx| {
                                                if let Some(r) = &mut this.draft_request
                                                    && let Some(h) = r.headers.entries.get_mut(idx)
                                                {
                                                    h.enabled = !h.enabled;
                                                    cx.notify();
                                                }
                                            }),
                                        ),
                                )
                                .child(div().text_color(theme.accent).child(name))
                                .child(div().text_color(theme.text_secondary).child(value)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("rm-hdr-{idx}")))
                                .px_1p5()
                                .hover(|s| s.text_color(theme.danger).cursor_pointer())
                                .text_color(theme.text_muted)
                                .child("Remove")
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(move |this, _, _, cx| {
                                        if let Some(r) = &mut this.draft_request
                                            && idx < r.headers.entries.len()
                                        {
                                            r.headers.entries.remove(idx);
                                            cx.notify();
                                        }
                                    }),
                                ),
                        )
                }))
                .into_any_element(),

            RequestTab::Body => div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(theme.text_secondary)
                        .child("JSON Payload (оставьте пустым для запроса без тела):"),
                )
                .child(self.body_input.clone())
                .into_any_element(),

            RequestTab::Auth => {
                let mut block = div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.render_auth_kind_button("auth-none", "None", AuthKind::None, cx))
                            .child(self.render_auth_kind_button("auth-bearer", "Bearer", AuthKind::Bearer, cx))
                            .child(self.render_auth_kind_button("auth-basic", "Basic", AuthKind::Basic, cx))
                            .child(self.render_auth_kind_button("auth-apikey", "API Key", AuthKind::ApiKey, cx)),
                    );

                block = match self.auth_kind {
                    AuthKind::None => block.child(
                        div()
                            .text_xs()
                            .text_color(theme.text_muted)
                            .child("Авторизация не используется для этого запроса."),
                    ),
                    AuthKind::Bearer => block
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_secondary)
                                .child("Bearer Token (поддерживает переменные {{token}}):"),
                        )
                        .child(self.bearer_input.clone()),
                    AuthKind::Basic => block
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_secondary)
                                .child("HTTP Basic Auth (Username & Password):"),
                        )
                        .child(self.basic_user_input.clone())
                        .child(self.basic_pass_input.clone()),
                    AuthKind::ApiKey => {
                        let is_header = self.api_key_location == ApiKeyLocation::Header;
                        let is_query = self.api_key_location == ApiKeyLocation::Query;
                        block
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .id("apikey-loc-header")
                                            .px_2p5()
                                            .py_1()
                                            .rounded_md()
                                            .bg(if is_header {
                                                theme.bg_selected
                                            } else {
                                                theme.bg_elevated
                                            })
                                            .border_1()
                                            .border_color(if is_header {
                                                theme.accent
                                            } else {
                                                theme.border
                                            })
                                            .hover(|s| s.bg(theme.bg_hover).cursor_pointer())
                                            .text_xs()
                                            .text_color(theme.text_primary)
                                            .child("Location: Header")
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _, _, cx| {
                                                    this.api_key_location = ApiKeyLocation::Header;
                                                    cx.notify();
                                                }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .id("apikey-loc-query")
                                            .px_2p5()
                                            .py_1()
                                            .rounded_md()
                                            .bg(if is_query {
                                                theme.bg_selected
                                            } else {
                                                theme.bg_elevated
                                            })
                                            .border_1()
                                            .border_color(if is_query {
                                                theme.accent
                                            } else {
                                                theme.border
                                            })
                                            .hover(|s| s.bg(theme.bg_hover).cursor_pointer())
                                            .text_xs()
                                            .text_color(theme.text_primary)
                                            .child("Location: Query")
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(|this, _, _, cx| {
                                                    this.api_key_location = ApiKeyLocation::Query;
                                                    cx.notify();
                                                }),
                                            ),
                                    ),
                            )
                            .child(self.api_key_name_input.clone())
                            .child(self.api_key_val_input.clone())
                    }
                };

                block.into_any_element()
            }
        }
    }

    fn render_response_pane(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;

        let mut pane = div()
            .w(px(self.response_width))
            .h_full()
            .flex()
            .flex_col()
            .bg(theme.bg_sidebar);

        let Some(resp) = &self.last_response else {
            return pane.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_xs()
                    .text_color(theme.text_muted)
                    .child(if self.is_sending {
                        "Выполняется HTTP-запрос..."
                    } else {
                        "Нажмите Send, чтобы увидеть ответ сервера"
                    }),
            );
        };

        let status_color = if (200..300).contains(&resp.status) {
            theme.success
        } else if (400..600).contains(&resp.status) {
            theme.danger
        } else {
            theme.warning
        };

        let size_bytes = resp.body.len();
        let elapsed_ms = resp.elapsed.as_millis();

        pane = pane.child(
            div()
                .px_4()
                .py_3()
                .border_b_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(theme.bg_elevated)
                                .text_xs()
                                .font_weight(gpui::FontWeight::BOLD)
                                .text_color(status_color)
                                .child(format!("{} {}", resp.status, status_reason(resp.status))),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_secondary)
                                .child(format!("{elapsed_ms} ms")),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.text_muted)
                                .child(format!("{size_bytes} B")),
                        ),
                ),
        );

        pane = pane.child(
            div()
                .px_3()
                .border_b_1()
                .border_color(theme.border)
                .flex()
                .items_center()
                .gap_1()
                .child(self.render_resp_tab("Pretty", ResponseTab::Pretty, cx))
                .child(self.render_resp_tab("Raw", ResponseTab::Raw, cx))
                .child(self.render_resp_tab("Headers", ResponseTab::Headers, cx)),
        );

        let body_view: gpui::AnyElement = match self.response_tab {
            ResponseTab::Pretty => {
                let raw_text = String::from_utf8_lossy(&resp.body);
                let formatted = serde_json::from_str::<serde_json::Value>(&raw_text)
                    .and_then(|v| serde_json::to_string_pretty(&v))
                    .unwrap_or_else(|_| raw_text.into_owned());

                div()
                    .text_xs()
                    .text_color(theme.text_primary)
                    .child(formatted)
                    .into_any_element()
            }
            ResponseTab::Raw => div()
                .text_xs()
                .text_color(theme.text_secondary)
                .child(String::from_utf8_lossy(&resp.body).into_owned())
                .into_any_element(),
            ResponseTab::Headers => div()
                .flex()
                .flex_col()
                .gap_1p5()
                .children(resp.headers.iter().map(|h| {
                    div()
                        .flex()
                        .gap_2()
                        .text_xs()
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.accent)
                                .child(format!("{}:", h.name)),
                        )
                        .child(
                            div()
                                .text_color(theme.text_secondary)
                                .child(h.value.clone()),
                        )
                }))
                .into_any_element(),
        };

        pane.child(div().flex_1().p_4().overflow_hidden().child(body_view))
    }

    fn render_resp_tab(
        &self,
        label: &'static str,
        tab: ResponseTab,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let theme = self.theme;
        let active = self.response_tab == tab;

        div()
            .id(SharedString::from(format!("resp-tab-{label}")))
            .px_3()
            .py_2()
            .border_b_2()
            .border_color(if active {
                theme.accent
            } else {
                gpui::transparent_black()
            })
            .hover(|s| s.text_color(theme.text_primary).cursor_pointer())
            .text_xs()
            .text_color(if active {
                theme.text_primary
            } else {
                theme.text_secondary
            })
            .child(label)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, _, cx| {
                    this.response_tab = tab;
                    cx.notify();
                }),
            )
    }
}

impl Render for InsomniaAppView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_row()
            .bg(self.theme.bg_app)
            .text_color(self.theme.text_primary)
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, win, cx| {
                this.handle_mouse_move_with_window(ev, win, cx);
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseUpEvent, _, cx| {
                    this.handle_mouse_up(ev, cx);
                }),
            )
            .child(self.render_sidebar(cx))
            .child(self.render_resize_handle("resize-left", ResizePane::LeftSidebar, cx))
            .child(self.render_request_pane(cx))
            .child(self.render_resize_handle("resize-right", ResizePane::RightResponse, cx))
            .child(self.render_response_pane(cx))
    }
}

fn find_first_request(collections: &[Collection]) -> Option<(Uuid, &Request)> {
    for col in collections {
        if let Some(first) = col.requests.first() {
            return Some((col.id, first));
        }
        if let Some(found) = find_first_request(&col.collections) {
            return Some(found);
        }
    }
    None
}

fn method_short_label(method: &SomniaMethod) -> &'static str {
    match method {
        SomniaMethod::Get => "GET",
        SomniaMethod::Post => "POST",
        SomniaMethod::Put => "PUT",
        SomniaMethod::Patch => "PTCH",
        SomniaMethod::Delete => "DEL",
        SomniaMethod::Head => "HEAD",
        SomniaMethod::Options => "OPT",
    }
}

fn method_full_label(method: &SomniaMethod) -> &'static str {
    match method {
        SomniaMethod::Get => "GET",
        SomniaMethod::Post => "POST",
        SomniaMethod::Put => "PUT",
        SomniaMethod::Patch => "PATCH",
        SomniaMethod::Delete => "DELETE",
        SomniaMethod::Head => "HEAD",
        SomniaMethod::Options => "OPTIONS",
    }
}

fn status_reason(code: u16) -> &'static str {
    match code {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        422 => "Unprocessable Entity",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "",
    }
}
