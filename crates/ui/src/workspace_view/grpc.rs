mod live;
mod saved;
use super::*;
use gpui_component::Disableable;
use insomnia_protocol_grpc as rpc;
use layout::{btn, column, row};

struct Job(Uuid, tokio::task::AbortHandle);
impl Drop for Job {
    fn drop(&mut self) {
        self.1.abort();
    }
}

pub(super) struct Client {
    address: Field,
    metadata: Field,
    deadline: Field,
    inspection: Option<Code>,
    show_headers: bool,
    filter: Field,
    label: Field,
    schema: Option<std::sync::Arc<rpc::Schema>>,
    remote: Option<String>,
    methods: Vec<String>,
    selected: Option<String>,
    scroll: gpui::UniformListScrollHandle,
    input: Code,
    output: Code,
    job: Option<Job>,
    log: Option<live::History>,
    writer: Option<rpc::Writer>,
    message: String,
}

enum ResultData {
    Schema(rpc::Schema, Option<String>),
    Reply(rpc::Reply),
    Stored,
    Restored(Box<(saved::Call, rpc::Schema)>),
}

impl Client {
    fn refresh(&mut self, cx: &App) {
        let Some(schema) = &self.schema else {
            return;
        };
        let filter = read(&self.filter, cx).to_lowercase();
        self.methods = schema
            .methods()
            .filter(|name| name.to_lowercase().contains(&filter))
            .map(str::to_owned)
            .collect();
        self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
    }

    fn install(&mut self, result: ResultData, w: &mut Window, cx: &mut Cx) {
        match result {
            ResultData::Schema(schema, remote) => {
                self.remote = remote;
                self.schema = Some(std::sync::Arc::new(schema));
                self.selected = None;
                self.refresh(cx);
                self.output = code(String::new(), true, w, cx);
                self.message = tr("Select a method").into();
            }
            ResultData::Stored => self.message = tr("Saved locally").into(),
            ResultData::Restored(data) => {
                let (call, schema) = *data;
                self.address = field(&call.address, "https://grpc.example.com", false, w, cx);
                self.deadline = field(&call.deadline, tr("Deadline, seconds"), false, w, cx);
                self.metadata = field(&call.metadata, "Metadata JSON", false, w, cx);
                self.label = field(&call.name, tr("Saved call name"), false, w, cx);
                self.input = code(call.body, true, w, cx);
                self.remote = Some(call.address);
                self.schema = Some(std::sync::Arc::new(schema));
                self.selected = Some(call.method);
                self.refresh(cx);
                self.message = tr("Call restored").into();
            }
            ResultData::Reply(text) => {
                self.inspection = Some(code(text.metadata, true, w, cx));
                self.output = code(text.json, true, w, cx);
                self.message = "gRPC OK".into();
            }
        }
    }

