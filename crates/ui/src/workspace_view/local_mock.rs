mod server;
use super::*;
use layout::{btn, column, row};
use server::{Mode, Server};

pub(super) enum LocalMock {
    Preview(Code),
    Serving(Server),
}

impl InsomniaAppView {
    pub(super) fn prepare_mock(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.local_mock.is_some() {
            return self.note("Stop the current mock first", false, cx);
        }
        let Some(text) = self
            .current()
            .and_then(|t| t.response.as_ref())
            .filter(|r| !r.historical && r.result.full_body.is_none())
            .and_then(|r| server::fixture(&r.result.body))
        else {
            return self.note(
                "Send a request with a complete JSON response up to 64 KiB",
                true,
                cx,
            );
        };
        self.defer_restart();
        self.local_mock = Some(LocalMock::Preview(code(text, true, w, cx)));
        cx.notify();
    }
    fn start_mock(&mut self, cx: &mut Cx) {
        let Some(LocalMock::Preview(editor)) = &self.local_mock else {
            return;
        };
        match Server::start(editor.read(cx).value().to_string()) {
            Ok(server) => {
                self.local_mock = Some(LocalMock::Serving(server));
                cx.notify();
            }
            Err(_) => self.note("Could not start a local mock", true, cx),
        }
    }
}

impl LocalMock {
    pub(super) fn banner(&self, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let content = column()
            .w_full()
            .flex_shrink_0()
            .bg(t.bg_panel)
            .py_1()
            .px_3()
            .border_b_1()
            .border_color(t.border);
        let bar = row()
            .w_full()
            .gap_2()
            .text_xs()
            .child(div().text_color(t.accent_hover).child(tr("Local mock")));
        let close = |label| {
            btn("mock-stop", tr(label), label).on_click(cx.listener(|v, _, _, cx| {
                v.local_mock = None;
                cx.notify();
            }))
        };
        match self {
            LocalMock::Preview(editor) => content
                .child(
                    bar.child(
                        div()
                            .flex_1()
                            .truncate()
                            .child(tr("Review field names before sharing on 127.0.0.1")),
                    )
                    .child(
                        btn("mock-start", tr("Start mock"), "Start mock")
                            .primary()
                            .on_click(cx.listener(|v, _, _, cx| v.start_mock(cx))),
                    )
                    .child(close("Cancel")),
                )
                .child(
                    column().h(px(124.)).overflow_hidden().child(
                        Editor::new(editor)
                            .readonly(true)
                            .aria_label(tr("Mock JSON"))
                            .h(relative(1.)),
                    ),
                ),
            LocalMock::Serving(server) => {
                let url = server.url.clone();
                let mut bar = bar
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(format!("GET {url}")),
                    )
                    .child(
                        btn("mock-copy", tr("Copy URL"), "Copy URL").on_click(cx.listener(
                            move |v, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                v.note("Mock URL copied", false, cx);
                            },
                        )),
                    );
                for (id, label, mode) in [
                    ("mock-ok", "200", Mode::Ok),
                    ("mock-error", "500", Mode::Error),
                    ("mock-slow", "200 + 1s", Mode::Slow),
                ] {
                    bar = bar.child(
                        btn(id, label, label)
                            .selected(*server.mode.borrow() == mode)
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(LocalMock::Serving(server)) = &v.local_mock {
                                    server.mode.send_replace(mode);
                                    cx.notify();
                                }
                            })),
                    );
                }
                content.child(bar.child(close("Stop")))
            }
        }
    }
}
