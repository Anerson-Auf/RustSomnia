use super::*;
use gpui_component::Disableable;
use insomnia_mcp::{Launch, Session};
use layout::{btn, column, row};
use std::sync::Arc;

mod connections;
mod scripts;
use scripts::{Editors, Hooks, Phase};
pub(super) struct Tools {
    scripts: Editors,
    hooks: Option<Hooks>,
    profile: Field,
    local: bool,
    executable: Field,
    parameters: Field,
    address: Field,
    filter: Field,
    names: Vec<String>,
    selected: Option<String>,
    scroll: gpui::UniformListScrollHandle,
    session: Option<Arc<Session>>,
    monitor: Option<gpui::Task<()>>,
    schema: Code,
    args: Code,
    reply: Code,
    job: Option<(Uuid, tokio::task::AbortHandle)>,
    message: String,
}

impl Drop for Tools {
    fn drop(&mut self) {
        if let Some((_, job)) = self.job.take() {
            job.abort();
        }
        if let Some(session) = self.session.take()
            && let Ok(rt) = tokio::runtime::Handle::try_current()
        {
            let hooks = self.hooks.take();
            rt.spawn(async move {
                session.close().await;
                if let Some(mut hooks) = hooks {
                    let _ = hooks.disconnect().await;
                }
            });
        }
    }
}

fn display(value: &str) -> String {
    if value.len() <= 16 * 1024
        && let Ok(doc) = serde_json::from_str::<serde_json::Value>(value)
    {
        return format!("{doc:#}");
    }
    value.to_owned()
}
enum Data {
    Connected(Session),
    Reply(String),
    Disconnected,
}

fn action(name: Option<&str>) -> &'static str {
    match name {
        Some(n) if n.starts_with("Resource ") => "Read resource",
        Some(n) if n.starts_with("Prompt ") => "Get prompt",
        _ => "Call tool",
    }
}

