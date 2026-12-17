use super::*;
use gpui_component::Disableable;
use insomnia_advanced_auth::{Call, Cancel, Scheme};
use layout::{btn, column, row};
use std::sync::Arc;

pub(super) struct Single {
    call: Arc<Call>,
    scheme: Scheme,
    fields: Vec<Field>,
    output: Code,
    message: String,
    job: Option<(Uuid, Cancel)>,
}
impl Drop for Single {
    fn drop(&mut self) {
        if let Some((_, token)) = &self.job {
            token.stop();
        }
    }
}

impl Single {
    fn select(&mut self, scheme: Scheme, w: &mut Window, cx: &mut Cx) {
        if self.job.is_some() {
            return;
        }
        self.scheme = scheme;
        self.fields = scheme
            .fields()
            .iter()
            .map(|(name, mask)| field("", tr(name), *mask, w, cx))
            .collect();
        self.message.clear();
        self.output = code(String::new(), false, w, cx);
        focus(&self.fields[0], w, cx);
        cx.notify();
    }
    pub(super) fn view(&self, w: &Window, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let size = w.viewport_size();
        let busy = self.job.is_some();
        let mut tabs = row().flex_shrink_0().gap_2();
        for (scheme, title) in [
            (Scheme::Digest, "Digest"),
            (Scheme::Ntlm, "NTLM"),
            (Scheme::Aws, "AWS SigV4"),
            (Scheme::OAuth1, "OAuth 1.0"),
        ] {
            if scheme == Scheme::Ntlm && !cfg!(windows) {
                continue;
            }
            tabs = tabs.child(
                btn(title, title, title)
                    .disabled(busy)
                    .selected(self.scheme == scheme)
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if let Some(s) = &mut v.single {
                            s.select(scheme, w, cx)
                        }
                    })),
            );
        }
        let mut form = column().gap_2().flex_shrink_0();
        for ((key, _), value) in self.scheme.fields().iter().zip(&self.fields) {
            form = form.child(
                row()
                    .gap_2()
                    .child(
                        div()
                            .w(px(167.))
                            .text_xs()
                            .text_color(t.text_secondary)
                            .child(tr(key)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(value).small().disabled(busy).aria_label(tr(key))),
                    ),
            );
        }
        let close = if busy { "Cancel" } else { "Close" };
        let card = column()
            .gap_2()
            .w(px((f32::from(size.width) - 32.).min(720.)))
            .h(px((f32::from(size.height) - 32.).min(615.)))
            .p_4()
            .rounded_lg()
            .bg(t.bg_panel)
            .text_color(t.text_primary)
            .border_1()
            .border_color(t.border)
            .child(
                row()
                    .flex_shrink_0()
                    .child(div().flex_1().text_sm().child(self.call.destination()))
                    .child(
                        btn("single-close", tr(close), close)
                            .on_click(cx.listener(|v, _, w, cx| v.close_single(w, cx))),
                    ),
            )
            .child(div().text_xs().text_color(t.text_secondary).child(tr(
                "Direct connection. No saved credentials, history, cookies or redirects.",
            )))
            .child(tabs)
            .child(form)
            .child(
                row()
                    .flex_shrink_0()
                    .child(div().flex_1().text_xs().child(self.message.clone()))
                    .child(
                        btn("single-send", tr("Send once"), "Send once")
                            .primary()
                            .disabled(busy)
                            .on_click(cx.listener(|v, _, w, cx| v.send_single(w, cx))),
                    ),
            )
            .child(
                column().flex_1().overflow_hidden().child(
                    Editor::new(&self.output)
                        .aria_label(tr("Response"))
                        .readonly(true)
                        .h(relative(1.)),
                ),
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
    pub(super) fn open_single(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.current() else {
            return self.note("Open a request first", false, cx);
        };
        let Ok(request) = insomnia_application::request_preparation::RequestPreparation::prepare(
            &self.effective(t, cx),
            self.environment(),
        ) else {
            return self.note("Check the variables in this request", true, cx);
        };
        let call = match Call::prepare(request) {
            Ok(c) => Arc::new(c),
            Err(e) => return self.note(e, true, cx),
        };
        self.defer_restart();
        let mut single = Single {
            call,
            scheme: Scheme::Digest,
            fields: Vec::new(),
            job: None,
            output: code(String::new(), false, w, cx),
            message: String::new(),
        };
        single.select(Scheme::Digest, w, cx);
        self.single = Some(single);
        cx.notify();
    }
    pub(super) fn close_single(&mut self, w: &mut Window, cx: &mut Cx) {
        self.single = None;
        w.focus(&self.root, cx);
        cx.notify();
    }
    fn send_single(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(s) = &self.single else { return };
        if s.job.is_some() {
            return;
        }
        let id = s.fields[0].entity_id();
        let prompt = w.prompt(
            PromptLevel::Warning,
            tr("Send with these credentials?"),
            Some(&s.call.destination()),
            &[tr("Cancel"), tr("Send once")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if matches!(prompt.await, Ok(1)) {
                let _ = this.update_in(cx, |v, w, cx| {
                    if v.single
                        .as_ref()
                        .is_some_and(|s| s.fields[0].entity_id() == id)
                    {
                        v.dispatch_single(w, cx);
                    }
                });
            }
        })
        .detach();
    }
    fn dispatch_single(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(s) = &mut self.single else { return };
        if s.job.is_some() {
            return;
        }
        let scheme = s.scheme;
        let fields = s.fields.iter().map(|f| read(f, cx)).collect();
        let call = s.call.clone();
        let limit = Duration::from_secs(self.timeout);
        let id = Uuid::new_v4();
        let cancel = Cancel::default();
        s.job = Some((id, cancel.clone()));
        s.message = tr("Sending…").into();
        s.output = code(String::new(), false, w, cx);
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result =
                tokio::task::spawn_blocking(move || call.send(scheme, fields, limit, cancel))
                    .await
                    .unwrap_or(Err("Authenticated request failed"));
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(s) = v
                    .single
                    .as_mut()
                    .filter(|s| s.job.as_ref().is_some_and(|j| j.0 == id))
                else {
                    return;
                };
                s.job = None;
                match result {
                    Ok(reply) => {
                        s.message = format!("HTTP {}", reply.status);
                        s.output = code(reply.text, false, w, cx);
                    }
                    Err(e) => s.message = tr(e).into(),
                }
                cx.notify();
            });
        })
        .detach();
    }
}
