use super::*;
use data::{Inputs, Table};
use layout::{btn, row};

#[derive(Default)]
pub(super) struct Picker {
    data: Option<Arc<Table>>,
    names: Vec<Field>,
    column: usize,
    row: usize,
    reveal: bool,
    pending: Option<Uuid>,
}
impl Picker {
    pub(super) fn len(&self) -> usize {
        self.data.as_ref().map_or(1, |t| t.rows.len())
    }
    pub(super) fn inputs(
        &self,
        count: usize,
        iterations: usize,
        cx: &App,
    ) -> Result<Option<Arc<Inputs>>, &'static str> {
        if self.pending.is_some() {
            return Err("Reading data file");
        }
        let Some(table) = &self.data else {
            return Ok(None);
        };
        let names = self
            .names
            .iter()
            .map(|f| read(f, cx).trim().to_owned())
            .collect();
        Inputs::new(table.clone(), names, count, iterations)
            .map(Arc::new)
            .map(Some)
    }
    pub(super) fn snapshot(&self, cx: &App) -> Option<Table> {
        self.data.as_ref().map(|table| Table {
            columns: self
                .names
                .iter()
                .map(|f| read(f, cx).trim().to_owned())
                .collect(),
            rows: table.rows.clone(),
        })
    }
    pub(super) fn with(table: Table, w: &mut Window, cx: &mut Cx) -> Self {
        let names = table
            .columns
            .iter()
            .map(|key| {
                let f = field(key, "name", false, w, cx);
                cx.subscribe(&f, |_, _, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify()
                    }
                })
                .detach();
                f
            })
            .collect();
        Self {
            data: Some(Arc::new(table)),
            names,
            ..Default::default()
        }
    }

    pub(super) fn view(&self, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let mut line = row().flex_shrink_0().gap_1().text_xs().child(
            btn("data-file", "CSV / JSON", "Load iteration data")
                .selected(self.data.is_some())
                .on_click(cx.listener(|v, _, w, cx| v.pick_data(w, cx))),
        );
        let Some(data) = &self.data else {
            return line.child(div().text_color(t.text_secondary).truncate().child(tr(
                if self.pending.is_some() {
                    "Reading data file"
                } else {
                    "Run once per input row with {{row.name}}"
                },
            )));
        };
        let i = self.column;
        let name = read(&self.names[i], cx);
        let value = if self.reveal {
            data.rows[self.row][i]
                .chars()
                .take(80)
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect::<String>()
        } else {
            tr("Reveal").to_owned()
        };
        for (id, label, hint, step) in [
            ("col-prev", "‹", "Previous column", false),
            ("col-next", "›", "Next column", true),
        ] {
            line = line.child(
                btn(id, label, hint).on_click(cx.listener(move |v, _, w, cx| {
                    if let Some(r) = &mut v.runner {
                        let p = &mut r.dataset;
                        let len = p.names.len();
                        if len == 0 {
                            return;
                        }
                        p.column = (p.column + if step { 1 } else { len - 1 }) % len;
                        p.reveal = false;
                        w.focus(&v.root, cx);
                        cx.notify();
                    }
                })),
            );
            if !step {
                line = line.child(div().max_w(px(116.)).truncate().child(format!(
                    "{}/{}  {}",
                    i + 1,
                    data.columns.len(),
                    data.columns[i]
                )));
            }
        }
        line = line
            .child("→")
            .child(
                div().w(px(100.)).child(
                    Input::new(&self.names[i])
                        .small()
                        .aria_label(tr("Column variable")),
                ),
            )
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .child(format!("{{{{row.{name}}}}}")),
            );
        for (id, label, hint, forward) in [
            ("row-prev", "‹", "Previous row", false),
            ("row-next", "›", "Next row", true),
        ] {
            line = line.child(
                btn(id, label, hint).on_click(cx.listener(move |v, _, _, cx| {
                    if let Some(r) = &mut v.runner {
                        let p = &mut r.dataset;
                        let n = p.len();
                        p.row = (p.row + if forward { 1 } else { n - 1 }) % n;
                        p.reveal = false;
                        cx.notify();
                    }
                })),
            );
            if !forward {
                line = line.child(format!("{} {}/{}", tr("Row"), self.row + 1, self.len()));
            }
        }
        line.child(
            div().max_w(px(92.)).overflow_hidden().child(
                btn("reveal-cell", value, "Show or hide this value")
                    .selected(self.reveal)
                    .on_click(cx.listener(|v, _, _, cx| {
                        if let Some(r) = &mut v.runner {
                            r.dataset.reveal = !r.dataset.reveal;
                            cx.notify();
                        }
                    })),
            ),
        )
        .child(
            btn("clear-data", "×", "Remove data").on_click(cx.listener(|v, _, w, cx| {
                if let Some(r) = &mut v.runner {
                    r.dataset = Self::default();
                    r.message = None;
                    w.focus(&v.root, cx);
                    cx.notify();
                }
            })),
        )
    }
}
impl InsomniaAppView {
    fn pick_data(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(r) = &mut self.runner else { return };
        if r.dataset.pending.is_some() {
            return;
        }
        let key = Uuid::new_v4();
        r.dataset.pending = Some(key);
        r.message = None;
        cx.notify();
        let paths = cx.prompt_for_paths(gpui::PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(w, async move |this, cx| {
            let result = match paths.await {
                Ok(Ok(Some(files))) if !files.is_empty() => Some(
                    tokio::task::spawn_blocking(move || Table::read(&files[0]))
                        .await
                        .unwrap_or(Err("Cannot read data file")),
                ),
                _ => None,
            };
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(r) = v.runner.as_mut().filter(|r| r.dataset.pending == Some(key)) else {
                    return;
                };
                r.dataset.pending = None;
                match result {
                    Some(Ok(table)) => {
                        r.dataset = Picker::with(table, w, cx);
                        r.message = None;
                    }
                    Some(Err(e)) => {
                        r.dataset = Picker::default();
                        r.message = Some(tr(e).into());
                    }
                    None => {}
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Report {
    pub(super) fn plan_row_label(&self, number: usize) -> String {
        match &self.plan.inputs {
            Some(data) => format!("#{number}  {} {}", tr("Row"), data.row(number - 1) + 1),
            None => format!("#{number}"),
        }
    }
}
