use super::{
    ClipboardItem, Cx, Form, InsomniaAppView, KeystrokeEvent, Menu, Pair, Section, Uuid, Window,
    focus, read, tab, transfer,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    OAuth,
    Transport,
    PreviewUrl,
    Capture,
    Settings,
    Shortcuts,
    Reopen,
    Pin,
    Others,
    Favorite,
    Favorites,
    Mcp,
    Zen,
    FullResponse,
    New,
    Import,
    SpecEditor,
    ImportUrl,
    Generate,
    Migrate,
    ExportCollection,
    ExportV5,
    GitSync,
    PostmanCloud,
    Export,
    Save,
    Send,
    Cancel,
    Close,
    Duplicate,
    Rename,
    FocusUrl,
    SingleAuth,
    Previous,
    Next,
    Find,
    Palette,
    Environment,
    Cookies,
    Runner,
    Repeat,
    Grpc,
    PreviewMedia,
    XPath,
    Query,
    Compare,
    History,
    FormatBody,
    Sidebar,
    Tools,
    Layout,
    Updates,
    Timeout,
    Workspace,
    Folder,
    Move,
    Delete,
    SplitQuery,
    Copy,
    MockRoutes,
    LocalMock,
    Download,
    Variables,
}
use Action::*;
pub(super) const COMMANDS: &[(Action, &str, &str)] = &[
    (OAuth, "OAuth 2.0 · Sign in or disconnect", ""),
    (Transport, "Proxy and TLS certificates…", ""),
    (PreviewUrl, "Preview resolved URL", "Ctrl+Shift+L"),
    (Capture, "Save JSONPath to environment on success", ""),
    (Settings, "Settings", "Ctrl+,"),
    (Shortcuts, "Keyboard shortcuts", ""),
    (Reopen, "Reopen closed tab", "Ctrl+Shift+T"),
    (Pin, "Pin / unpin tab", ""),
    (Others, "Close other clean tabs", ""),
    (Favorite, "Add / remove favorite", ""),
    (Favorites, "Favorites", "Ctrl+Shift+B"),
    (Mcp, "MCP tools…", ""),
    (Zen, "Toggle Zen mode", "F10"),
    (FullResponse, "Maximize / restore response", "F11"),
    (New, "New request", "Ctrl+N"),
    (Find, "Open request", "Ctrl+P"),
    (FocusUrl, "Focus URL", "Ctrl+L"),
    (Send, "Send or connect", "Ctrl+Enter"),
    (Cancel, "Cancel or disconnect", "Ctrl+Shift+Enter"),
    (Save, "Save request", "Ctrl+S"),
    (Duplicate, "Duplicate request", "Ctrl+D"),
    (Rename, "Rename request", "F2"),
    (Close, "Close tab", "Ctrl+W"),
    (Next, "Next tab", "Ctrl+Tab"),
    (Previous, "Previous tab", "Ctrl+Shift+Tab"),
    (SpecEditor, "OpenAPI editor", ""),
    (Import, "Paste cURL", "Ctrl+Shift+V"),
    (
        Migrate,
        "Import OpenAPI, Swagger, HAR, Postman or Insomnia…",
        "Ctrl+Shift+I",
    ),
    (ImportUrl, "Import specification from URL…", ""),
    (Generate, "Generate code template…", ""),
    (Export, "Copy redacted cURL", ""),
    (ExportCollection, "Export collection template for Git…", ""),
    (ExportV5, "Export Insomnia v5 template…", ""),
    (GitSync, "Git sync", ""),
    (PostmanCloud, "Postman Cloud", ""),
    (FormatBody, "Format JSON", "Ctrl+Shift+F"),
    (Runner, "Request Runner", "Ctrl+Shift+R"),
    (Repeat, "Start / stop periodic requests", ""),
    (Grpc, "gRPC client…", ""),
    (PreviewMedia, "Open PDF or audio in default viewer…", ""),
    (XPath, "Query XML with XPath…", ""),
    (Query, "Query JSON response…", ""),
    (Compare, "Compare with history", ""),
    (History, "Recent responses", "Ctrl+H"),
    (Environment, "Environments", "Ctrl+E"),
    (Cookies, "Manage session cookies", "Ctrl+Shift+K"),
    (Variables, "Insert variable", "Ctrl+Space"),
    (
        SingleAuth,
        "Send once with Digest, NTLM, AWS or OAuth 1.0…",
        "",
    ),
    (Workspace, "Switch workspace", ""),
    (Folder, "New folder", ""),
    (Move, "Move to folder", ""),
    (Delete, "Delete request…", ""),
    (SplitQuery, "Extract URL query into Params", ""),
    (Sidebar, "Toggle sidebar", "Ctrl+B"),
    (Layout, "Toggle response layout", "Ctrl+J"),
    (Timeout, "Request timeout", ""),
    (Copy, "Copy response page", ""),
    (Download, "Save response body", ""),
    (MockRoutes, "Edit local mock routes…", ""),
    (LocalMock, "Create local mock from response…", ""),
    (Updates, "Check for updates", ""),
    (Palette, "Command palette", "Ctrl+Shift+P"),
    (Tools, "Toggle request tools", "Ctrl+Shift+J"),
];

