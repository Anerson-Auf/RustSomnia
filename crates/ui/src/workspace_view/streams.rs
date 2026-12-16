use super::{
    layout::{btn, column, input, row},
    *,
};
use crate::bridge::{StreamChannels, StreamEvent};
use std::{collections::VecDeque, time::Instant};
use tokio::sync::mpsc;

pub(super) struct Live {
    pub connected: bool,
    sender: Option<mpsc::Sender<String>>,
    message: Field,
    log: VecDeque<(String, String)>,
    bytes: usize,
    count: usize,
    started: Instant,
    follow: bool,
    scroll: gpui::UniformListScrollHandle,
    inspect: Option<Code>,
    environment: String,
}

impl Live {
    pub fn disconnect(&mut self) -> bool {
        if !self.connected {
            return false;
        }
        self.connected = false;
        self.sender.take().is_some()
    }

    fn push(&mut self, event: StreamEvent) {
        let (label, text) = match event {
            StreamEvent::Connected(s) => {
                self.connected = true;
                ("Open", s)
            }
            StreamEvent::Incoming(s) => ("In", s),
            StreamEvent::Outgoing(s) => ("Out", s),
            StreamEvent::Closed(s) => {
                self.connected = false;
                ("End", s)
            }
        };
        let title = format!("{} · {:.2}s", label, self.started.elapsed().as_secs_f32());
        self.bytes += text.len();
        self.log.push_back((title, text));
        self.count += 1;
        while self.log.len() > 200 || self.bytes > 2 * 1024 * 1024 {
            if let Some((_, entry)) = self.log.pop_front() {
                self.bytes -= entry.len();
            } else {
                break;
            }
        }
    }
}

