use super::*;
use javascript::visualizer::{Frame, Session};
use layout::{btn, column, row};

pub(super) struct Panel {
    id: Uuid,
    task: tokio::task::AbortHandle,
    commands: mpsc::Sender<(u64, u32, String)>,
    revision: u64,
    frame: Option<Frame>,
    fields: HashMap<u32, Field>,
    stopped: bool,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn active(view: &mut InsomniaAppView, id: Uuid) -> Option<&mut Panel> {
    view.runner
        .as_mut()?
        .report
        .as_mut()?
        .live
        .as_mut()
        .filter(|p| p.id == id)
}

impl Panel {
    pub fn open(input: String, w: &mut Window, cx: &mut Cx) -> Self {
        let id = Uuid::new_v4();
        let (commands, mut events) = mpsc::channel::<(u64, u32, String)>(64);
        let (output, mut replies) = mpsc::channel(2);
        // One process per selected row. Closing the report drops the sender and
        // aborts pending reads even if a template never returns from a callback.
        let task = tokio::spawn(async move {
            let Ok((mut session, frame)) = Session::start(&input).await else {
                return;
            };
            if output.send((0, frame)).await.is_err() {
                return;
            }
            while let Some((seq, key, value)) = events.recv().await {
                let Ok(next) = session.dispatch(key, &value).await else {
                    return;
                };
                if output.send((seq, next)).await.is_err() {
                    return;
                }
            }
        })
        .abort_handle();
        cx.spawn_in(w, async move |this, cx| {
            while let Some((seq, frame)) = replies.recv().await {
                if !this
                    .update_in(cx, |v, w, cx| {
                        let Some(panel) = active(v, id) else {
                            return false;
                        };
                        if panel.revision == seq {
                            panel.show(frame, w, cx);
                        }
                        true
                    })
                    .unwrap_or(false)
                {
                    return;
                }
            }
            let _ = this.update_in(cx, |v, _, cx| {
                if let Some(panel) = active(v, id) {
                    panel.stopped = true;
                    cx.notify();
                }
            });
        })
        .detach();
        Self {
            id,
            task,
            commands,
            revision: 0,
            frame: None,
            fields: HashMap::new(),
            stopped: false,
        }
    }

    fn send(&mut self, key: u32, value: String) {
        self.revision += 1;
        if self.commands.try_send((self.revision, key, value)).is_err() {
            self.stopped = true;
            self.task.abort();
        }
    }

    fn show(&mut self, frame: Frame, w: &mut Window, cx: &mut Cx) {
        let id = self.id;
        self.fields.retain(|k, _| {
            frame
                .controls
                .iter()
                .any(|c| c.kind == "text" && *k == c.id)
        });
        for control in &frame.controls {
            if control.kind != "text" {
                continue;
            }
            let key = control.id;
            let f = self.fields.entry(key).or_insert_with(|| {
                let f = field(&control.value, "", false, w, cx);
                cx.subscribe(&f, move |v, input, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change)
                        && let Some(panel) = active(v, id)
                    {
                        let value = read(&input, cx);
                        if !panel.frame.as_ref().is_some_and(|frame| {
                            frame
                                .controls
                                .iter()
                                .any(|c| c.id == key && c.value == value)
                        }) || panel.revision > 0
                        {
                            panel.send(key, value);
                            cx.notify();
                        }
                    }
                })
                .detach();
                f
            });
            if read(f, cx) != control.value {
                f.update(cx, |f, cx| f.set_value(control.value.clone(), w, cx));
            }
        }
        self.revision = 0;
        self.frame = Some(frame);
        cx.notify();
    }

    pub fn html(&self) -> Option<&str> {
        self.frame.as_ref().map(|f| f.html.as_str())
    }

    pub fn controls(&self, cx: &Cx) -> gpui::Div {
        let mut body = column().gap_1().flex_shrink_0();
        if self.stopped {
            return body.child(tr("Visualizer stopped or exceeded its limits"));
        }
        let Some(frame) = &self.frame else {
            return body.child(tr("Loading preview…"));
        };
        let mut buttons = row().flex_wrap();
        for c in &frame.controls {
            let id = self.id;
            let key = c.id;
            let mut value = String::new();
            let label = match c.kind.as_str() {
                "text" => {
                    if let Some(f) = self.fields.get(&key) {
                        body = body.child(
                            row()
                                .gap_2()
                                .child(div().max_w(px(160.)).truncate().child(c.label.clone()))
                                .child(layout::input(f, tr("Visualizer input"))),
                        );
                    }
                    continue;
                }
                "checkbox" | "radio" => {
                    format!("{} {}", if c.checked { "[x]" } else { "[ ]" }, c.label)
                }
                "select" => {
                    let Some(name) = c.options.get(c.selected) else {
                        continue;
                    };
                    value = ((c.selected + 1) % c.options.len()).to_string();
                    format!("{}  {}", c.label, name)
                }
                _ => c.label.clone(),
            };
            buttons = buttons.child(
                btn(("visualizer-action", key as usize), label, &c.label)
                    .secondary()
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(panel) = active(v, id) {
                            panel.send(key, value.clone());
                            cx.notify();
                        }
                    })),
            );
        }
        body.child(buttons)
    }
}