    pub(super) fn view(&self, w: &Window, cx: &Cx) -> gpui::Div {
        let theme = Theme::default();
        let size = w.viewport_size();
        let busy = self.job.is_some();
        let streaming = self
            .schema
            .as_ref()
            .and_then(|s| s.streaming(self.selected.as_deref()?))
            .is_some_and(|(a, b)| a || b);
        let list = gpui::uniform_list(
            "rpc-methods",
            self.methods.len(),
            cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                let Some(r) = &v.grpc else { return vec![] };
                range
                    .filter_map(|i| {
                        let method = r.methods.get(i)?.clone();
                        let active = r.selected.as_ref() == Some(&method);
                        let label = method.clone();
                        Some(
                            div()
                                .id(("rpc-pick", i))
                                .w_full()
                                .h(px(32.))
                                .px_2()
                                .flex()
                                .items_center()
                                .text_xs()
                                .rounded_md()
                                .when(active, |s| {
                                    s.bg(theme.bg_selected).text_color(theme.accent_hover)
                                })
                                .hover(|s| s.bg(theme.bg_hover))
                                .cursor_pointer()
                                .child(div().truncate().child(label))
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some(r) = &mut v.grpc
                                        && r.job.is_none()
                                    {
                                        r.selected = Some(method.clone());
                                        r.inspection = None;
                                        r.show_headers = false;
                                        r.log = None;
                                        r.message.clear();
                                        r.output = code(String::new(), true, w, cx);
                                        cx.notify();
                                    }
                                })),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let info = self
            .schema
            .as_ref()
            .and_then(|s| s.signature(self.selected.as_deref()?))
            .unwrap_or_default();
        let top = row()
            .flex_shrink_0()
            .gap_2()
            .child("gRPC")
            .child(
                div().flex_1().child(
                    Input::new(&self.address)
                        .disabled(busy)
                        .small()
                        .aria_label(tr("Server origin")),
                ),
            )
            .child(
                btn("rpc-local", tr("Schema file"), "Open .proto or .binpb")
                    .disabled(busy)
                    .on_click(cx.listener(|v, _, w, cx| v.rpc_files(w, cx))),
            )
            .child(
                btn("rpc-reflect", "Reflection", "Load reflection v1")
                    .disabled(busy)
                    .on_click(cx.listener(|v, _, w, cx| v.rpc_reflect(w, cx))),
            )
            .child(
                btn("rpc-close", "×", "Close  Esc")
                    .on_click(cx.listener(|v, _, w, cx| v.close_rpc(w, cx))),
            );
        let left = column()
            .w(px(235.))
            .gap_2()
            .h_full()
            .child(
                Input::new(&self.filter)
                    .small()
                    .aria_label(tr("Filter methods")),
            )
            .child(column().flex_1().overflow_hidden().child(list));
        let right = column()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap_2()
            .child(
                div().truncate().child(
                    self.selected
                        .clone()
                        .unwrap_or_else(|| tr("Choose a local schema or use reflection").into()),
                ),
            )
            .child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(theme.text_secondary)
                    .child(info),
            )
            .child(
                column().flex_1().overflow_hidden().child(
                    Editor::new(&self.input)
                        .readonly(busy && self.writer.is_none())
                        .aria_label(tr("Request JSON"))
                        .h(relative(1.)),
                ),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .gap_2()
                    .child(tr(if self.log.is_some() {
                        "Messages"
                    } else {
                        "Response"
                    }))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_xs()
                            .text_color(theme.accent_hover)
                            .child(self.message.clone()),
                    )
                    .when(self.writer.is_some(), |s| {
                        s.child(
                            btn("rpc-send", tr("Send"), "Send  Ctrl+Enter")
                                .primary()
                                .on_click(cx.listener(|v, _, w, cx| v.rpc_call(w, cx))),
                        )
                        .child(
                            btn("rpc-finish", tr("Finish sending"), "Finish sending")
                                .on_click(cx.listener(|v, _, _, cx| v.finish_sending(cx))),
                        )
                    })
                    .when(streaming && !busy, |s| {
                        s.child(
                            btn("rpc-start", tr("Start stream"), "Start stream")
                                .on_click(cx.listener(|v, _, w, cx| v.start_stream(w, cx))),
                        )
                    })
                    .when(busy, |s| {
                        s.child(
                            btn("rpc-cancel", tr("Cancel"), "Cancel")
                                .on_click(cx.listener(|v, _, _, cx| v.cancel_rpc(cx))),
                        )
                    })
                    .when(!busy, |s| {
                        s.child(
                            btn("rpc-call", tr("Invoke"), "Invoke  Ctrl+Enter")
                                .primary()
                                .disabled(self.selected.is_none())
                                .on_click(cx.listener(|v, _, w, cx| v.rpc_call(w, cx))),
                        )
                    }),
            )
            .child(
                row()
                    .flex_1()
                    .overflow_hidden()
                    .when_some(self.log.as_ref(), |s, log| s.child(log.view(cx)))
                    .child(
                        column()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(
                                Editor::new(if self.show_headers {
                                    self.inspection.as_ref().unwrap_or(&self.output)
                                } else {
                                    &self.output
                                })
                                .aria_label("gRPC response")
                                .readonly(true)
                                .h(relative(1.)),
                            ),
                    ),
            );
        let card = column()
            .w(px((f32::from(size.width) - 32.).min(990.)))
            .h(px((f32::from(size.height) - 36.).min(690.)))
            .p_4()
            .gap_3()
            .bg(theme.bg_panel)
            .text_color(theme.text_primary)
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .child(top)
            .child(self.saved_controls(cx))
            .child(
                row()
                    .gap_2()
                    .items_center()
                    .child(
                        div().flex_1().child(
                            Input::new(&self.metadata)
                                .small()
                                .disabled(busy)
                                .aria_label("Metadata JSON"),
                        ),
                    )
                    .child(
                        div().w(px(150.)).child(
                            Input::new(&self.deadline)
                                .small()
                                .disabled(busy)
                                .aria_label(tr("Deadline, seconds")),
                        ),
                    )
                    .child(
                        btn(
                            "rpc-headers",
                            tr("Headers and trailers"),
                            "Headers and trailers",
                        )
                        .selected(self.show_headers)
                        .disabled(self.inspection.is_none())
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(r) = &mut v.grpc {
                                r.show_headers = !r.show_headers;
                                cx.notify();
                            }
                        })),
                    ),
            )
            .child(
                row()
                    .flex_1()
                    .overflow_hidden()
                    .gap_3()
                    .child(left)
                    .child(right),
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
    pub(super) fn open_rpc(&mut self, w: &mut Window, cx: &mut Cx) {
        self.defer_restart();
        let address = field(
            "http://127.0.0.1:50051",
            "https://grpc.example.com",
            false,
            w,
            cx,
        );
        let filter = field("", tr("Filter methods"), false, w, cx);
        cx.subscribe(&filter, |v, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(r) = &mut v.grpc
            {
                r.refresh(cx);
                cx.notify();
            }
        })
        .detach();
        focus(&address, w, cx);
        self.grpc = Some(Client {
            address,
            metadata: field("", r#"Metadata JSON  {"x-team":"qa"}"#, false, w, cx),
            deadline: field("", tr("Deadline, seconds"), false, w, cx),
            inspection: None,
            show_headers: false,
            filter,
            label: field("", tr("Saved call name"), false, w, cx),
            schema: None,
            remote: None,
            methods: Vec::new(),
            selected: None,
            scroll: gpui::UniformListScrollHandle::new(),
            input: code("{}".into(), true, w, cx),
            output: code(String::new(), true, w, cx),
            job: None,
            log: None,
            writer: None,
            message: String::new(),
        });
        cx.notify();
    }
    pub(super) fn close_rpc(&mut self, w: &mut Window, cx: &mut Cx) {
        self.grpc = None;
        w.focus(&self.root, cx);
        cx.notify();
    }
    fn cancel_rpc(&mut self, cx: &mut Cx) {
        if let Some(r) = &mut self.grpc {
            r.job = None;
            r.writer = None;
            r.message = tr("Request cancelled").into();
            cx.notify();
        }
    }

    fn rpc_task(
        &mut self,
        w: &mut Window,
        cx: &mut Cx,
        task: impl Future<Output = Result<ResultData, String>> + Send + 'static,
    ) {
        let Some(r) = &mut self.grpc else { return };
        if r.job.is_some() {
            return;
        }
        let token = Uuid::new_v4();
        let limit = Duration::from_secs(self.timeout);
        let job = tokio::spawn(async move {
            tokio::time::timeout(limit, task)
                .await
                .map_err(|_| "gRPC timeout".to_string())?
        });
        r.inspection = None;
        r.show_headers = false;
        r.job = Some(Job(token, job.abort_handle()));
        r.log = None;
        r.message = tr("Working…").into();
        r.output = code(String::new(), true, w, cx);
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = job
                .await
                .unwrap_or_else(|_| Err("Request cancelled".into()));
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(r) = v
                    .grpc
                    .as_mut()
                    .filter(|r| r.job.as_ref().is_some_and(|j| j.0 == token))
                else {
                    return;
                };
                r.job = None;
                match result {
                    Ok(data) => r.install(data, w, cx),
                    Err(msg) => r.message = tr(&msg).to_owned(),
                }
                cx.notify()
            });
        })
        .detach();
    }

    fn rpc_files(&mut self, w: &mut Window, cx: &mut Cx) {
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: None,
        });
        let id = self.grpc.as_ref().map(|r| r.address.entity_id());
        cx.spawn_in(w, async move |this, cx| {
            let Ok(Ok(Some(files))) = paths.await else {
                return;
            };
            let _ = this.update_in(cx, |v, w, cx| {
                if v.grpc.as_ref().map(|r| r.address.entity_id()) != id {
                    return;
                }
                v.rpc_task(w, cx, async move {
                    let schema = tokio::task::spawn_blocking(move || rpc::local(files))
                        .await
                        .map_err(|_| "Could not load schema")??;
                    Ok(ResultData::Schema(schema, None))
                });
            });
        })
        .detach();
    }
    fn rpc_reflect(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(r) = &self.grpc else { return };
        let address = read(&r.address, cx);
        self.rpc_task(w, cx, async move {
            Ok(ResultData::Schema(
                rpc::reflect(&address).await?,
                Some(address),
            ))
        });
    }

    pub(super) fn rpc_call(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(r) = &mut self.grpc else {
            return;
        };
        if r.job.is_some() {
            return r.send_live(w, cx);
        }
        let address = read(&r.address, cx);
        if r.remote.as_ref().is_some_and(|a| *a != address) {
            r.message = tr("Reload reflection for this server").into();
            return cx.notify();
        }
        let (Some(schema), Some(name)) = (r.schema.clone(), r.selected.clone()) else {
            return;
        };
        let options = match rpc::CallOptions::parse(&read(&r.metadata, cx), &read(&r.deadline, cx))
        {
            Ok(options) => options,
            Err(e) => {
                r.message = e;
                return cx.notify();
            }
        };
        let input = r.input.read(cx).value().to_string();
        self.rpc_task(w, cx, async move {
            rpc::invoke_with(&schema, &address, &name, &input, options)
                .await
                .map(ResultData::Reply)
        });
    }
}