impl Action {
    pub(super) fn title(self) -> &'static str {
        COMMANDS.iter().find(|c| c.0 == self).unwrap().1
    }
}
fn normalized_key(key: &str) -> String {
    const RU: &str = "йцукенгшщзхъфывапролджэячсмитьбю";
    const EN: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.";
    let k = key.to_lowercase();
    if k.chars().count() == 1
        && let Some(i) = RU.chars().position(|c| k.starts_with(c))
    {
        return EN.chars().nth(i).unwrap().to_string();
    }
    k
}
pub(super) fn canonical(chord: &str) -> Option<String> {
    let mut parts: Vec<_> = chord.split('+').map(|x| x.trim().to_lowercase()).collect();
    let k = normalized_key(&parts.pop()?);
    let ctrl = parts.iter().any(|x| x == "ctrl");
    let shift = parts.iter().any(|x| x == "shift");
    if parts.len() != ctrl as usize + shift as usize {
        return None;
    }
    let function = k
        .strip_prefix('f')
        .and_then(|x| x.parse::<u8>().ok())
        .is_some_and(|n| (1..=12).contains(&n) && k == format!("f{n}"));
    if !(function
        || ctrl
            && (k.chars().count() == 1
                || matches!(
                    k.as_str(),
                    "tab"
                        | "enter"
                        | "space"
                        | "backspace"
                        | "delete"
                        | "up"
                        | "down"
                        | "left"
                        | "right"
                )))
    {
        return None;
    }
    let mut chars = k.chars();
    let first = chars.next()?.to_ascii_uppercase();
    Some(format!(
        "{}{}{first}{}",
        if ctrl { "Ctrl+" } else { "" },
        if shift { "Shift+" } else { "" },
        chars.as_str()
    ))
}
impl InsomniaAppView {
    pub(super) fn binding(&self, a: Action) -> &str {
        self.desktop
            .keys
            .get(&format!("{a:?}"))
            .map(String::as_str)
            .unwrap_or_else(|| {
                COMMANDS
                    .iter()
                    .find(|x| x.0 == a)
                    .map(|x| x.2)
                    .unwrap_or("")
            })
    }
    pub(super) fn rebind(&mut self, a: Action, raw: &str) -> Result<(), String> {
        let key = if raw == "-" {
            String::new()
        } else {
            canonical(raw).ok_or("Use Ctrl+K, Ctrl+Shift+K, F1–F12 or - to unbind")?
        };
        if !key.is_empty()
            && let Some((_, title, _)) = COMMANDS
                .iter()
                .find(|x| x.0 != a && self.binding(x.0).eq_ignore_ascii_case(&key))
        {
            return Err(format!("{key} already runs {title}. Unbind it first."));
        }
        self.desktop.keys.insert(format!("{a:?}"), key);
        self.revision += 1;
        Ok(())
    }
    pub(super) fn keyboard(&mut self, e: &KeystrokeEvent, w: &mut Window, cx: &mut Cx) {
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        if self.postman.as_ref().is_some_and(|s| s.visible) {
            if key == "escape" {
                self.hide_cloud(w, cx);
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        if self.git_sync.as_ref().is_some_and(|s| s.visible) {
            if key == "escape" {
                self.hide_sync(w, cx);
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        if matches!(self.update_phase, super::UpdatePhase::Restarting) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if self.contract.as_ref().is_some_and(|s| s.visible) {
            if key == "escape" {
                self.hide_contract(cx);
                cx.stop_propagation();
                w.prevent_default();
            }
            return;
        }
        if self.grpc.is_some() {
            match key {
                "escape" => self.close_rpc(w, cx),
                "enter" if m.control || m.platform => self.rpc_call(w, cx),
                _ => return,
            }
        } else if self.browser.is_some() {
            if !self.browser_key(key, m.control || m.platform, w, cx) {
                return;
            }
        } else if self.mcp.is_some() {
            if key != "escape" {
                return;
            }
            self.close_mcp(w, cx);
        } else if self.runner_visible() {
            if !self.runner_key(key, m.control, m.shift, w, cx) {
                return;
            }
        } else if self.single.is_some() {
            if key != "escape" {
                return;
            }
            self.close_single(w, cx);
        } else if self.panel.is_some() {
            if !self.panel_key(key, m.control, m.shift, w, cx) {
                return;
            }
        } else {
            if key == "escape" && (self.full_response || self.zen) {
                if self.full_response {
                    self.full_response = false
                } else {
                    self.zen = false
                }
                cx.notify();
                cx.stop_propagation();
                w.prevent_default();
                return;
            }
            if m.alt || !(m.control || m.platform || key.starts_with('f') && key.len() > 1) {
                return;
            }
            let Some(chord) = canonical(&format!(
                "{}{}{}",
                if m.control || (cfg!(target_os = "macos") && m.platform) {
                    "Ctrl+"
                } else {
                    ""
                },
                if m.shift { "Shift+" } else { "" },
                key
            )) else {
                return;
            };
            let Some(action) = COMMANDS
                .iter()
                .find(|x| self.binding(x.0).eq_ignore_ascii_case(&chord))
                .map(|x| x.0)
            else {
                return;
            };
            if self.held.as_deref() != Some(key) || matches!(action, Next | Previous) {
                self.held = Some(key.to_owned());
                self.run(action, w, cx)
            }
        }
        cx.stop_propagation();
        w.prevent_default()
    }
    pub(super) fn run(&mut self, action: Action, w: &mut Window, cx: &mut Cx) {
        if matches!(self.update_phase, super::UpdatePhase::Restarting) {
            return;
        }
        match action {
            Runner => return self.open_runner(None, w, cx),
            Settings => return self.show(Menu::Settings, w, cx),
            Shortcuts => return self.show(Menu::Keys, w, cx),
            SingleAuth => return self.open_single(w, cx),
            Reopen => return self.reopen(w, cx),
            Favorites => return self.show(Menu::Favorites, w, cx),
            Mcp => return self.open_mcp(w, cx),
            Zen => {
                self.zen = !self.zen;
                return cx.notify();
            }
            FullResponse => {
                self.full_response = !self.full_response;
                return cx.notify();
            }
            New => return self.draft(transfer::blank(), None, w, cx),
            SpecEditor => return self.edit_contract(w, cx),
            ImportUrl => return self.form(Form::ImportUrl, "", w, cx),
            Generate => return self.show(Menu::Generate, w, cx),
            Migrate => return self.import_collection(w, cx),
            ExportCollection => return self.export_collection(false, w, cx),
            ExportV5 => return self.export_collection(true, w, cx),
            GitSync => return self.open_sync(w, cx),
            PostmanCloud => return self.open_cloud(w, cx),
            Import => {
                let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
                    return self.note("Copy a cURL command first", true, cx);
                };
                return match transfer::parse_curl(&text) {
                    Ok(req) => self.draft(req, None, w, cx),
                    Err(e) => self.note(e, true, cx),
                };
            }
            Find => return self.show(Menu::Search, w, cx),
            Palette => return self.show(Menu::Commands, w, cx),
            Environment => return self.show(Menu::Environments, w, cx),
            Cookies => return self.show(Menu::Cookies, w, cx),
            Workspace => return self.show(Menu::Workspaces, w, cx),
            Grpc => return self.open_rpc(w, cx),
            PreviewMedia => return self.preview_media(w, cx),
            XPath => return self.form(Form::XPath, "/*", w, cx),
            Query => return self.form(Form::Query, "$", w, cx),
            Compare => return self.show(Menu::Compare, w, cx),
            History => return self.show(Menu::History, w, cx),
            Folder => return self.form(Form::NewFolder(None), "", w, cx),
            Timeout => return self.form(Form::Timeout, &self.timeout.to_string(), w, cx),
            Layout => {
                self.stack = !self.stack;
                return cx.notify();
            }
            Sidebar => {
                let panes = self.panes(w);
                self.sidebar = !panes.sidebar;
                if self.sidebar && panes.tools > 0. && !self.panes(w).sidebar {
                    self.desktop.tools = Some(false);
                }
                return cx.notify();
            }
            Updates => return self.check_update(true, cx),
            Send => return self.send(w, cx),
            Download => return self.download(cx),
            MockRoutes => return self.mock_routes(w, cx),
            LocalMock => return self.prepare_mock(w, cx),
            _ => (),
        }
        let Some(id) = self.active else {
            return self.note("Open a request first", false, cx);
        };
        let Some(t) = self.current() else { return };
        match action {
            Tools => {
                self.desktop.tools = Some(self.panes(w).tools == 0.);
                self.full_response = false;
                self.zen = false;
                return cx.notify();
            }
            Pin => {
                if !self.desktop.pinned.remove(&id) {
                    self.desktop.pinned.insert(id);
                }
                self.tabs
                    .sort_by_key(|t| !self.desktop.pinned.contains(&t.id));
                self.revision += 1;
                return self.select(id, w, cx);
            }
            Favorite => {
                if !t.saved {
                    return self.note("Save the request before adding it to favorites", false, cx);
                }
                return self.toggle_favorite(id, cx);
            }
            Others => {
                let ids = self
                    .tabs
                    .iter()
                    .filter(|t| {
                        t.id != id
                            && !t.dirty
                            && t.running.is_none()
                            && !self.desktop.pinned.contains(&t.id)
                    })
                    .map(|t| t.id)
                    .collect::<Vec<_>>();
                for id in ids {
                    self.remove_tab(id, w, cx)
                }
                return self.note("Kept pinned, running and unsaved tabs", false, cx);
            }
            OAuth | Transport => {
                if !t.saved || t.method.is_stream() {
                    return self.note("Open a saved HTTP request first", false, cx);
                }
                return self.form(
                    if action == OAuth {
                        Form::OAuth(id)
                    } else {
                        Form::Transport(id)
                    },
                    "",
                    w,
                    cx,
                );
            }
            Repeat => {
                if self.repeat.take().is_some() {
                    return self.note("Polling stopped", false, cx);
                }
                return self.form(Form::Repeat, "30", w, cx);
            }
            PreviewUrl => return self.preview_url(w, cx),
            Capture => {
                if !t.saved || self.environment().is_none() {
                    return self.note(
                        "Save the request and select an environment first",
                        false,
                        cx,
                    );
                }
                return self.form(Form::Capture(id), "", w, cx);
            }
            FocusUrl => focus(&t.url, w, cx),
            Rename => focus(&t.name, w, cx),
            Close => return self.close(id, w, cx),
            Save => return self.save(id, false, w, cx),
            Move if !t.saved => return self.note("Save the request before moving it", false, cx),
            Move => return self.show(Menu::Move(id), w, cx),
            Delete if t.saved => return self.delete(id, w, cx),
            Delete => return self.close(id, w, cx),
            Duplicate => {
                let mut req = t.snapshot(cx);
                req.id = Uuid::new_v4();
                req.name.push_str(" copy");
                return self.draft(req, t.folder, w, cx);
            }
            Next | Previous => {
                let i = self
                    .tabs
                    .iter()
                    .position(|t| t.id == id)
                    .unwrap_or_default();
                let n = self.tabs.len();
                let index = if action == Next {
                    (i + 1) % n
                } else {
                    (i + n - 1) % n
                };
                return self.select(self.tabs[index].id, w, cx);
            }
            Cancel => {
                self.repeat = None;
                if let Some(t) = self.tab(id)
                    && t.running.is_some()
                {
                    if t.method == insomnia_domain::SomniaMethod::WebSocket
                        && t.live.as_mut().is_some_and(|live| live.disconnect())
                    {
                        cx.notify();
                        return;
                    }
                    t.cancel();
                    t.error = (!t.method.is_stream()).then(|| "Request cancelled".into())
                }
            }
            Export => match transfer::export_curl(&t.snapshot(cx)) {
                Ok(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.note(
                        "Copied cURL template. Check the URL path before sharing.",
                        false,
                        cx,
                    )
                }
                Err(e) => self.note(e, true, cx),
            },
            Copy => {
                if let Some(text) = t.response.as_ref().and_then(|r| r.copy(cx)) {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.note("Copied visible response page", false, cx);
                }
            }
            FormatBody => {
                if t.format != tab::Format::Json || t.graphql.is_some() {
                    return self.note("Choose JSON in Body first", false, cx);
                }
                match serde_json::from_str::<serde_json::Value>(&t.body.read(cx).value())
                    .and_then(|v| serde_json::to_string_pretty(&v))
                {
                    Ok(text) => {
                        t.body.update(cx, |editor, cx| {
                            editor.select_all(w, cx);
                            editor.replace(text, w, cx)
                        });
                        self.changed(id, cx)
                    }
                    Err(e) => self.note(format!("Invalid JSON · {e}"), true, cx),
                }
            }
            SplitQuery => {
                let url = read(&t.url, cx);
                let (base, fragment) = url
                    .split_once('#')
                    .map_or((url.as_str(), String::new()), |(b, f)| (b, format!("#{f}")));
                let Some((base, query)) = base.split_once('?') else {
                    return self.note("The URL has no query string", false, cx);
                };
                let Some(t) = self.tab(id) else { return };
                for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
                    t.params.push(Pair::new(id, &k, &v, true, false, w, cx))
                }
                t.url
                    .update(cx, |f, cx| f.set_value(format!("{base}{fragment}"), w, cx));
                t.section = Section::Params;
                self.changed(id, cx)
            }
            Variables => return self.show(Menu::Variables, w, cx),
            _ => (),
        }
        cx.notify()
    }

    pub(super) fn toggle_favorite(&mut self, id: Uuid, cx: &mut Cx) {
        let message = if self.desktop.favorites.remove(&id) {
            "Removed from favorites"
        } else {
            self.desktop.favorites.insert(id);
            "Added to favorites"
        };
        self.revision += 1;
        self.note(message, false, cx)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chords() {
        assert_eq!(canonical("Enter"), None);
        assert_eq!(canonical("ctrl+shift+з").as_deref(), Some("Ctrl+Shift+P"));
        assert_eq!(
            canonical("Ctrl+Shift+Tab").as_deref(),
            Some("Ctrl+Shift+Tab")
        );
        assert_eq!(canonical("f"), None);
        assert_eq!(canonical("Ctrl+ctrl+s"), None);
        let mut seen = std::collections::HashSet::new();
        for (_, _, k) in COMMANDS.iter().filter(|x| !x.2.is_empty()) {
            assert!(seen.insert(canonical(k).unwrap()));
        }
    }
}
