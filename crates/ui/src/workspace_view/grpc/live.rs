use super::*;
use std::collections::VecDeque;

struct Event {
    sequence: u64,
    outgoing: bool,
    text: String,
}

#[derive(Default)]
pub(super) struct History {
    items: VecDeque<Event>,
    bytes: usize,
    last: u64,
    pinned: Option<u64>,
    scroll: gpui::UniformListScrollHandle,
}

impl History {
    fn push(&mut self, outgoing: bool, text: String) {
        self.last += 1;
        self.bytes += text.len();
        self.items.push_back(Event {
            sequence: self.last,
            outgoing,
            text,
        });
        while self.bytes > 4 * 1024 * 1024 || self.items.len() > 128 {
            let evicted = self.items.pop_front().unwrap();
            self.bytes -= evicted.text.len();
            if self.pinned == Some(evicted.sequence) {
                self.pinned = None;
            }
        }
    }

    pub(super) fn view(&self, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let list = gpui::uniform_list(
            "rpc-events",
            self.items.len(),
            cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                let Some(log) = v.grpc.as_ref().and_then(|r| r.log.as_ref()) else {
                    return vec![];
                };
                range
                    .filter_map(|i| {
                        let event = log.items.get(i)?;
                        let id = event.sequence;
                        let direction = tr(if event.outgoing {
                            "Outgoing"
                        } else {
                            "Incoming"
                        });
                        let label = format!("#{id}  {direction}  {} B", event.text.len());
                        let selected = log.pinned.unwrap_or(log.last) == id;
                        Some(
                            div()
                                .id(SharedString::from(format!("rpc-event-{id}")))
                                .w_full()
                                .h(px(28.))
                                .flex()
                                .items_center()
                                .px_1()
                                .text_xs()
                                .role(gpui::Role::Button)
                                .aria_label(label.clone())
                                .cursor_pointer()
                                .when(selected, |s| s.bg(t.bg_selected))
                                .hover(|s| s.bg(t.bg_hover))
                                .child(div().truncate().child(label))
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some(client) = &mut v.grpc
                                        && let Some(log) = &mut client.log
                                    {
                                        log.pinned = Some(id);
                                        client.display(w, cx);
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
        column().w(px(182.)).h_full().gap_1().child(list).child(
            btn("rpc-latest", tr("Follow latest"), "Follow latest")
                .selected(self.pinned.is_none())
                .on_click(cx.listener(|v, _, w, cx| {
                    if let Some(r) = &mut v.grpc
                        && let Some(log) = &mut r.log
                    {
                        log.pinned = None;
                        r.display(w, cx);
                        cx.notify();
                    }
                })),
        )
    }
}

impl Client {
    fn display(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(log) = &self.log else { return };
        if let Some((i, event)) = log
            .items
            .iter()
            .enumerate()
            .find(|(_, e)| e.sequence == log.pinned.unwrap_or(log.last))
        {
            log.scroll.scroll_to_item(i, gpui::ScrollStrategy::Nearest);
            self.output = code(event.text.clone(), true, w, cx);
        }
    }

    pub(super) fn send_live(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(writer) = &self.writer else { return };
        let json = self.input.read(cx).value().to_string();
        match writer.send(&json) {
            Ok(()) => {
                if let Some(log) = &mut self.log {
                    log.push(true, json);
                    if log.pinned.is_none() {
                        self.display(w, cx);
                    }
                }
                self.message = tr("Message queued").into();
            }
            Err(err) => self.message = tr(&err).into(),
        }
        cx.notify();
    }
}

impl InsomniaAppView {
    pub(super) fn start_stream(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(client) = &mut self.grpc else { return };
        if client.job.is_some() {
            return;
        }
        let address = read(&client.address, cx);
        if client.remote.as_ref().is_some_and(|a| *a != address) {
            client.message = tr("Reload reflection for this server").into();
            return cx.notify();
        }
        let (Some(schema), Some(name)) = (&client.schema, &client.selected) else {
            return;
        };
        let options =
            match rpc::CallOptions::parse(&read(&client.metadata, cx), &read(&client.deadline, cx))
            {
                Ok(options) => options,
                Err(e) => {
                    client.message = e;
                    return cx.notify();
                }
            };
        client.show_headers = false;
        client.inspection = None;
        let initial = client.input.read(cx).value().to_string();
        let (writer, call) = match schema.open_stream(name, &initial) {
            Ok(pair) => pair,
            Err(e) => {
                client.message = tr(&e).into();
                return cx.notify();
            }
        };
        let mut log = History::default();
        if writer.is_none() {
            log.push(true, initial);
        }
        client.writer = writer;
        client.log = Some(log);
        client.output = code(String::new(), true, w, cx);
        client.message = tr(if client.writer.is_some() {
            "Send one JSON message at a time"
        } else {
            "Waiting for messages"
        })
        .into();
        let token = Uuid::new_v4();
        let (tx, mut rx) = tokio::sync::mpsc::channel(2);
        let job = tokio::spawn(async move { call.run_with(&address, tx, options).await });
        client.job = Some(Job(token, job.abort_handle()));
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            while let Some(text) = rx.recv().await {
                let active = this.update_in(cx, |v, w, cx| {
                    let Some(client) = v
                        .grpc
                        .as_mut()
                        .filter(|r| r.job.as_ref().is_some_and(|j| j.0 == token))
                    else {
                        return false;
                    };
                    let Some(log) = &mut client.log else {
                        return false;
                    };
                    log.push(false, text);
                    for _ in 0..8 {
                        let Ok(text) = rx.try_recv() else { break };
                        log.push(false, text);
                    }
                    if log.pinned.is_none() {
                        client.display(w, cx);
                    }
                    client.message = tr("Receiving").into();
                    cx.notify();
                    true
                });
                if !matches!(active, Ok(true)) {
                    return;
                }
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
            }
            let result = job
                .await
                .unwrap_or_else(|_| Err("Request cancelled".into()));
            let _ = this.update_in(cx, |v, w, cx| {
                if let Some(client) = v
                    .grpc
                    .as_mut()
                    .filter(|r| r.job.as_ref().is_some_and(|j| j.0 == token))
                {
                    client.writer = None;
                    client.job = None;
                    client.message = match result {
                        Ok(metadata) => {
                            client.inspection = Some(code(metadata, true, w, cx));
                            tr("Stream finished").into()
                        }
                        Err(e) => tr(&e).to_owned(),
                    };
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn finish_sending(&mut self, cx: &mut Cx) {
        if let Some(client) = &mut self.grpc
            && client.writer.take().is_some()
        {
            client.message = tr("Sending finished").into();
            cx.notify();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_history_preserves_pin_until_evicted() {
        let mut log = History::default();
        log.push(true, "one".into());
        log.pinned = Some(1);
        for _ in 0..127 {
            log.push(false, "two".into());
        }
        assert_eq!(log.pinned, Some(1));
        log.push(false, "three".into());
        assert_eq!(log.items.len(), 128);
        assert!(log.pinned.is_none());
        log.push(false, "x".repeat(4 * 1024 * 1024));
        assert_eq!(log.items.len(), 1);
        assert_eq!(log.items[0].sequence, 130);
    }
}