impl Tools {
    fn refresh(&mut self, cx: &App) {
        let Some(session) = &self.session else {
            return;
        };
        let filter = read(&self.filter, cx).to_ascii_lowercase();
        self.names = session
            .entries()
            .filter(|n| n.to_ascii_lowercase().contains(&filter))
            .map(str::to_owned)
            .collect();
        if !self.names.is_empty() {
            self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
        }
    }
    fn pick(&mut self, name: String, w: &mut Window, cx: &mut Cx) {
        if self.job.is_some() {
            return;
        }
        let Some(def) = self.session.as_ref().and_then(|s| s.definition(&name)) else {
            return;
        };
        self.schema = code(display(def), true, w, cx);
        self.args = code("{}".into(), true, w, cx);
        self.reply = code(String::new(), false, w, cx);
        self.scripts.active = None;
        self.selected = Some(name);
        self.message.clear();
        cx.notify();
    }
    pub(super) fn view(&self, w: &Window, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let size = w.viewport_size();
        let busy = self.job.is_some();
        let linked = self.session.is_some();
        let changed = self.session.as_ref().is_some_and(|s| s.catalog_changed());
        let closed = self.session.as_ref().is_some_and(|s| s.disconnected());
        let mut status = self.message.clone();
        if !busy && closed {
            status = tr("MCP server stopped. Disconnect and start again").into();
        } else if !busy && changed {
            status = tr("Tool list changed. Refresh before calling").into();
        }
        let tools = gpui::uniform_list(
            "mcp-tools",
            self.names.len(),
            cx.processor(move |v, r: std::ops::Range<usize>, _, cx| {
                let Some(m) = &v.mcp else { return vec![] };
                r.filter_map(|i| {
                    let name = m.names.get(i)?.clone();
                    let selected = m.selected.as_ref() == Some(&name);
                    Some(
                        div()
                            .id(("tool-name", i))
                            .w_full()
                            .h(px(32.))
                            .px_2()
                            .flex()
                            .items_center()
                            .text_xs()
                            .rounded_md()
                            .when(selected, |s| s.bg(t.bg_selected).text_color(t.accent_hover))
                            .hover(|s| s.bg(t.bg_hover))
                            .cursor_pointer()
                            .child(div().truncate().child(name.clone()))
                            .on_click(cx.listener(move |v, _, w, cx| {
                                if let Some(m) = &mut v.mcp {
                                    m.pick(name.clone(), w, cx)
                                }
                            })),
                    )
                })
                .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let (input, hint, connect) = if self.local {
            (&self.executable, "Local executable", "Start server")
        } else {
            (&self.address, "MCP endpoint", "Connect")
        };
        let top = row()
            .flex_shrink_0()
            .gap_2()
            .child("MCP")
            .child(
                btn("mcp-http", "HTTP", "Streamable HTTP")
                    .disabled(busy || linked)
                    .selected(!self.local)
                    .on_click(cx.listener(|v, _, w, cx| v.switch_mcp(false, w, cx))),
            )
            .child(
                btn("mcp-stdio", "stdio", "stdio")
                    .disabled(busy || linked)
                    .selected(self.local)
                    .on_click(cx.listener(|v, _, w, cx| v.switch_mcp(true, w, cx))),
            )
            .child(
                div().flex_1().child(
                    Input::new(input)
                        .disabled(busy || linked)
                        .small()
                        .aria_label(tr(hint)),
                ),
            )
            .when(!linked, |s| {
                s.child(
                    btn("mcp-connect", tr(connect), connect)
                        .disabled(busy)
                        .on_click(cx.listener(|v, _, w, cx| v.connect_mcp(w, cx))),
                )
            })
            .when(linked, |s| {
                s.child(
                    btn("mcp-refresh", tr("Refresh catalog"), "Refresh catalog")
                        .disabled(busy || closed)
                        .on_click(cx.listener(|v, _, w, cx| v.reload_mcp(w, cx))),
                )
                .child(
                    btn("mcp-disconnect", tr("Disconnect"), "Disconnect")
                        .on_click(cx.listener(|v, _, w, cx| v.disconnect_mcp(w, cx))),
                )
            })
            .child(
                btn("mcp-close", "×", "Close  Esc")
                    .on_click(cx.listener(|v, _, w, cx| v.close_mcp(w, cx))),
            );
        let left = column()
            .w(px(215.))
            .gap_2()
            .h_full()
            .child(
                Input::new(&self.filter)
                    .small()
                    .aria_label(tr("Filter catalog")),
            )
            .child(column().flex_1().overflow_hidden().child(tools));
        let content =
            if let Some(index) = self.scripts.active {
                self.scripts.view(index, linked, busy, status, cx)
            } else {
                column()
                    .flex_1()
                    .h_full()
                    .gap_2()
                    .child(div().text_sm().truncate().child(
                        self.selected.clone().unwrap_or_else(|| {
                            tr("Select an item to inspect its definition").into()
                        }),
                    ))
                    .child(
                        column().flex_1().overflow_hidden().child(
                            Editor::new(&self.schema)
                                .aria_label(tr("Definition"))
                                .readonly(true)
                                .h(relative(1.)),
                        ),
                    )
                    .child(
                        row()
                            .flex_shrink_0()
                            .gap_2()
                            .child(tr("JSON arguments"))
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_xs()
                                    .text_color(t.accent_hover)
                                    .child(status),
                            )
                            .child(
                                btn(
                                    "mcp-call",
                                    tr(action(self.selected.as_deref())),
                                    action(self.selected.as_deref()),
                                )
                                .primary()
                                .disabled(busy || closed || changed || self.selected.is_none())
                                .on_click(cx.listener(|v, _, w, cx| v.confirm_mcp(w, cx))),
                            ),
                    )
                    .child(
                        column().flex_1().overflow_hidden().child(
                            Editor::new(&self.args)
                                .readonly(
                                    busy || self
                                        .selected
                                        .as_deref()
                                        .is_some_and(|s| s.starts_with("Resource ")),
                                )
                                .aria_label(tr("JSON arguments"))
                                .h(relative(1.)),
                        ),
                    )
                    .child(div().text_xs().child(tr("Result")))
                    .child(
                        column().flex_1().overflow_hidden().child(
                            Editor::new(&self.reply)
                                .readonly(true)
                                .aria_label(tr("Result"))
                                .h(relative(1.)),
                        ),
                    )
            };
        let card = column()
            .w(px((f32::from(size.width) - 32.).min(990.)))
            .h(px((f32::from(size.height) - 32.).min(720.)))
            .p_4()
            .gap_3()
            .bg(t.bg_panel)
            .text_color(t.text_primary)
            .rounded_lg()
            .border_1()
            .border_color(t.border)
            .child(top)
            .child(self.connection_controls(cx))
            .when(self.local,|s|s.child(row().gap_2().flex_shrink_0()
                .child(div().text_xs().child(tr("Server arguments")))
                .child(div().flex_1().child(Input::new(&self.parameters).disabled(busy||linked)
                    .small().aria_label(tr("Server arguments")))))
                .when(!linked,|s|s.child(div().text_xs().text_color(t.text_secondary).child(
                    tr("Use a trusted executable and a JSON array of strings. The process runs with your permissions. Avoid secrets in arguments.")))))
            .child(
                row()
                    .flex_1()
                    .overflow_hidden()
                    .gap_3()
                    .child(left)
                    .child(content),
            );
        column()
            .absolute()
            .inset_0()
            .occlude()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x07070D99))
            .child(card)
    }
}

