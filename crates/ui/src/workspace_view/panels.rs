use super::*;
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Menu {
    Settings,
    Keys,
    Favorites,
    Generate,
    Search,
    Commands,
    Method,
    Cookies,
    Environments,
    Variables,
    Workspaces,
    Destination(Uuid, bool),
    Move(Uuid),
    Compare,
    History,
    Request(Uuid),
    Folder(Uuid),
}
#[derive(Clone, Copy)]
pub(super) enum Form {
    Defaults(Uuid),
    Capture(Uuid),
    Repeat,
    XPath,
    Query,
    ImportUrl,
    OAuth(Uuid),
    Transport(Uuid),
    Key(Action),
    NewFolder(Option<Uuid>),
    RenameFolder(Uuid),
    Workspace,
    Timeout,
    Environment(Option<Uuid>),
}
#[derive(Clone)]
enum Pick {
    Pref(&'static str),
    Recall(Uuid),
    Code(&'static str),
    Run(Action),
    RunFolder(Uuid),
    Open(Uuid),
    Method(SomniaMethod),
    ForgetCookies(String, Option<String>),
    Workspace(Uuid),
    Environment(Option<Uuid>),
    Insert(String),
    Base(Option<Uuid>),
    Folder(Uuid),
    Form(Form),
    New(Uuid),
    RemoveFolder(Uuid),
}
#[derive(Clone)]
struct Item {
    label: String,
    detail: String,
    action: Pick,
}
struct Choices {
    items: std::sync::Arc<[Item]>,
    rows: Option<std::sync::Arc<[usize]>>,
}
impl Choices {
    fn get(&self, i: usize) -> Option<&Item> {
        self.items.get(match &self.rows {
            Some(indices) => *indices.get(i)?,
            None => i,
        })
    }
    fn len(&self) -> usize {
        self.rows.as_ref().map_or(self.items.len(), |r| r.len())
    }
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Default)]
pub(super) struct SearchIndex {
    workspace: Option<(Uuid, u64)>,
    items: std::sync::Arc<[Item]>,
    keys: Vec<String>,
    last: Option<(String, std::sync::Arc<[usize]>)>,
}
impl SearchIndex {
    fn build(id: Uuid, revision: u64, collections: &[Collection]) -> Self {
        let mut items_list = Vec::new();
        items(collections, "", Menu::Search, &mut items_list);
        let keys = items_list
            .iter()
            .map(|item| {
                let mut s = item.label.to_lowercase();
                s.push(' ');
                s.push_str(&item.detail.to_lowercase());
                s
            })
            .collect();
        Self {
            workspace: Some((id, revision)),
            items: items_list.into(),
            keys,
            last: None,
        }
    }
    fn select(&mut self, query: &str, favorites: Option<&HashSet<Uuid>>) -> Choices {
        let normalized = query.trim().to_lowercase();
        let indices = if normalized.is_empty() && favorites.is_none() {
            None
        } else if favorites.is_none()
            && let Some((q, rows)) = &self.last
            && q == &normalized
        {
            Some(rows.clone())
        } else {
            let tokens = normalized.split_whitespace().collect::<Vec<_>>();
            let matches = |&i: &usize| {
                favorites.is_none_or(
                    |set| matches!(&self.items[i].action,Pick::Open(id) if set.contains(id)),
                ) && tokens.iter().all(|term| self.keys[i].contains(term))
            };
            let rows: std::sync::Arc<[usize]> = if let Some((q, rows)) = &self.last
                && normalized.starts_with(q)
            {
                rows.iter().copied().filter(matches).collect()
            } else {
                (0..self.keys.len()).filter(matches).collect()
            };
            if favorites.is_none() {
                self.last = Some((normalized, rows.clone()));
            }
            Some(rows)
        };
        Choices {
            items: self.items.clone(),
            rows: indices,
        }
    }
}

pub(super) struct Panel {
    menu: Option<Menu>,
    form: Option<Form>,
    input: Field,
    rows: Vec<Pair>,
    previous: Option<FocusHandle>,
    index: usize,
    scroll: gpui::UniformListScrollHandle,
    error: Option<String>,
}
fn search_url(raw: &str) -> &str {
    let url = raw.trim().split(['?', '#']).next().unwrap_or_default();
    let rest = url
        .strip_prefix("//")
        .or_else(|| url.split_once("://").map(|(_, tail)| tail));
    if let Some(tail) = rest
        && tail.split('/').next().is_some_and(|s| s.contains('@'))
    {
        return tail
            .split_once('@')
            .map(|(_, s)| s.rsplit_once('@').map_or(s, |(_, host)| host))
            .unwrap_or_default();
    }
    url
}
fn items(nodes: &[Collection], path: &str, menu: Menu, out: &mut Vec<Item>) {
    for c in nodes {
        let path = format!("{path}{}", c.name);
        if menu == Menu::Search {
            for r in &c.requests {
                out.push(Item {
                    label: format!(
                        "{}  {}",
                        method(&r.method),
                        if r.name.contains("://")
                            || r.name.trim_start().starts_with("//")
                            || r.name == r.url
                        {
                            search_url(&r.name)
                        } else {
                            &r.name
                        }
                    ),
                    detail: format!("{path}  {}", search_url(&r.url)),
                    action: Pick::Open(r.id),
                })
            }
        } else {
            out.push(Item {
                label: path.clone(),
                detail: String::new(),
                action: Pick::Folder(c.id),
            })
        }
        items(&c.collections, &format!("{path} / "), menu, out)
    }
}
impl InsomniaAppView {
    pub(super) fn editing_panel(&self) -> bool {
        self.panel.as_ref().is_some_and(|p| p.form.is_some())
    }
    pub(super) fn dismiss(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(p) = self.panel.take() {
            w.focus(p.previous.as_ref().unwrap_or(&self.root), cx)
        }
        cx.notify()
    }
    pub(super) fn show(&mut self, menu: Menu, w: &mut Window, cx: &mut Cx) {
        let input = field("", tr("Type to filter…"), false, w, cx);
        cx.subscribe(&input, |view, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change)
                && let Some(p) = &mut view.panel
            {
                p.index = 0;
                p.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                cx.notify()
            }
        })
        .detach();
        self.panel = Some(Panel {
            menu: Some(menu),
            form: None,
            input: input.clone(),
            rows: vec![],
            index: 0,
            scroll: gpui::UniformListScrollHandle::new(),
            previous: w.focused(cx),
            error: None,
        });
        focus(&input, w, cx);
        cx.notify();
    }
    pub(super) fn form(&mut self, form: Form, value: &str, w: &mut Window, cx: &mut Cx) {
        let defaults = if let Form::Defaults(id) = form {
            self.desktop.defaults.get(&id).cloned().unwrap_or_default()
        } else {
            Default::default()
        };
        let capture = if let Form::Capture(id) = form {
            self.desktop
                .captures
                .get(&id)
                .cloned()
                .unwrap_or(("access_token".into(), "$.access_token".into()))
        } else {
            Default::default()
        };
        let profile = match form {
            Form::Transport(id) | Form::OAuth(id) => self
                .desktop
                .profiles
                .get(&self.profile_key(id))
                .cloned()
                .unwrap_or_default(),
            _ => Default::default(),
        };
        let value = match form {
            Form::Key(a) => self.binding(a),
            Form::Transport(_) => &profile.proxy,
            Form::Defaults(_) => defaults.base.as_str(),
            Form::Capture(_) => capture.0.as_str(),
            _ => value,
        };
        let input = field(
            value,
            if matches!(form, Form::Transport(_)) {
                "Proxy URL · blank for system defaults"
            } else if matches!(form, Form::OAuth(_)) {
                "Authorization URL · enter - to disconnect"
            } else if matches!(form, Form::ImportUrl) {
                "https://example.test/openapi.yaml"
            } else if matches!(form, Form::Defaults(_)) {
                "Base URL for /paths, e.g. {{base_url}}"
            } else if matches!(form, Form::Capture(_)) {
                "Variable name · use - to disable"
            } else if matches!(form, Form::Key(_)) {
                "Ctrl+Shift+K or - to unbind"
            } else {
                "Name"
            },
            matches!(form, Form::Transport(_)),
            w,
            cx,
        );
        let mut rows = Vec::new();
        if matches!(form, Form::Transport(_)) {
            rows.push(Pair {
                key: field(
                    &profile.identity,
                    "Client PEM path · certificate + private key",
                    false,
                    w,
                    cx,
                ),
                value: field(&profile.ca, "CA bundle PEM path", false, w, cx),
                enabled: true,
                file: false,
            })
        }
        if matches!(form, Form::OAuth(_)) {
            for (a, b) in [
                ("Token endpoint (HTTPS)", "Public client ID"),
                ("Scopes · space separated", "Issuer URL (optional)"),
            ] {
                rows.push(Pair {
                    key: field("", a, false, w, cx),
                    value: field("", b, false, w, cx),
                    enabled: true,
                    file: false,
                })
            }
        }
        if matches!(form, Form::Defaults(_)) {
            rows.push(Pair {
                key: field(&defaults.bearer, "Bearer token or {{token}}", true, w, cx),
                value: field("", "", false, w, cx),
                enabled: true,
                file: true,
            });
            for h in defaults.headers {
                rows.push(Pair {
                    key: field(&h.name, "Header", false, w, cx),
                    value: field(&h.value, "Value", true, w, cx),
                    enabled: h.enabled,
                    file: true,
                });
            }
        }
        if matches!(form, Form::Capture(_)) {
            rows.push(Pair {
                key: field(&capture.1, "JSONPath · $.data.access_token", false, w, cx),
                value: field("", "", false, w, cx),
                enabled: true,
                file: false,
            });
        }
        if let Form::Environment(Some(id)) = form
            && let Some(env) = self.ws().environments.iter().find(|e| e.id == id)
        {
            let mut vars = env.variables.iter().collect::<Vec<_>>();
            vars.sort_by_key(|(k, _)| *k);
            for (name, v) in vars {
                rows.push(Pair {
                    key: field(name, "Variable", false, w, cx),
                    value: field(&v.value, "Value", v.secret, w, cx),
                    enabled: v.enabled,
                    file: v.secret,
                })
            }
        }
        self.panel = Some(Panel {
            menu: None,
            form: Some(form),
            input: input.clone(),
            rows,
            index: 0,
            scroll: gpui::UniformListScrollHandle::new(),
            previous: w.focused(cx),
            error: None,
        });
        focus(&input, w, cx);
        cx.notify()
    }
    fn choices(&self, menu: Menu, cx: &App) -> Choices {
        let mut list = Vec::new();
        let mut add = |label: &str, detail: &str, action| {
            let translate = matches!(
                menu,
                Menu::Settings | Menu::Commands | Menu::Keys | Menu::Request(_) | Menu::Folder(_)
            );
            list.push(Item {
                label: if translate { tr(label) } else { label }.into(),
                detail: if translate { tr(detail) } else { detail }.into(),
                action,
            })
        };
        match menu {
            Menu::Generate => {
                for lang in super::generate::LANGUAGES {
                    add(lang, "Copy redacted template", Pick::Code(lang))
                }
            }
            Menu::Settings => {
                add(
                    "Appearance · Theme",
                    match self.desktop.palette {
                        1 => "Lagoon",
                        2 => "Midnight",
                        _ => "Graphite",
                    },
                    Pick::Pref("theme"),
                );
                add(
                    "Appearance · Compact rows",
                    if self.desktop.compact {
                        "✓ On"
                    } else {
                        "Off"
                    },
                    Pick::Pref("compact"),
                );
                add(
                    "Appearance · Reset zoom",
                    &format!("{}% · Ctrl + wheel", 100 + self.desktop.zoom as i32 * 5),
                    Pick::Pref("zoom"),
                );
                add(
                    "Language · Язык",
                    if self.desktop.russian {
                        "Русский"
                    } else {
                        "English"
                    },
                    Pick::Pref("language"),
                );
                add(
                    "General · Request timeout",
                    &format!("{} s", self.timeout),
                    Pick::Form(Form::Timeout),
                );
                add(
                    "Keyboard · Customize shortcuts",
                    "All commands",
                    Pick::Run(Action::Shortcuts),
                );
                add(
                    "Keyboard · Reset shortcuts",
                    "Defaults",
                    Pick::Pref("reset"),
                );
                for (name, key, enabled) in [
                    ("Session · Restore tabs", "tabs", !self.desktop.no_restore),
                    (
                        "Session · Recover drafts",
                        "drafts",
                        !self.desktop.no_drafts,
                    ),
                    (
                        "Privacy · Keep request history",
                        "history",
                        !self.desktop.no_history,
                    ),
                    (
                        "Safety · Confirm writes to production",
                        "prod",
                        self.desktop.confirm_prod,
                    ),
                    ("Layout · Show sidebar", "sidebar", self.sidebar),
                    ("Layout · Stack response", "stack", self.stack),
                ] {
                    add(name, if enabled { "✓ On" } else { "Off" }, Pick::Pref(key))
                }
                add(
                    "Privacy · Clear history…",
                    "All workspaces",
                    Pick::Pref("clear"),
                );
            }
            Menu::Keys => {
                for &(a, title, _) in COMMANDS {
                    add(title, self.binding(a), Pick::Form(Form::Key(a)))
                }
            }
            Menu::Search | Menu::Favorites => {
                let mut index = self.request_search.borrow_mut();
                let ws = self.ws();
                if index.workspace != Some((ws.id, self.saved_revision)) {
                    *index = SearchIndex::build(ws.id, self.saved_revision, &ws.collections)
                }
                let term = self
                    .panel
                    .as_ref()
                    .map(|p| read(&p.input, cx))
                    .unwrap_or_default();
                return index.select(
                    &term,
                    (menu == Menu::Favorites).then_some(&self.desktop.favorites),
                );
            }
            Menu::Destination(..) | Menu::Move(_) => {
                items(&self.ws().collections, "", menu, &mut list)
            }
            Menu::Commands | Menu::Request(_) => {
                for &(a, label, _) in COMMANDS {
                    if menu == Menu::Commands
                        || matches!(
                            a,
                            Action::Rename
                                | Action::Duplicate
                                | Action::Move
                                | Action::Delete
                                | Action::OAuth
                                | Action::Transport
                                | Action::Capture
                                | Action::Generate
                                | Action::Runner
                                | Action::Repeat
                                | Action::Export
                                | Action::Pin
                                | Action::Others
                                | Action::Favorite
                        )
                    {
                        add(label, self.binding(a), Pick::Run(a))
                    }
                }
            }
            Menu::Folder(id) => {
                add("Run folder…", "", Pick::RunFolder(id));
                add(
                    "Request defaults…",
                    "Base URL · Bearer · Headers",
                    Pick::Form(Form::Defaults(id)),
                );
                add("New request", "", Pick::New(id));
                add("New subfolder", "", Pick::Form(Form::NewFolder(Some(id))));
                add("Rename folder", "", Pick::Form(Form::RenameFolder(id)));
                add("Delete empty folder…", "", Pick::RemoveFolder(id));
            }
            Menu::Method => {
                for m in METHODS {
                    add(method(&m), "", Pick::Method(m))
                }
                add(
                    "WebSocket",
                    "ws:// or wss://",
                    Pick::Method(SomniaMethod::WebSocket),
                );
                add("SSE", "Server-sent events", Pick::Method(SomniaMethod::Sse));
            }
            Menu::Cookies => {
                for (origin, mut names) in self.services.cookies(self.scope()) {
                    names.dedup();
                    add(
                        &origin,
                        "Clear all…",
                        Pick::ForgetCookies(origin.clone(), None),
                    );
                    for name in names {
                        add(
                            &format!("  {name}  ·  {origin}"),
                            "Remove…",
                            Pick::ForgetCookies(origin.clone(), Some(name)),
                        );
                    }
                }
            }
            Menu::Workspaces => {
                for ws in &self.directory {
                    add(
                        &ws.name,
                        if ws.id == self.ws().id { "Active" } else { "" },
                        Pick::Workspace(ws.id),
                    )
                }
                add("New workspace…", "", Pick::Form(Form::Workspace))
            }
            Menu::Environments => {
                add("No environment", "", Pick::Environment(None));
                for e in &self.ws().environments {
                    add(
                        &e.name,
                        if Some(e.id) == self.ws().active_environment {
                            "Active"
                        } else {
                            ""
                        },
                        Pick::Environment(Some(e.id)),
                    );
                    add(
                        &format!("Edit {}…", e.name),
                        "Variables",
                        Pick::Form(Form::Environment(Some(e.id))),
                    )
                }
                add(
                    tr("New environment…"),
                    "",
                    Pick::Form(Form::Environment(None)),
                );
                if self.base().is_some() {
                    add(tr("Remove base environment"), "", Pick::Base(None));
                }
                for e in &self.ws().environments {
                    add(
                        &format!("{}  {}", tr("Use as base"), e.name),
                        if self.base().is_some_and(|b| b.id == e.id) {
                            tr("Current base")
                        } else {
                            tr("Public variables only")
                        },
                        Pick::Base(Some(e.id)),
                    );
                }
            }
            Menu::Variables => {
                for key in ["$uuid", "$timestamp", "$random"] {
                    add(
                        key,
                        tr("Generated at send"),
                        Pick::Insert(format!("{{{{{key}}}}}")),
                    )
                }
                if let Some(env) = self.environment() {
                    let mut keys = env
                        .variables
                        .iter()
                        .filter(|(_, v)| v.enabled)
                        .map(|(k, _)| k.clone())
                        .collect::<Vec<_>>();
                    keys.sort();
                    for k in keys {
                        add(
                            &k,
                            self.variable_source(&k),
                            Pick::Insert(format!("{{{{{k}}}}}")),
                        )
                    }
                }
            }
            Menu::History | Menu::Compare => {
                for h in self
                    .desktop
                    .history
                    .iter()
                    .filter(|h| h.workspace == self.ws().id)
                {
                    add(
                        &h.label,
                        &format!(
                            "{} ms · {}",
                            h.elapsed,
                            if menu == Menu::Compare {
                                "Compare"
                            } else {
                                "Open copy"
                            }
                        ),
                        Pick::Recall(h.sequence),
                    )
                }
            }
        }
        if let Some(panel) = &self.panel {
            let filter = read(&panel.input, cx).to_lowercase();
            if !filter.is_empty() {
                list.retain(|i| {
                    let title = i.label.to_lowercase();
                    let detail = i.detail.to_lowercase();
                    filter
                        .split_whitespace()
                        .all(|term| title.contains(term) || detail.contains(term))
                })
            }
        }
        Choices {
            items: list.into(),
            rows: None,
        }
    }
    fn pick(&mut self, action: Pick, w: &mut Window, cx: &mut Cx) {
        let Some(p) = self.panel.as_ref() else { return };
        let menu = p.menu;
        let previous = p.previous.clone();
        self.dismiss(w, cx);
        match action {
            Pick::Base(id) => self.choose_base(id, cx),
            Pick::Recall(i) => {
                if let Some(h) = self
                    .desktop
                    .history
                    .iter()
                    .find(|h| h.sequence == i && h.workspace == self.ws().id)
                    .cloned()
                {
                    if menu == Some(Menu::Compare) {
                        return self.compare_to(&h, w, cx);
                    }
                    let mut req = h.request.clone();
                    req.id = Uuid::new_v4();
                    let id = req.id;
                    self.draft(req, None, w, cx);
                    if let Some(t) = self.tab(id) {
                        t.response = Some(Response::from_history(&h, w, cx))
                    }
                }
            }
            Pick::Pref(key) => {
                match key {
                    "clear" | "reset" => {
                        let prompt = w.prompt(
                            PromptLevel::Warning,
                            if key == "clear" {
                                "Clear request and response history?"
                            } else {
                                "Reset all keyboard shortcuts?"
                            },
                            None,
                            &["Cancel", "Confirm"],
                            cx,
                        );
                        cx.spawn(async move |this, cx| {
                            if matches!(prompt.await, Ok(1)) {
                                let _ = this.update(cx, |v, cx| {
                                    if key == "clear" {
                                        v.desktop.history.clear()
                                    } else {
                                        v.desktop.keys.clear()
                                    }
                                    v.revision += 1;
                                    v.note("Settings updated", false, cx)
                                });
                            }
                        })
                        .detach();
                        return;
                    }
                    "language" => {
                        self.desktop.russian ^= true;
                        language::RUSSIAN.set(self.desktop.russian)
                    }
                    "theme" => {
                        self.desktop.palette = (self.desktop.palette + 1) % 3;
                        crate::apply_colors(self.desktop.palette, cx);
                    }
                    "zoom" => {
                        self.desktop.zoom = 0;
                        w.set_rem_size(px(16.));
                    }
                    "compact" => self.desktop.compact ^= true,
                    "tabs" => self.desktop.no_restore ^= true,
                    "drafts" => self.desktop.no_drafts ^= true,
                    "history" => self.desktop.no_history ^= true,
                    "prod" => self.desktop.confirm_prod ^= true,
                    "sidebar" => self.sidebar ^= true,
                    "stack" => self.stack ^= true,
                    _ => return,
                }
                self.revision += 1;
                self.show(Menu::Settings, w, cx)
            }
            Pick::Code(lang) => {
                let Some(t) = self.current() else {
                    return self.note("Open a request first", false, cx);
                };
                match super::generate::template(&self.effective(t, cx), lang) {
                    Ok(code) => {
                        cx.write_to_clipboard(ClipboardItem::new_string(code));
                        self.note(
                            "Template copied · check URL path and replace redacted values",
                            false,
                            cx,
                        )
                    }
                    Err(e) => self.note(e, true, cx),
                }
            }
            Pick::RunFolder(id) => self.open_runner(Some(id), w, cx),
            Pick::Run(a) => {
                if let Some(Menu::Request(id)) = menu {
                    self.select(id, w, cx)
                }
                self.run(a, w, cx)
            }
            Pick::New(folder) => self.draft(transfer::blank(), Some(folder), w, cx),
            Pick::Open(id) => self.select(id, w, cx),
            Pick::ForgetCookies(origin, name) => {
                let scope = self.scope();
                let detail = name
                    .as_ref()
                    .map(|key| format!("{key} on all paths at {origin}"))
                    .unwrap_or_else(|| origin.clone());
                let prompt = w.prompt(
                    PromptLevel::Warning,
                    if name.is_some() {
                        "Remove this cookie?"
                    } else {
                        "Clear cookies for this origin?"
                    },
                    Some(&detail),
                    &["Cancel", "Remove"],
                    cx,
                );
                cx.spawn(async move |this, cx| {
                    if matches!(prompt.await, Ok(1)) {
                        let _ = this.update(cx, |v, cx| {
                            v.services.forget_cookies(scope, &origin, name.as_deref());
                            v.note("Cookies removed", false, cx);
                        });
                    }
                })
                .detach();
            }
            Pick::Method(m) => {
                if let Some(id) = self.active
                    && let Some(t) = self.tab(id)
                {
                    if t.running.is_some() {
                        return self.note("Stop the active request first", false, cx);
                    }
                    if t.method == m {
                        return;
                    }
                    if m.is_stream() || t.method.is_stream() {
                        t.live = None;
                        t.response = None;
                        t.error = None;
                        t.section = Section::Params;
                    }
                    t.method = m;
                    self.changed(id, cx)
                }
            }
            Pick::Workspace(id) => self.open_workspace(id, w, cx),
            Pick::Environment(id) => {
                self.repeat = None;
                self.edit(WorkspaceEdit::SelectEnvironment(id), |_, _, _| {}, w, cx);
            }
            Pick::Insert(value) => {
                if let Some(t) = self.current() {
                    let id = t.id;
                    if previous.as_ref() == Some(&t.body.read(cx).focus_handle(cx)) {
                        t.body.update(cx, |x, cx| x.replace(value, w, cx))
                    } else {
                        let target = [
                            &t.url,
                            &t.user,
                            &t.token,
                            &t.password,
                            &t.api_key,
                            &t.api_value,
                        ]
                        .into_iter()
                        .chain(
                            t.params
                                .iter()
                                .chain(&t.headers)
                                .chain(&t.form)
                                .chain(&t.multipart)
                                .flat_map(|p| [&p.key, &p.value]),
                        )
                        .find(|f| previous.as_ref() == Some(&f.read(cx).focus_handle(cx)))
                        .unwrap_or(&t.url);
                        target.update(cx, |x, cx| {
                            x.focus(w, cx);
                            x.replace(value, w, cx)
                        })
                    }
                    self.changed(id, cx)
                }
            }
            Pick::Folder(folder) => match menu {
                Some(Menu::Destination(id, close)) => {
                    if let Some(t) = self.tab(id) {
                        t.folder = Some(folder)
                    }
                    self.save(id, close, w, cx)
                }
                Some(Menu::Move(id)) => {
                    if let Some(source) = self.tab(id).and_then(|t| t.folder) {
                        self.move_to(id, source, folder, None, w, cx)
                    }
                }
                _ => (),
            },
            Pick::Form(form) => {
                let value = match form {
                    Form::Environment(Some(id)) => self
                        .ws()
                        .environments
                        .iter()
                        .find(|e| e.id == id)
                        .map(|e| e.name.clone()),
                    Form::RenameFolder(id) => {
                        edits::folder(&self.ws().collections, id).map(|c| c.name.clone())
                    }
                    _ => None,
                };
                self.form(form, value.as_deref().unwrap_or_default(), w, cx)
            }
            Pick::RemoveFolder(id) => {
                let prompt = w.prompt(
                    PromptLevel::Warning,
                    "Delete this empty folder?",
                    None,
                    &["Cancel", "Delete"],
                    cx,
                );
                cx.spawn_in(w, async move |this, cx| {
                    if !matches!(prompt.await, Ok(1)) {
                        return;
                    }
                    let _ = this.update_in(cx, |v, w, cx| {
                        if !edits::folder(&v.ws().collections, id)
                            .is_some_and(|c| c.collections.is_empty() && c.requests.is_empty())
                        {
                            return v.note("Move the contents out of this folder first", true, cx);
                        }
                        v.edit(
                            WorkspaceEdit::DeleteEmptyFolder(id),
                            move |v, _, _| {
                                for t in &mut v.tabs {
                                    if t.folder == Some(id) {
                                        t.folder = None
                                    }
                                }
                            },
                            w,
                            cx,
                        )
                    });
                })
                .detach()
            }
        }
    }
    fn open_workspace(&mut self, id: Uuid, w: &mut Window, cx: &mut Cx) {
        if let Some(i) = self.workspaces.iter().position(|ws| ws.id == id) {
            return self.switch_workspace(i, w, cx);
        }
        if !self.can_switch() {
            return self.note(
                "Finish requests and save or close drafts before switching",
                true,
                cx,
            );
        }
        let services = self.services.clone();
        self.writing = true;
        let open = self.desktop.open_requests(id);
        self.note(tr("Loading workspace…"), false, cx);
        cx.spawn_in(w, async move |this, cx| {
            let loaded = services.workspace_index(id, open).await;
            let _ = this.update_in(cx, |v, w, cx| {
                v.writing = false;
                let Ok(ws) = loaded else {
                    return v.note(tr("Could not load workspace"), true, cx);
                };
                if ws.id != id
                    || v.panel.is_some()
                    || v.browser.is_some()
                    || v.runner_visible()
                    || !v.can_switch()
                {
                    return v.note(tr("Workspace switch cancelled"), false, cx);
                }
                v.message = None;
                let index = v.workspaces.len();
                v.workspaces.push(ws);
                v.switch_workspace(index, w, cx);
            });
        })
        .detach();
    }
    pub(super) fn switch_workspace(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        if self.workspace == i {
            return;
        }
        if !self.can_switch() {
            return self.note(
                "Finish requests and save or close drafts before switching",
                true,
                cx,
            );
        }
        self.remember_tabs(cx, false);
        self.inherited.take();
        self.closed.clear();
        self.runner = None;
        self.repeat = None;
        self.git_sync = None;
        self.postman = None;
        self.tabs.clear();
        self.active = None;

        // Keep the previous workspace for a quick switch back, with a fixed memory bound.
        let previous = self.ws().id;
        let active = self.workspaces[i].id;
        self.workspaces
            .retain(|ws| ws.id == active || ws.id == previous);
        self.workspace = usize::from(self.workspaces[0].id != active);
        self.restore_tabs(w, cx);
        self.expanded = self.ws().collections.iter().map(|c| c.id).collect();
        w.focus(&self.root, cx);
        cx.notify()
    }
    fn submit(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(p) = self.panel.as_ref() else { return };
        let Some(form) = p.form else { return };
        let name = read(&p.input, cx).trim().to_owned();
        if name.is_empty() && !matches!(form, Form::Defaults(_) | Form::Transport(_)) {
            return self.panel_error("Enter a value", cx);
        }
        if self.writing {
            return self.panel_error("Save in progress", cx);
        }
        if let Form::OAuth(id) | Form::Transport(id) = form {
            let key = self.profile_key(id);
            let mut profile = self.desktop.profiles.get(&key).cloned().unwrap_or_default();
            if self.login_pending.is_some() {
                return self.panel_error("Wait for browser sign-in to finish", cx);
            }
            if matches!(form, Form::OAuth(_)) && name == "-" {
                if let Some(grant) = profile.oauth.take()
                    && let Err(e) = self
                        .services
                        .write_local(&format!("oauth-v1/{grant}"), String::new())
                {
                    return self.panel_error(&e, cx);
                }
                if profile.ca.is_empty() && profile.identity.is_empty() && profile.proxy.is_empty()
                {
                    self.desktop.profiles.remove(&key);
                } else {
                    self.desktop.profiles.insert(key, profile);
                }
                self.revision += 1;
                self.dismiss(w, cx);
                return self.note("OAuth disconnected", false, cx);
            }
            if matches!(form, Form::Transport(_)) {
                profile.proxy = name.clone();
                profile.identity = read(&p.rows[0].key, cx).trim().into();
                profile.ca = read(&p.rows[0].value, cx).trim().into();
                if profile.proxy.is_empty()
                    && profile.identity.is_empty()
                    && profile.ca.is_empty()
                    && profile.oauth.is_none()
                {
                    self.desktop.profiles.remove(&key);
                    self.revision += 1;
                    self.dismiss(w, cx);
                    return self.note("Using default connection", false, cx);
                }
            }
            let origin = match self.target_origin(id, cx) {
                Ok(s) => s,
                Err(e) => return self.panel_error(&e, cx),
            };
            if !profile.origin.is_empty() && profile.origin != origin {
                return self.panel_error(
                    "First disconnect OAuth and clear the old connection settings",
                    cx,
                );
            }
            profile.origin = origin;
            if matches!(form, Form::Transport(_)) {
                self.desktop.profiles.insert(key, profile);
                self.revision += 1;
                self.dismiss(w, cx);
                return self.note("Connection settings saved for this environment", false, cx);
            }
            let config = crate::bridge::Login {
                authorize: name,
                token: read(&p.rows[0].key, cx),
                client: read(&p.rows[0].value, cx),
                scopes: read(&p.rows[1].key, cx),
                issuer: read(&p.rows[1].value, cx),
            };
            self.dismiss(w, cx);
            return self.sign_in(key, config, profile, cx);
        }
        if let Form::Defaults(id) = form {
            if !name.is_empty()
                && !name.starts_with("https://")
                && !name.starts_with("http://")
                && !name.starts_with("{{")
            {
                return self.panel_error(
                    "Base URL must start with http://, https:// or a variable",
                    cx,
                );
            }
            let bearer = read(&p.rows[0].key, cx);
            let mut headers = vec![];
            for row in p.rows.iter().skip(1) {
                let key = read(&row.key, cx);
                if !key.trim().is_empty() {
                    headers.push(Header {
                        name: key.trim().into(),
                        value: read(&row.value, cx),
                        enabled: row.enabled,
                    })
                }
            }
            if name.is_empty() && (!bearer.is_empty() || !headers.is_empty()) {
                return self.panel_error(
                    "Set a base URL to scope the inherited headers and token",
                    cx,
                );
            }
            self.desktop.defaults.insert(
                id,
                automation::Defaults {
                    base: name,
                    bearer,
                    headers,
                },
            );
            self.revision += 1;
            self.dismiss(w, cx);
            return self.note("Updated collection defaults", false, cx);
        }
        if let Form::Capture(id) = form {
            let path = read(&p.rows[0].key, cx);
            if name == "-" {
                self.desktop.captures.remove(&id);
            } else {
                if name.starts_with('$') || serde_json_path::JsonPath::parse(&path).is_err() {
                    return self.panel_error("Use a variable name and valid JSONPath", cx);
                }
                self.desktop.captures.insert(id, (name, path));
            }
            self.revision += 1;
            self.dismiss(w, cx);
            return self.note("Updated response rule", false, cx);
        }
        if matches!(form, Form::Repeat) {
            let Some(interval) = duration::parse(&name, duration::SECOND).filter(|d| !d.is_zero())
            else {
                return self.panel_error(tr("Use an interval of 1 ms to 24 h"), cx);
            };
            self.dismiss(w, cx);
            return self.poll_request(interval, w, cx);
        }
        if matches!(form, Form::XPath) {
            self.dismiss(w, cx);
            return self.query_xml(name, w, cx);
        }
        if matches!(form, Form::Query) {
            return match self.query_json(&name, w, cx) {
                Ok(()) => self.dismiss(w, cx),
                Err(e) => self.panel_error(&e, cx),
            };
        }
        if matches!(form, Form::ImportUrl) {
            self.dismiss(w, cx);
            return self.import_source(Some(name), w, cx);
        }
        if let Form::Key(a) = form {
            if let Err(e) = self.rebind(a, &name) {
                return self.panel_error(&e, cx);
            }
            self.dismiss(w, cx);
            return self.show(Menu::Keys, w, cx);
        }
        let edit = match form {
            Form::OAuth(_)
            | Form::Transport(_)
            | Form::Defaults(_)
            | Form::Capture(_)
            | Form::Repeat
            | Form::XPath
            | Form::Query
            | Form::ImportUrl
            | Form::Key(_) => unreachable!(),
            Form::Timeout => {
                let Ok(n @ 1..=3600) = name.parse::<u64>() else {
                    return self.panel_error("Enter 1 to 3600 seconds", cx);
                };
                self.timeout = n;
                return self.dismiss(w, cx);
            }
            Form::NewFolder(parent) => {
                let id = Uuid::new_v4();
                return self.edit(
                    WorkspaceEdit::AddFolder { id, parent, name },
                    move |v, w, cx| {
                        v.expanded.insert(id);
                        if let Some(p) = parent {
                            v.expanded.insert(p);
                        }
                        v.dismiss(w, cx)
                    },
                    w,
                    cx,
                );
            }
            Form::RenameFolder(id) => WorkspaceEdit::RenameFolder(id, name),
            Form::Workspace => {
                if self.runner_busy() || self.tabs.iter().any(|t| t.dirty || t.running.is_some()) {
                    return self.panel_error("Save drafts and finish requests first", cx);
                }
                let index = self.workspaces.len();
                return self.persist(
                    Workspace::new(name),
                    move |v, w, cx| {
                        v.dismiss(w, cx);
                        v.switch_workspace(index, w, cx)
                    },
                    w,
                    cx,
                );
            }
            Form::Environment(id) => {
                let mut env = Environment::new(name);
                if let Some(id) = id {
                    env.id = id
                }
                for row in &p.rows {
                    let key = read(&row.key, cx).trim().to_owned();
                    if key.is_empty() || env.variables.contains_key(&key) {
                        return self.panel_error("Use unique, non-empty variable names", cx);
                    }
                    env.variables.insert(
                        key,
                        EnvironmentValue {
                            value: read(&row.value, cx),
                            enabled: row.enabled,
                            secret: row.file,
                        },
                    );
                }
                WorkspaceEdit::SaveEnvironment(env)
            }
        };
        self.edit(edit, |v, w, cx| v.dismiss(w, cx), w, cx)
    }
    pub(super) fn panel_error(&mut self, msg: &str, cx: &mut Cx) {
        if let Some(p) = self.panel.as_mut() {
            p.error = Some(msg.to_string())
        }
        cx.notify()
    }
    pub(super) fn panel_view(&self, w: &Window, cx: &Cx) -> impl IntoElement {
        use layout::{btn, column, input, row};
        let p = self.panel.as_ref().unwrap();
        let theme = Theme::default();
        let title = match p.menu {
            Some(Menu::Settings) => "Settings · Search preferences",
            Some(Menu::Keys) => "Keyboard shortcuts · Select to change",
            Some(Menu::Favorites) => "Favorite requests",
            Some(Menu::Generate) => "Generate code · header values, query and body redacted",
            Some(Menu::Search) => "Open request",
            Some(Menu::Commands) => "Commands",
            Some(Menu::Method) => "HTTP method or stream",
            Some(Menu::Cookies) => "Cookies · current workspace and environment",
            Some(Menu::Environments) => "Environments",
            Some(Menu::Workspaces) => "Workspaces",
            Some(Menu::Compare) => "Compare current response with history",
            Some(Menu::History) => "History · Filter by URL, method, status or UTC date",
            Some(Menu::Variables) => "Insert environment variable",
            Some(Menu::Request(_)) => "Request actions",
            Some(Menu::Folder(_)) => "Folder actions",
            Some(Menu::Destination(..)) => "Save in folder",
            Some(Menu::Move(_)) => "Move to folder",
            None => match p.form.unwrap() {
                Form::OAuth(_) => "OAuth 2.0 · Browser sign-in with PKCE",
                Form::Transport(_) => "Request connection · proxy and trusted PEM files",
                Form::Defaults(_) => "Collection defaults · applied to nested requests",
                Form::Capture(_) => "After 2xx · overwrite secret in active environment",
                Form::Repeat => "Repeat GET, HEAD or OPTIONS · 30s, 250ms, 1.5s, 2min",
                Form::XPath => "XPath · e.g. /users/user/name",
                Form::Query => "JSONPath · e.g. $.items[*].name",
                Form::ImportUrl => "Import · direct HTTP(S) specification URL",
                Form::Key(a) => COMMANDS.iter().find(|x| x.0 == a).unwrap().1,
                Form::Workspace => "New workspace",
                Form::Timeout => "Timeout in seconds",
                Form::NewFolder(_) => "New folder",
                Form::RenameFolder(_) => "Rename folder",
                Form::Environment(_) => "Environment · save to activate",
            },
        };
        let title = tr(title);
        let height: f32 = w.viewport_size().height.into();
        let mut card = column()
            .w(px(560.))
            .max_h(px(height - 80.))
            .p_3()
            .gap_2()
            .rounded_lg()
            .shadow_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.bg_panel)
            .on_mouse_down_out(cx.listener(|v, _, w, cx| {
                if !v.editing_panel() {
                    v.dismiss(w, cx)
                }
            }))
            .child(
                row()
                    .child(div().flex_1().text_color(theme.text_primary).child(title))
                    .child(btn("dismiss", "×", "Close  Esc").on_click(cx.listener(
                        |v, _, w, cx| {
                            if !v.writing {
                                v.dismiss(w, cx)
                            }
                        },
                    ))),
            )
            .child(Input::new(&p.input).aria_label(title));
        if let Some(menu) = p.menu {
            let list = self.choices(menu, cx);
            let mut rows = column().min_h_0();
            if list.is_empty() {
                rows = rows.child(div().py_2().child(if menu == Menu::Cookies {
                    "No matching cookies. Only persistent cookies survive restart."
                } else if menu == Menu::Variables {
                    "No matching variables. Use Ctrl+E to edit environments."
                } else {
                    tr("No matching items")
                }))
            }
            if !list.is_empty() {
                let selected = p.index;
                let visible = (list.len() as f32 * 34.).min((height - 215.).min(390.));
                rows = rows.child(
                    gpui::uniform_list(
                        "options",
                        list.len(),
                        cx.processor(move |_, range: std::ops::Range<usize>, _, cx| {
                            range
                                .filter_map(|i| {
                                    list.get(i).map(|item| {
                                        let action = item.action.clone();
                                        row()
                                            .id(("choice", i))
                                            .px_2()
                                            .h(px(34.))
                                            .rounded_md()
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(theme.bg_hover))
                                            .when(selected == i, |s| s.bg(theme.bg_selected))
                                            .on_click(cx.listener(move |v, _, w, cx| {
                                                v.pick(action.clone(), w, cx)
                                            }))
                                            .child(if selected == i { "›" } else { " " })
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .truncate()
                                                    .text_color(theme.text_primary)
                                                    .child(item.label.clone()),
                                            )
                                            .child(
                                                div()
                                                    .max_w(px(245.))
                                                    .truncate()
                                                    .text_xs()
                                                    .child(item.detail.clone()),
                                            )
                                    })
                                })
                                .collect()
                        }),
                    )
                    .track_scroll(&p.scroll)
                    .h(px(visible)),
                )
            }
            card = card.child(rows).child(
                div()
                    .text_xs()
                    .child(tr("↑ ↓  Select      Enter  Open      Esc  Close")),
            );
        } else {
            if let Some(Form::Transport(id) | Form::OAuth(id)) = p.form {
                let oauth = matches!(p.form, Some(Form::OAuth(_)));
                for (i, pair) in p.rows.iter().enumerate() {
                    let (a, b) = match (oauth, i) {
                        (false, _) => ("Client PEM", "CA bundle"),
                        (true, 0) => ("Token endpoint", "Client ID"),
                        _ => ("Scopes", "Issuer"),
                    };
                    card = card.child(input(&pair.key, a)).child(input(&pair.value, b));
                }
                let connected = self
                    .desktop
                    .profiles
                    .get(&self.profile_key(id))
                    .is_some_and(|s| s.oauth.is_some());
                card=card.child(div().text_xs().child(if oauth{if connected{"Connected · enter - above to disconnect. Signing in overrides request auth."}else{"Redirect URI http://127.0.0.1:<dynamic port>/callback · uses the system browser"}}else{"Applied to this request and environment. Clear all three fields to reset."}));
            }
            if matches!(p.form, Some(Form::Key(_))) {
                card = card.child("Ctrl+K, Ctrl+Shift+K, F1–F12 or - to unbind")
            }
            if matches!(p.form, Some(Form::Capture(_))) {
                card = card
                    .child(input(&p.rows[0].key, "JSONPath"))
                    .child("Variable name above · enter - to disable");
            }
            if matches!(p.form, Some(Form::Defaults(_))) {
                card = card
                    .child(input(&p.rows[0].key, "Bearer template"))
                    .child("Defaults apply to /paths and URLs under this base. Keep credentials in the fields below.");
            }
            if matches!(p.form, Some(Form::Environment(_) | Form::Defaults(_))) {
                let defaults = matches!(p.form, Some(Form::Defaults(_)));
                let mut rows = column()
                    .gap_1()
                    .id("variables")
                    .max_h(px(height - 300.))
                    .overflow_y_scroll();
                for (i, pair) in p
                    .rows
                    .iter()
                    .enumerate()
                    .skip(usize::from(matches!(p.form, Some(Form::Defaults(_)))))
                {
                    rows = rows.child(
                        row()
                            .flex_shrink_0()
                            .child(
                                btn(
                                    ("env-enabled", i),
                                    if pair.enabled { "On" } else { "Off" },
                                    if defaults {
                                        "Include in request"
                                    } else {
                                        "Enable variable"
                                    },
                                )
                                .selected(pair.enabled)
                                .on_click(cx.listener(
                                    move |v, _, _, cx| {
                                        if let Some(row) =
                                            v.panel.as_mut().and_then(|p| p.rows.get_mut(i))
                                        {
                                            row.enabled = !row.enabled;
                                            cx.notify()
                                        }
                                    },
                                )),
                            )
                            .child(
                                btn(
                                    ("del-var", i),
                                    tr("Remove"),
                                    if defaults {
                                        "Remove header"
                                    } else {
                                        "Remove variable"
                                    },
                                )
                                .on_click(cx.listener(
                                    move |v, _, w, cx| {
                                        if let Some(p) = &mut v.panel
                                            && i < p.rows.len()
                                        {
                                            p.rows.remove(i);
                                            w.focus(&v.root, cx);
                                            cx.notify()
                                        }
                                    },
                                )),
                            )
                            .child(input(
                                &pair.key,
                                if defaults {
                                    "Header name"
                                } else {
                                    "Variable name"
                                },
                            ))
                            .child(input(
                                &pair.value,
                                if defaults {
                                    "Header value"
                                } else {
                                    "Variable value"
                                },
                            ))
                            .child(
                                btn(
                                    ("secret", i),
                                    if pair.file { "Secret" } else { "Plain" },
                                    "Toggle Windows protection and masking",
                                )
                                .selected(pair.file)
                                .on_click(cx.listener(
                                    move |v, _, w, cx| {
                                        if let Some(row) =
                                            v.panel.as_mut().and_then(|p| p.rows.get_mut(i))
                                        {
                                            row.file = !row.file;
                                            row.value
                                                .update(cx, |x, cx| x.set_masked(row.file, w, cx));
                                            cx.notify()
                                        }
                                    },
                                )),
                            ),
                    );
                }
                card = card.child(rows).child(
                    btn(
                        "add-var",
                        if matches!(p.form, Some(Form::Defaults(_))) {
                            "+ Add header"
                        } else {
                            "+ Add variable"
                        },
                        "Add row",
                    )
                    .on_click(cx.listener(|v, _, w, cx| {
                        let defaults = v
                            .panel
                            .as_ref()
                            .is_some_and(|p| matches!(p.form, Some(Form::Defaults(_))));
                        let key = field(
                            "",
                            if defaults { "Header" } else { "Variable" },
                            false,
                            w,
                            cx,
                        );
                        focus(&key, w, cx);
                        if let Some(p) = &mut v.panel {
                            p.rows.push(Pair {
                                key,
                                value: field("", "Value", defaults, w, cx),
                                enabled: true,
                                file: defaults,
                            })
                        }
                        cx.notify()
                    })),
                )
            }
            if let Some(e) = &p.error {
                card = card.child(div().text_color(theme.danger).child(e.clone()))
            }
            card = card.child(
                row()
                    .justify_end()
                    .child(
                        btn("cancel-form", "Cancel", "Discard form changes").on_click(cx.listener(
                            |v, _, w, cx| {
                                if !v.writing {
                                    v.dismiss(w, cx)
                                }
                            },
                        )),
                    )
                    .child(
                        btn(
                            "save-form",
                            if self.writing {
                                "Saving…"
                            } else if matches!(p.form, Some(Form::OAuth(_))) {
                                "Continue"
                            } else {
                                "Save"
                            },
                            "Save  Enter",
                        )
                        .primary()
                        .on_click(cx.listener(|v, _, w, cx| v.submit(w, cx))),
                    ),
            );
        }
        column()
            .absolute()
            .inset_0()
            .occlude()
            .items_center()
            .pt(px(40.))
            .bg(gpui::rgba(0x07070D99))
            .child(card)
    }
    pub(super) fn panel_key(
        &mut self,
        key: &str,
        ctrl: bool,
        shift: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        let Some(p) = &self.panel else { return false };
        if self.writing && p.form.is_some() {
            return true;
        }
        if key == "escape" {
            self.dismiss(w, cx);
            return true;
        }
        if let Some(menu) = p.menu {
            let key = if key == "tab" {
                if shift { "up" } else { "down" }
            } else {
                key
            };
            if !matches!(key, "enter" | "down" | "up") {
                return false;
            }
            let list = self.choices(menu, cx);
            match key {
                "enter" => {
                    if let Some(item) = list.get(p.index) {
                        self.pick(item.action.clone(), w, cx)
                    }
                }
                "down" | "up" => {
                    if let Some(p) = &mut self.panel {
                        p.index = if key == "up" {
                            p.index.saturating_sub(1)
                        } else {
                            (p.index + 1).min(list.len().saturating_sub(1))
                        };
                        p.scroll
                            .scroll_to_item(p.index, gpui::ScrollStrategy::Nearest);
                        cx.notify()
                    }
                }
                _ => return false,
            }
        } else if key == "tab" {
            let fields = std::iter::once(&p.input)
                .chain(p.rows.iter().enumerate().flat_map(|(i, row)| {
                    std::iter::once(&row.key).chain(
                        (i != 0 || !matches!(p.form, Some(Form::Defaults(_) | Form::Capture(_))))
                            .then_some(&row.value),
                    )
                }))
                .collect::<Vec<_>>();
            let current = fields
                .iter()
                .position(|f| f.read(cx).focus_handle(cx).is_focused(w))
                .unwrap_or_default();
            let n = fields.len();
            focus(
                fields[if shift {
                    (current + n - 1) % n
                } else {
                    (current + 1) % n
                }],
                w,
                cx,
            );
        } else if key == "enter" || ctrl && key == "s" {
            self.submit(w, cx)
        } else {
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> Collection {
        let mut folder = Collection::new("Разработка");
        folder.requests = (0..10000)
            .map(|i| {
                let mut r = transfer::blank();
                r.name = format!("Request {i}");
                r.url = format!("https://example.test/items/{i}?secret=private");
                r
            })
            .collect();
        folder
    }
    #[test]
    fn search_index_ten_thousand() {
        let mut folder = fixture();
        folder.requests[0].url = "//user:private@example.test/items/0#private".into();
        folder.requests[0].name = "https://user:private@example.test/zero?private".into();
        let last = folder.requests[9999].id;
        let mut index = SearchIndex::build(Uuid::new_v4(), 0, &[folder]);
        let all = index.select("", None);
        assert_eq!(all.len(), 10000);
        assert!(all.items.iter().all(|i| !i.detail.contains("private")));
        assert!(index.select("PRIVATE", None).is_empty());
        let few = index.select("зраБотКА Request /999", None);
        let one = index.select("зраБотКА Request /9999", None);
        let same = index.select("зраБотКА Request /9999", None);
        assert_eq!(few.len(), 11);
        assert_eq!(one.len(), 1);
        assert!(matches!(one.get(0).unwrap().action,Pick::Open(id) if id==last));
        assert!(std::sync::Arc::ptr_eq(
            one.rows.as_ref().unwrap(),
            same.rows.as_ref().unwrap()
        ));
        assert!(std::sync::Arc::ptr_eq(&all.items, &one.items));
        assert_eq!(index.select("/999", None).len(), 11);
        assert_eq!(index.select("/999", Some(&HashSet::from([last]))).len(), 1);
        assert!(index.select("/999", Some(&HashSet::new())).is_empty());
        assert_eq!(index.select("", None).len(), 10000);
        assert!(all.get(10000).is_none());
    }
    #[test]
    #[ignore = "manual filter benchmark"]
    fn time_request_filter() {
        let collection = [fixture()];
        let queries = [
            "r",
            "re",
            "req",
            "requ",
            "reque",
            "reques",
            "request",
            "request 9",
            "request 99",
            "request 999",
            "request 9999",
        ];
        let mut index = SearchIndex::build(Uuid::new_v4(), 0, &collection);
        let mut old = Vec::new();
        let mut cached = Vec::new();
        for _ in 0..5 {
            let mut baseline = Vec::new();
            let start = std::time::Instant::now();
            for term in queries {
                let mut list = Vec::new();
                items(&collection, "", Menu::Search, &mut list);
                list.retain(|i| {
                    let title = i.label.to_lowercase();
                    let detail = i.detail.to_lowercase();
                    term.split_whitespace()
                        .all(|token| title.contains(token) || detail.contains(token))
                });
                baseline.push(list.len());
            }
            old.push(start.elapsed());
            let start = std::time::Instant::now();
            let filtered = queries.map(|q| index.select(q, None).len());
            cached.push(start.elapsed());
            assert_eq!(baseline, filtered);
        }
        old.sort();
        cached.sort();
        println!(
            "10000 requests, 11 filters, median of five: rebuild {:?}, cached {:?}",
            old[2], cached[2]
        );
    }
}
