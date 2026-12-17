use super::*;
use gpui::AppContext as _;
pub(super) type Field = Entity<InputState>;
pub(super) type Code = Entity<EditorState>;

pub(super) fn field(
    value: &str,
    hint: &'static str,
    masked: bool,
    w: &mut Window,
    cx: &mut Context<InsomniaAppView>,
) -> Field {
    cx.new(|cx| {
        InputState::new(w, cx)
            .placeholder(hint)
            .masked(masked)
            .default_value(value.to_owned())
    })
}
pub(super) fn watch(id: Uuid, f: &Field, cx: &mut Context<InsomniaAppView>) {
    cx.subscribe(f, move |view, _, event: &InputEvent, cx| {
        if matches!(event, InputEvent::Change) {
            view.changed(id, cx)
        }
    })
    .detach();
}
pub(super) fn focus(f: &Field, w: &mut Window, cx: &mut App) {
    f.update(cx, |field, cx| {
        field.focus(w, cx);
        field.select_all(w, cx)
    });
}
pub(super) fn code(
    value: String,
    json: bool,
    w: &mut Window,
    cx: &mut Context<InsomniaAppView>,
) -> Code {
    cx.new(|cx| {
        EditorState::new(w, cx)
            .language(if json { "json" } else { "text" })
            .line_number(true)
            .soft_wrap(true)
            .searchable(true)
            .default_value(value)
    })
}
pub(super) fn read(f: &Field, cx: &App) -> String {
    f.read(cx).value().to_string()
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Params,
    Headers,
    Body,
    Auth,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Format {
    None,
    Json,
    Raw,
    Form,
    Multipart,
    Binary,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum AuthMode {
    None,
    Bearer,
    Basic,
    Header,
    Query,
}
pub(super) struct Pair {
    pub key: Field,
    pub value: Field,
    pub enabled: bool,
    pub file: bool,
}
impl Pair {
    pub fn new(
        id: Uuid,
        k: &str,
        v: &str,
        enabled: bool,
        file: bool,
        w: &mut Window,
        cx: &mut Context<InsomniaAppView>,
    ) -> Self {
        let key = field(k, "Key", false, w, cx);
        let value = field(v, if file { "File path" } else { "Value" }, false, w, cx);
        watch(id, &key, cx);
        watch(id, &value, cx);
        Self {
            key,
            value,
            enabled,
            file,
        }
    }
}
pub(super) struct Tab {
    pub id: Uuid,
    pub folder: Option<Uuid>,
    pub saved: bool,
    pub dirty: bool,
    pub revision: u64,
    recovery: Option<(u64, std::sync::Arc<Request>)>,
    pub method: SomniaMethod,
    pub name: Field,
    pub url: Field,
    pub section: Section,
    pub params: Vec<Pair>,
    pub headers: Vec<Pair>,
    pub body: Code,
    pub graphql: Option<graphql::Graph>,
    pub format: Format,
    pub form: Vec<Pair>,
    pub multipart: Vec<Pair>,
    pub path: Field,
    pub auth: AuthMode,
    pub token: Field,
    pub user: Field,
    pub password: Field,
    pub api_key: Field,
    pub api_value: Field,
    pub running: Option<(Uuid, tokio::task::AbortHandle)>,
    pub live: Option<super::streams::Live>,
    pub response: Option<Response>,
    pub error: Option<String>,
}
impl Drop for Tab {
    fn drop(&mut self) {
        self.cancel()
    }
}
impl Tab {
    pub fn cancel(&mut self) {
        if let Some((_, task)) = self.running.take() {
            task.abort()
        }
        if let Some(live) = self.live.as_mut() {
            live.connected = false;
        }
    }
    pub fn new(
        r: Request,
        folder: Option<Uuid>,
        saved: bool,
        w: &mut Window,
        cx: &mut Context<InsomniaAppView>,
    ) -> Self {
        let id = r.id;
        let mut input = |value: &str, hint, masked| {
            let f = field(value, hint, masked, w, cx);
            watch(id, &f, cx);
            f
        };
        let name = input(&r.name, "Request name", false);
        let url = input(&r.url, "https://api.example.com or {{base_url}}", false);
        let mut kind = AuthMode::None;
        let (mut bearer, mut username, mut pass, mut key, mut val) = ("", "", "", "", "");
        match &r.auth {
            Some(Auth::Bearer { token }) => {
                kind = AuthMode::Bearer;
                bearer = token
            }
            Some(Auth::Basic {
                username: u,
                password: p,
            }) => {
                kind = AuthMode::Basic;
                username = u;
                pass = p
            }
            Some(Auth::ApiKey {
                key: k,
                value: v,
                location,
            }) => {
                kind = if *location == ApiKeyLocation::Header {
                    AuthMode::Header
                } else {
                    AuthMode::Query
                };
                key = k;
                val = v
            }
            None => (),
        }
        let token = input(bearer, "Token or {{token}}", true);
        let user = input(username, "Username", false);
        let password = input(pass, "Password", true);
        let api_key = input(key, "Key", false);
        let api_value = input(val, "Secret value", true);
        let path = input(
            &match &r.body {
                Some(Body::Binary(p)) => p.to_string_lossy().into_owned(),
                _ => String::new(),
            },
            "File path",
            false,
        );
        let params = r
            .query
            .iter()
            .map(|p| Pair::new(id, &p.name, &p.value, p.enabled, false, w, cx))
            .collect();
        let headers = r
            .headers
            .entries
            .iter()
            .map(|h| Pair::new(id, &h.name, &h.value, h.enabled, false, w, cx))
            .collect();
        let mut form = Vec::new();
        let mut multipart = Vec::new();
        let mut text = String::new();
        let format = match r.body {
            None => Format::None,
            Some(Body::Json(s)) => {
                text = s;
                Format::Json
            }
            Some(Body::Raw(s)) => {
                text = s;
                Format::Raw
            }
            Some(Body::Binary(_)) => Format::Binary,
            Some(Body::Form(fields)) => {
                for f in fields {
                    form.push(Pair::new(id, &f.name, &f.value, f.enabled, false, w, cx))
                }
                Format::Form
            }
            Some(Body::Multipart(fields)) => {
                for f in fields {
                    let (v, file) = match f.value {
                        MultipartValue::Text(v) => (v, false),
                        MultipartValue::File(p) => (p.to_string_lossy().into_owned(), true),
                    };
                    multipart.push(Pair::new(id, &f.name, &v, f.enabled, file, w, cx))
                }
                Format::Multipart
            }
        };
        let body = code(text, format != Format::Raw, w, cx);
        cx.subscribe(&body, move |view, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                view.changed(id, cx)
            }
        })
        .detach();
        let stream = r.method.is_stream();
        Self {
            id,
            folder,
            saved,
            dirty: !saved && (!r.url.is_empty() || r.name != "Untitled"),
            revision: 0,
            recovery: None,
            method: r.method,
            name,
            url,
            section: if format == Format::None || stream {
                Section::Params
            } else {
                Section::Body
            },
            params,
            headers,
            format,
            body,
            graphql: None,
            path,
            form,
            multipart,
            auth: kind,
            token,
            user,
            password,
            api_key,
            api_value,
            running: None,
            live: None,
            response: None,
            error: None,
        }
    }
    pub fn rows(&mut self) -> &mut Vec<Pair> {
        match self.section {
            Section::Params => &mut self.params,
            Section::Headers => &mut self.headers,
            _ if self.format == Format::Form => &mut self.form,
            _ => &mut self.multipart,
        }
    }
    pub(super) fn recovery_snapshot(&mut self, cx: &App) -> std::sync::Arc<Request> {
        if let Some((rev, data)) = &self.recovery
            && *rev == self.revision
        {
            return data.clone();
        }
        let data = std::sync::Arc::new(self.snapshot(cx));
        self.recovery = Some((self.revision, data.clone()));
        data
    }

    pub fn snapshot(&self, cx: &App) -> Request {
        let filled = |p: &&Pair| !read(&p.key, cx).is_empty() || !read(&p.value, cx).is_empty();
        let body = match self.format {
            Format::None => None,
            Format::Raw => Some(Body::Raw(self.body.read(cx).value().to_string())),
            Format::Json => Some(Body::Json(match &self.graphql {
                Some(g) => g.body(cx),
                None => self.body.read(cx).value().to_string(),
            })),
            Format::Binary => Some(Body::Binary(read(&self.path, cx).into())),
            Format::Form => Some(Body::Form(
                self.form
                    .iter()
                    .filter(filled)
                    .map(|p| FormField {
                        name: read(&p.key, cx),
                        value: read(&p.value, cx),
                        enabled: p.enabled,
                    })
                    .collect(),
            )),
            Format::Multipart => Some(Body::Multipart(
                self.multipart
                    .iter()
                    .filter(filled)
                    .map(|p| MultipartField {
                        name: read(&p.key, cx),
                        value: if p.file {
                            MultipartValue::File(read(&p.value, cx).into())
                        } else {
                            MultipartValue::Text(read(&p.value, cx))
                        },
                        enabled: p.enabled,
                    })
                    .collect(),
            )),
        };
        let auth = match self.auth {
            AuthMode::None => None,
            AuthMode::Basic => Some(Auth::Basic {
                username: read(&self.user, cx),
                password: read(&self.password, cx),
            }),
            AuthMode::Bearer => Some(Auth::Bearer {
                token: read(&self.token, cx),
            }),
            m => Some(Auth::ApiKey {
                key: read(&self.api_key, cx),
                value: read(&self.api_value, cx),
                location: if m == AuthMode::Header {
                    ApiKeyLocation::Header
                } else {
                    ApiKeyLocation::Query
                },
            }),
        };
        Request {
            id: self.id,
            name: read(&self.name, cx).trim().to_owned(),
            method: self.method.clone(),
            url: read(&self.url, cx).trim().into(),
            body,
            auth,
            headers: Headers {
                entries: self
                    .headers
                    .iter()
                    .filter(filled)
                    .map(|p| Header {
                        name: read(&p.key, cx),
                        value: read(&p.value, cx),
                        enabled: p.enabled,
                    })
                    .collect(),
            },
            query: self
                .params
                .iter()
                .filter(filled)
                .map(|p| QueryParam {
                    name: read(&p.key, cx),
                    value: read(&p.value, cx),
                    enabled: p.enabled,
                })
                .collect(),
        }
    }
}