impl InsomniaAppView {
    pub(super) fn open_mcp(&mut self, w: &mut Window, cx: &mut Cx) {
        self.defer_restart();
        let url = self
            .mcp
            .as_ref()
            .map(|m| read(&m.address, cx))
            .unwrap_or_else(|| "http://127.0.0.1:8000/mcp".into());
        let local = self.mcp.as_ref().is_some_and(|m| m.local);
        let program = self
            .mcp
            .as_ref()
            .map(|m| read(&m.executable, cx))
            .unwrap_or_default();
        let parameters = self
            .mcp
            .as_ref()
            .map(|m| read(&m.parameters, cx))
            .unwrap_or_else(|| "[]".into());
        let executable = field(&program, tr("Local executable"), false, w, cx);
        let parameters = field(&parameters, r#"["--stdio"]"#, false, w, cx);
        let address = field(&url, "https://example.com/mcp", false, w, cx);
        let filter = field("", tr("Filter catalog"), false, w, cx);
        cx.subscribe(&filter, |v, _, ev: &InputEvent, cx| {
            if matches!(ev, InputEvent::Change)
                && let Some(m) = &mut v.mcp
            {
                m.refresh(cx);
                cx.notify();
            }
        })
        .detach();
        focus(if local { &executable } else { &address }, w, cx);
        let scripts = Editors::new(self.mcp.as_ref().map(|m| &m.scripts), w, cx);
        self.mcp = Some(Tools {
            scripts,
            hooks: None,
            profile: field("", tr("Connection name"), false, w, cx),
            local,
            executable,
            parameters,
            address,
            filter,
            names: Vec::new(),
            selected: None,
            scroll: gpui::UniformListScrollHandle::new(),
            session: None,
            monitor: None,
            schema: code(String::new(), false, w, cx),
            args: code("{}".into(), true, w, cx),
            reply: code(String::new(), false, w, cx),
            job: None,
            message: String::new(),
        });
        cx.notify();
    }
    pub(super) fn close_mcp(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(m) = &mut self.mcp
            && let Some(h) = &mut m.hooks
        {
            h.sources = m.scripts.sources(cx);
        }
        self.mcp = None;
        w.focus(&self.root, cx);
        cx.notify();
    }

    fn disconnect_mcp(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(m) = &mut self.mcp else { return };
        let Some(session) = m.session.take() else {
            return;
        };
        let hooks = m.hooks.take();
        self.open_mcp(w, cx);
        if let Some(m) = &mut self.mcp {
            m.hooks = hooks;
        }
        self.mcp_job(w, cx, Phase::Disconnect, move |_| async move {
            session.close().await;
            Ok(Data::Disconnected)
        });
    }

    fn mcp_job<F: Future<Output = Result<Data, &'static str>> + Send + 'static>(
        &mut self,
        w: &mut Window,
        cx: &mut Cx,
        phase: Phase,
        task: impl FnOnce(Option<insomnia_mcp::Connection>) -> F + Send + 'static,
    ) {
        let Some(m) = &mut self.mcp else { return };
        if m.job.is_some() {
            return;
        }
        let id = Uuid::new_v4();
        let limit = Duration::from_secs(self.timeout);
        let hooks = m.capture_hooks(&phase, self.services.clone(), limit, cx);
        let job = tokio::spawn(scripts::execute(hooks, phase, limit, task));
        m.job = Some((id, job.abort_handle()));
        m.message = tr("Waiting for MCP…").into();
        m.reply = code(String::new(), false, w, cx);
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let (answer, hooks, script_error) =
                job.await
                    .unwrap_or((Err("MCP connection failed"), None, None));
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(m) = v
                    .mcp
                    .as_mut()
                    .filter(|m| m.job.as_ref().is_some_and(|job| job.0 == id))
                else {
                    return;
                };
                m.job = None;
                if hooks.is_some() || m.session.is_none() {
                    m.hooks = hooks;
                }
                match answer {
                    Ok(Data::Disconnected) => m.message = tr("Disconnected").into(),
                    Ok(Data::Connected(session)) => {
                        m.session = Some(Arc::new(session));
                        m.selected = None;
                        m.schema = code(String::new(), false, w, cx);
                        m.args = code("{}".into(), true, w, cx);
                        m.refresh(cx);
                        m.message = format!("{} {}", tr("Catalog"), m.names.len());
                        m.monitor =
                            m.session
                                .as_ref()
                                .and_then(|s| s.changes())
                                .map(|mut updates| {
                                    cx.spawn(async move |this, cx| {
                                        loop {
                                            let ended = updates.changed().await.is_err();
                                            if this.update(cx, |_, cx| cx.notify()).is_err()
                                                || ended
                                            {
                                                return;
                                            }
                                        }
                                    })
                                });
                    }
                    Ok(Data::Reply(text)) => {
                        m.reply = code(display(&text), text.len() < 65536, w, cx);
                        m.message.clear();
                    }
                    Err(e) => {
                        m.message = tr(e).into();
                        m.reply = code(m.message.clone(), false, w, cx);
                    }
                }
                if let Some(e) = script_error {
                    m.message = tr(e).into();
                }
                cx.notify();
            });
        })
        .detach();
    }
    fn switch_mcp(&mut self, local: bool, w: &mut Window, cx: &mut Cx) {
        let Some(m) = self
            .mcp
            .as_mut()
            .filter(|m| m.job.is_none() && m.session.is_none())
        else {
            return;
        };
        m.local = local;
        m.scripts.enabled = false;
        m.message.clear();
        m.reply = code(String::new(), false, w, cx);
        focus(if local { &m.executable } else { &m.address }, w, cx);
        cx.notify();
    }

    fn reload_mcp(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(session) = self.mcp.as_ref().and_then(|m| m.session.clone()) else {
            return;
        };
        self.mcp_job(w, cx, Phase::Refresh, move |_| async move {
            session.refresh().await.map(Data::Connected)
        });
    }

    fn connect_mcp(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(m) = &self.mcp else {
            return;
        };
        if m.session.is_some() || m.job.is_some() {
            return;
        }
        if m.local {
            return self.launch_mcp(w, cx);
        }
        let address = read(&m.address, cx);
        let limit = Duration::from_secs(self.timeout);
        self.mcp_job(w, cx, Phase::Connect, move |conn| async move {
            conn.unwrap_or(insomnia_mcp::Connection::new(&address)?)
                .connect(limit)
                .await
                .map(Data::Connected)
        });
    }
    fn launch_mcp(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(m) = self.mcp.as_mut() else { return };
        let path = read(&m.executable, cx);
        let args = read(&m.parameters, cx);
        let launch = match Launch::new(&path, &args) {
            Ok(l) => l,
            Err(error) => {
                m.message = tr(error).into();
                m.reply = code(m.message.clone(), false, w, cx);
                return cx.notify();
            }
        };
        let field = m.executable.entity_id();
        let prompt = w.prompt(
            PromptLevel::Warning,
            tr("Start this local MCP server with your permissions? It can read and change files."),
            Some(&launch.review()),
            &[tr("Cancel"), tr("Start server")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if matches!(prompt.await, Ok(1)) {
                let _ = this.update_in(cx, |v, w, cx| {
                    if !v.mcp.as_ref().is_some_and(|m| {
                        m.local
                            && m.job.is_none()
                            && m.session.is_none()
                            && m.executable.entity_id() == field
                            && read(&m.executable, cx) == path
                            && read(&m.parameters, cx) == args
                    }) {
                        return;
                    }
                    let limit = Duration::from_secs(v.timeout);
                    v.mcp_job(w, cx, Phase::Connect, move |_| async move {
                        Session::spawn(launch, limit).await.map(Data::Connected)
                    });
                });
            }
        })
        .detach();
    }

    fn confirm_mcp(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(m) = &self.mcp else { return };
        let (Some(session), Some(name)) = (m.session.clone(), m.selected.clone()) else {
            return;
        };
        if m.job.is_some() || session.catalog_changed() || session.disconnected() {
            return;
        }
        let args = m.args.read(cx).value().to_string();
        let details = format!("{}\n{}", session.endpoint(), name);
        let prompt = w.prompt(
            PromptLevel::Warning,
            tr(if name.contains(' ') {
                "Send this request to the connected MCP server?"
            } else if m.local {
                "Call this local tool with the displayed arguments? It may change files."
            } else {
                "Call this tool with the displayed arguments? It may change remote data."
            }),
            Some(&details),
            &[tr("Cancel"), tr(action(Some(&name)))],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if matches!(prompt.await, Ok(1)) {
                let _ = this.update_in(cx, |v, w, cx| {
                    if !v.mcp.as_ref().is_some_and(|m| {
                        m.session.as_ref().is_some_and(|s| Arc::ptr_eq(s, &session))
                            && m.selected.as_ref() == Some(&name)
                            && m.args.read(cx).value().to_string() == args
                    }) {
                        return;
                    }
                    v.mcp_job(w, cx, Phase::Call(name.clone(),args.clone()), move |_|async move {
                        session.inspect(&name, &args).await.map(Data::Reply)
                    });
                });
            }
        })
        .detach();
    }
}