impl InsomniaAppView {
    pub(super) fn connect_stream(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(t) = self.current() else { return };
        if t.running.is_some() {
            if t.method == SomniaMethod::WebSocket {
                self.send_frame(w, cx);
            }
            return;
        }
        let id = t.id;
        let req = self.effective(t, cx);
        let env = self.environment().cloned();
        let environment = env
            .as_ref()
            .map(|e| e.name.clone())
            .unwrap_or_else(|| "No environment".into());
        let workspace = self.ws().id;
        let services = self.services.clone();
        let token = Uuid::new_v4();
        let (sender, messages) = mpsc::channel(8);
        let (events, mut incoming) = mpsc::channel(16);
        let channels = StreamChannels {
            messages,
            events,
            timeout: Duration::from_secs(self.timeout),
        };
        let task =
            tokio::spawn(async move { services.stream(workspace, req, env, channels).await });
        self.defer_restart();
        let Some(t) = self.tab(id) else {
            task.abort();
            return;
        };
        let message = t
            .live
            .take()
            .map(|l| l.message)
            .unwrap_or_else(|| field("", "Text message · Ctrl+Enter", false, w, cx));
        t.error = None;
        t.running = Some((token, task.abort_handle()));
        t.live = Some(Live {
            connected: false,
            sender: Some(sender),
            message,
            log: VecDeque::new(),
            bytes: 0,
            count: 0,
            started: Instant::now(),
            follow: true,
            scroll: Default::default(),
            inspect: None,
            environment,
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut batch = Vec::with_capacity(16);
            while incoming.recv_many(&mut batch, 16).await > 0 {
                let keep = this.update(cx, |v, cx| {
                    let active = v.active == Some(id);
                    let Some(t) = v.tab(id) else { return false };
                    if t.running.as_ref().map(|x| x.0) != Some(token) {
                        return false;
                    }
                    let Some(live) = &mut t.live else {
                        return false;
                    };
                    for event in batch.drain(..) {
                        live.push(event);
                    }
                    if active {
                        if live.follow {
                            live.scroll.scroll_to_item(
                                live.log.len().saturating_sub(1),
                                gpui::ScrollStrategy::Bottom,
                            );
                        }
                        cx.notify();
                    }
                    true
                });
                if !matches!(keep, Ok(true)) {
                    task.abort();
                    return;
                }
                tokio::time::sleep(Duration::from_millis(40)).await;
            }
            let result = task
                .await
                .unwrap_or_else(|_| Err("Stream interrupted".into()));
            let _ = this.update(cx, |v, cx| {
                let Some(t) = v.tab(id) else { return };
                if t.running.as_ref().map(|x| x.0) != Some(token) {
                    return;
                }
                t.running = None;
                t.error = result.err();
                if let Some(live) = t.live.as_mut() {
                    live.connected = false;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn send_frame(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(live) = self.current().and_then(|t| t.live.as_ref()) else {
            return;
        };
        if !live.connected {
            return self.note("Wait for the connection to open", false, cx);
        }
        let text = read(&live.message, cx);
        if text.len() > 1024 * 1024 {
            return self.note("Messages are limited to 1 MiB", true, cx);
        }
        if live
            .sender
            .as_ref()
            .is_none_or(|tx| tx.try_send(text).is_err())
        {
            return self.note("Could not queue message. Try again.", true, cx);
        }
        live.message
            .update(cx, |input, cx| input.set_value("", w, cx));
        cx.notify();
    }

    pub(super) fn stream_view(&self, t: &Tab, cx: &Cx) -> gpui::Div {
        let theme = Theme::default();
        let ws = t.method == SomniaMethod::WebSocket;
        let base = column()
            .size_full()
            .overflow_hidden()
            .p_3()
            .gap_2()
            .bg(theme.bg_sidebar);
        let Some(live) = &t.live else {
            return base
                .items_center()
                .justify_center()
                .child(div().text_color(theme.text_primary).child(if ws {
                    "WebSocket"
                } else {
                    "Server-sent events"
                }))
                .child(if ws {
                    "Enter a ws:// or wss:// URL and connect."
                } else {
                    "Connect to an HTTP event stream."
                });
        };
        let status = if live.connected {
            "Connected"
        } else if t.running.is_some() && live.sender.is_none() {
            "Disconnecting…"
        } else if t.running.is_some() {
            "Connecting…"
        } else {
            "Disconnected"
        };
        let id = t.id;
        let list = gpui::uniform_list(
            ("live-entries", id.as_u128() as usize),
            live.log.len(),
            cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                let Some(live) = v.tab(id).and_then(|t| t.live.as_ref()) else {
                    return vec![];
                };
                range
                    .filter_map(|index| {
                        let (label, text) = live.log.get(index)?;
                        let color = if label.starts_with("Out") {
                            theme.accent_hover
                        } else {
                            theme.success
                        };
                        let sequence = live.count - live.log.len() + index;
                        let preview = text
                            .chars()
                            .take(256)
                            .collect::<String>()
                            .replace(['\r', '\n'], " ");
                        Some(
                            row()
                                .h(px(32.))
                                .gap_1()
                                .child(div().text_xs().text_color(color).child(label.clone()))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_color(theme.text_primary)
                                        .child(preview),
                                )
                                .child(
                                    btn(("view-event", sequence), "View", "View full event")
                                        .on_click(cx.listener(move |v, _, w, cx| {
                                            if let Some(live) =
                                                v.tab(id).and_then(|t| t.live.as_mut())
                                                && let Some(i) = sequence
                                                    .checked_sub(live.count - live.log.len())
                                                && let Some((_, body)) = live.log.get(i)
                                            {
                                                live.inspect =
                                                    Some(code(body.clone(), false, w, cx));
                                                live.follow = false;
                                                cx.notify();
                                            }
                                        })),
                                )
                                .child(
                                    btn(("frame", sequence), "Copy", "Copy full event").on_click(
                                        cx.listener(move |v, _, _, cx| {
                                            if let Some(live) =
                                                v.tab(id).and_then(|t| t.live.as_ref())
                                                && let Some(i) = sequence
                                                    .checked_sub(live.count - live.log.len())
                                                && let Some((_, body)) = live.log.get(i)
                                            {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    body.clone(),
                                                ));
                                                v.note("Event copied", false, cx);
                                            }
                                        }),
                                    ),
                                ),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&live.scroll)
        .size_full();
        let content = if let Some(body) = &live.inspect {
            column()
                .flex_1()
                .overflow_hidden()
                .child(row().flex_shrink_0().child(
                    btn("event-back", "Back to events", "Close event viewer").on_click(
                        cx.listener(move |v, _, _, cx| {
                            if let Some(live) = v.tab(id).and_then(|t| t.live.as_mut()) {
                                live.inspect = None;
                                cx.notify();
                            }
                        }),
                    ),
                ))
                .child(
                    column().flex_1().child(
                        Editor::new(body)
                            .readonly(true)
                            .aria_label("Event details")
                            .h(relative(1.)),
                    ),
                )
        } else {
            column().flex_1().overflow_hidden().child(list)
        };
        base.child(
            row()
                .flex_wrap()
                .flex_shrink_0()
                .child(div().text_color(theme.text_primary).child(status))
                .child(div().flex_1().truncate().child(format!(
                    "{} · {}",
                    live.log.len(),
                    live.environment
                )))
                .child(
                    btn("tail", "Follow", "Follow new events")
                        .selected(live.follow)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(live) = v.tab(id).and_then(|t| t.live.as_mut()) {
                                live.follow = !live.follow;
                                if live.follow {
                                    live.scroll.scroll_to_item(
                                        live.log.len().saturating_sub(1),
                                        gpui::ScrollStrategy::Bottom,
                                    );
                                }
                                cx.notify();
                            }
                        })),
                )
                .child(
                    btn("clear-events", "Clear", "Clear event log").on_click(cx.listener(
                        move |v, _, _, cx| {
                            if let Some(live) = v.tab(id).and_then(|t| t.live.as_mut()) {
                                live.log.clear();
                                live.inspect = None;
                                live.bytes = 0;
                                cx.notify();
                            }
                        },
                    )),
                ),
        )
        .when_some(t.error.clone(), |el, error| {
            el.child(div().text_color(theme.danger).child(error))
        })
        .child(content)
        .when(ws && live.connected, |el| {
            el.child(
                row()
                    .flex_shrink_0()
                    .child(input(&live.message, "WebSocket message"))
                    .child(
                        btn("send-frame", "Send", "Send text message · Ctrl+Enter")
                            .primary()
                            .on_click(cx.listener(|v, _, w, cx| v.send_frame(w, cx))),
                    ),
            )
        })
    }
}
