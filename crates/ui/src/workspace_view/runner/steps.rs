use super::*;
use layout::{btn, column, row};
use scenario::Step;

const LABELS: [&str; 7] = [
    "Status",
    "Max time, ms",
    "Required header",
    "JSON pointer",
    "JSON limit, KiB",
    "Equals",
    "Pass as",
];
const HINTS: [&str; 7] = [
    "201",
    "800",
    "X-Request-Id",
    "/data/id",
    "512",
    "{{order_id}}",
    "order_id",
];

pub(super) struct Editor {
    i: usize,
    fields: [Field; 7],
    advanced: Code,
    scripts: [Code; 3],
    location: Option<javascript::Location>,
    page: usize,
}
impl Editor {
    fn new(i: usize, s: &Step, w: &mut Window, cx: &mut Cx) -> Self {
        let values = [
            s.status.map(|v| v.to_string()).unwrap_or_default(),
            s.max_ms.map(|v| v.to_string()).unwrap_or_default(),
            s.header.clone(),
            s.pointer.clone(),
            s.json_limit_kib.map(|n| n.to_string()).unwrap_or_default(),
            s.expected.clone(),
            s.capture.clone(),
        ];
        Self {
            i,
            page: 0,
            location: s.javascript.location.clone(),
            scripts: [
                &s.javascript.before,
                &s.javascript.after,
                &s.javascript.message,
            ]
            .map(|s| code(s.clone(), false, w, cx)),
            advanced: code(
                if s.rules.empty() {
                    String::new()
                } else {
                    serde_json::to_string_pretty(&s.rules).unwrap_or_default()
                },
                true,
                w,
                cx,
            ),
            fields: std::array::from_fn(|j| field(&values[j], HINTS[j], false, w, cx)),
        }
    }

    fn read(&self, cx: &App) -> Result<Step, &'static str> {
        let [status, time, header, pointer, limit, expected, capture] =
            self.fields.each_ref().map(|f| read(f, cx));
        let status = status.trim();
        let time = time.trim();
        let text = self.advanced.read(cx).value().to_string();
        let rules = if text.trim().is_empty() {
            scenario::Rules::default()
        } else {
            serde_json::from_str(&text).map_err(|_| "Invalid JSON rules")?
        };
        let [before, after, message] = self
            .scripts
            .each_ref()
            .map(|f| f.read(cx).value().to_string());
        let s = Step {
            javascript: javascript::Scripts {
                before,
                after,
                message,
                location: self.location.clone(),
            },
            rules,
            status: (!status.is_empty())
                .then(|| status.parse())
                .transpose()
                .map_err(|_| "Use a status from 100 to 599")?,
            max_ms: (!time.is_empty())
                .then(|| time.parse())
                .transpose()
                .map_err(|_| "Use a positive time limit")?,
            json_limit_kib: (!limit.trim().is_empty())
                .then(|| limit.trim().parse())
                .transpose()
                .map_err(|_| "Use a JSON limit from 1 to 512 KiB")?,
            header: header.trim().into(),
            pointer,
            expected,
            capture: capture.trim().into(),
        };
        s.validate()?;
        Ok(s)
    }
    pub(super) fn view(&self, r: &Runner, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let mut card = column()
            .gap_3()
            .child(div().truncate().child(r.entries[self.i].label.clone()))
            .child(div().text_xs().text_color(t.text_secondary).child(tr(
                "Step checks run in addition to the checks for all requests.",
            )));
        for range in [0..3, 3..5, 5..7] {
            card = card.child(row().gap_2().children(range.map(|j| {
                column()
                    .flex_1()
                    .gap_1()
                    .text_xs()
                    .child(tr(LABELS[j]))
                    .child(
                        Input::new(&self.fields[j])
                            .small()
                            .aria_label(tr(LABELS[j])),
                    )
            })));
        }
        let labels = [
            "JSON rules (schema, numbers, captures)",
            "Before request JS",
            "After response JS",
            "On message JS",
        ];
        let labels = &labels[..if r.entries[self.i].rpc.is_some() {
            4
        } else {
            3
        }];
        let editor = if self.page == 0 {
            &self.advanced
        } else {
            &self.scripts[self.page - 1]
        };
        card = card
            .child(
                row()
                    .gap_1()
                    .flex_wrap()
                    .children(labels.iter().enumerate().map(|(i, &label)| {
                        btn(("runner-script-page", i), tr(label), label)
                            .selected(i == self.page)
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some(e) = v.runner.as_mut().and_then(|r| r.editor.as_mut()) {
                                    e.page = i;
                                    cx.notify()
                                }
                            }))
                    })),
            )
            .child(
                column().h(px(106.)).child(
                    gpui_component::input::Editor::new(editor)
                        .h(relative(1.))
                        .aria_label(tr(labels[self.page])),
                ),
            );
        card.child(div().text_xs().text_color(t.text_secondary).child(tr("A pointer checks existence. Pass as creates a temporary variable for later steps. Use concurrency 1.")))
          .child(row().gap_2()
            .child(btn("clear-step",tr("Clear rules"),"Clear rules").on_click(cx.listener(|v,_,w,cx|v.finish_step(true,w,cx))))
            .child(div().flex_1())
            .child(btn("cancel-step",tr("Cancel"),"Cancel").on_click(cx.listener(|v,_,w,cx|v.dismiss_step(w,cx))))
            .child(btn("apply-step",tr("Apply"),"Apply").primary().on_click(cx.listener(|v,_,w,cx|v.finish_step(false,w,cx)))))
    }
}

impl Runner {
    pub(super) fn reorder(&mut self, i: usize, up: bool) {
        if i >= self.entries.len() {
            return;
        }
        self.cursor = if up {
            i.saturating_sub(1)
        } else {
            (i + 1).min(self.entries.len() - 1)
        };
        self.entries.swap(i, self.cursor);
        self.scroll
            .scroll_to_item(self.cursor, gpui::ScrollStrategy::Nearest);
    }

    fn preset_data(&self, cx: &App) -> Scenario {
        Scenario {
            steps: self
                .entries
                .iter()
                .filter(|e| e.selected)
                .map(|e| (e.id, e.step.clone(), e.delay.as_ref().map(|d| read(d, cx))))
                .collect(),
            settings: self.settings.each_ref().map(|f| read(f, cx)),
            stop: self.stop_on_error,
        }
    }

    pub(super) fn restore(
        &mut self,
        p: &Scenario,
        w: &mut Window,
        cx: &mut Cx,
    ) -> Result<(), &'static str> {
        let positions = positions(&self.entries, p)?;
        self.entries
            .sort_by_key(|e| positions.get(&e.id).copied().unwrap_or(usize::MAX));
        for (i, e) in self.entries.iter_mut().enumerate() {
            e.selected = i < p.steps.len();
            e.step = p.steps.get(i).map(|s| s.1.clone()).unwrap_or_default();
            e.delay = p
                .steps
                .get(i)
                .and_then(|s| s.2.as_ref())
                .map(|s| field(s, "0", false, w, cx));
        }
        self.settings = p.settings.each_ref().map(|s| field(s, "", false, w, cx));
        self.stop_on_error = p.stop;
        self.dataset = dataset::Picker::default();
        self.cursor = 0;
        self.scroll.scroll_to_item(0, gpui::ScrollStrategy::Nearest);
        focus(&self.settings[0], w, cx);
        Ok(())
    }
}
fn positions(entries: &[Entry], p: &Scenario) -> Result<HashMap<Uuid, usize>, &'static str> {
    let ids: HashSet<_> = entries.iter().map(|e| e.id).collect();
    let mut positions = HashMap::new();
    for (i, (id, ..)) in p.steps.iter().enumerate() {
        if !ids.contains(id) || positions.insert(*id, i).is_some() {
            return Err("Saved scenario has unavailable steps");
        }
    }
    Ok(positions)
}

pub(super) fn scenario_name(s: &str) -> Result<&str, &'static str> {
    let s = s.trim();
    if s.chars().count() > 80 || s.chars().any(char::is_control) {
        return Err("Use a scenario name of up to 80 characters");
    }
    Ok(s)
}
impl Desktop {
    fn save_scenario(&mut self, folder: Uuid, name: &str, preset: Scenario) {
        if name.is_empty() {
            self.scenarios.insert(folder, preset);
        } else {
            self.named_scenarios
                .entry(folder)
                .or_default()
                .insert(name.to_owned(), preset);
        }
    }
    fn scenario(&self, folder: Uuid, name: &str) -> Option<&Scenario> {
        if name.is_empty() {
            self.scenarios.get(&folder)
        } else {
            self.named_scenarios.get(&folder)?.get(name)
        }
    }
    fn next_name(&self, folder: Uuid, current: &str) -> Option<String> {
        let names = self.named_scenarios.get(&folder)?;
        names
            .range((
                std::ops::Bound::Excluded(current.to_owned()),
                std::ops::Bound::Unbounded,
            ))
            .next()
            .or_else(|| names.first_key_value())
            .map(|(name, _)| name.clone())
    }
}
#[test]
fn named_scenarios_are_scoped_and_survive_session_round_trip() {
    let mut d = Desktop::default();
    let a = Uuid::new_v4();
    let b = Uuid::new_v4();
    let first = Uuid::new_v4();
    let second = Uuid::new_v4();
    let scenario = |id| Scenario {
        steps: vec![(id, Step::default(), None)],
        settings: Default::default(),
        stop: false,
    };
    d.save_scenario(a, "", scenario(second));
    d.save_scenario(a, "orders", scenario(first));
    d.save_scenario(a, "items", scenario(second));
    d.save_scenario(b, "orders", scenario(second));
    let bytes = serde_json::to_vec(&d).unwrap();
    let d: Desktop = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(d.scenario(a, "orders").unwrap().steps[0].0, first);
    assert_eq!(d.scenario(b, "orders").unwrap().steps[0].0, second);
    assert_eq!(d.scenario(a, "").unwrap().steps[0].0, second);
    assert_eq!(d.next_name(a, "orders").as_deref(), Some("items"));
    assert_eq!(d.next_name(a, "items").as_deref(), Some("orders"));
    assert!(d.scenario(b, "items").is_none());
    assert!(scenario_name("a\nb").is_err());
}
impl InsomniaAppView {
    pub(super) fn next_scenario(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(r) = &mut self.runner else { return };
        if let Some(name) = self
            .desktop
            .next_name(r.preset, read(&r.scenario_name, cx).trim())
        {
            r.scenario_name.update(cx, |x, cx| x.set_value(name, w, cx));
            r.message = Some(tr("Choose Load scenario to apply").to_owned());
        } else {
            r.message = Some(tr("No saved scenario here").to_owned());
        }
        cx.notify();
    }
    pub(super) fn copy_rules(&mut self, cx: &mut Cx) {
        let Some(r) = &mut self.runner else {
            return;
        };
        let selected = r
            .entries
            .iter()
            .filter(|e| e.selected)
            .map(|e| &e.step)
            .collect::<Vec<_>>();
        if selected.iter().any(|s| !s.javascript.empty()) {
            r.message = Some(tr("Use Export scenario to include script source").into());
            return cx.notify();
        }
        let result = portable(&selected);
        r.message = Some(
            tr(match result {
                Ok(json) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(json));
                    "Copied step checks in selection order"
                }
                Err(error) => error,
            })
            .into(),
        );
        cx.notify();
    }

    pub(super) fn scenario_action(&mut self, save: bool, w: &mut Window, cx: &mut Cx) {
        if save && !self.ensure_runner_selection(|v, w, cx| v.scenario_action(true, w, cx), w, cx) {
            return;
        }
        let Some(r) = &self.runner else { return };
        let key = r.preset;
        let raw = read(&r.scenario_name, cx);
        let name = match scenario_name(&raw) {
            Ok(name) => name,
            Err(e) => {
                self.runner.as_mut().unwrap().message = Some(tr(e).to_owned());
                return cx.notify();
            }
        };
        let result = if save {
            self.plan(r, cx)
                .and_then(|_| {
                    if r.entries.iter().any(|e| e.selected && e.rpc.is_some()) {
                        return Err("gRPC steps are temporary. Save the call in the gRPC client.");
                    }
                    if r.entries
                        .iter()
                        .any(|e| e.selected && locate(&self.ws().collections, e.id).is_none())
                    {
                        return Err("Save the requests before saving a scenario");
                    }
                    Ok(r.preset_data(cx))
                })
                .map(|preset| {
                    self.desktop.save_scenario(key, name, preset);
                    self.revision += 1;
                    "Scenario saved locally"
                })
        } else if let Some(preset) = self.desktop.scenario(key, name) {
            self.runner
                .as_mut()
                .unwrap()
                .restore(preset, w, cx)
                .map(|_| "Scenario loaded")
        } else {
            Err("No saved scenario here")
        };
        self.runner.as_mut().unwrap().message = Some(tr(result.unwrap_or_else(|e| e)).to_owned());
        cx.notify();
    }

    pub(in crate::workspace_view) fn step_from_tree(
        &mut self,
        id: Uuid,
        path: &str,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.runner_busy() {
            return self.note("Runner is busy", true, cx);
        }
        self.open_runner(None, w, cx);
        let Some(r) = &mut self.runner else {
            return;
        };
        let Some(i) = r.entries.iter().position(|e| e.id == id) else {
            return;
        };
        let mut step = r.entries[i].step.clone();
        step.pointer = path.to_owned();
        self.edit_step(i, Some(step), w, cx);
    }

    pub(super) fn edit_step(&mut self, i: usize, step: Option<Step>, w: &mut Window, cx: &mut Cx) {
        let Some(r) = &mut self.runner else { return };
        let Some(e) = r.entries.get(i) else { return };
        r.cursor = i;
        let first = if step.is_some() { 5 } else { 0 };
        let editor = Editor::new(i, step.as_ref().unwrap_or(&e.step), w, cx);
        focus(&editor.fields[first], w, cx);
        r.editor = Some(editor);
        r.message = None;
        cx.notify();
    }

    fn dismiss_step(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(r) = &mut self.runner {
            r.editor = None;
            r.message = None;
        }
        w.focus(&self.root, cx);
        cx.notify();
    }

    fn finish_step(&mut self, clear: bool, w: &mut Window, cx: &mut Cx) {
        let Some(r) = &mut self.runner else { return };
        let Some(editor) = &r.editor else { return };
        let value = if clear {
            Ok(Step::default())
        } else {
            editor.read(cx)
        };
        match value {
            Ok(step) => {
                let entry = &mut r.entries[editor.i];
                entry.step = step;
                if !clear {
                    entry.selected = true;
                }
                self.dismiss_step(w, cx);
            }
            Err(error) => {
                r.message = Some(tr(error).to_string());
                cx.notify();
            }
        }
    }

    pub(super) fn step_key(
        &mut self,
        key: &str,
        ctrl: bool,
        shift: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        match key {
            "escape" => self.dismiss_step(w, cx),
            "enter" if ctrl => self.finish_step(false, w, cx),
            "tab" => {
                let fields = &self
                    .runner
                    .as_ref()
                    .unwrap()
                    .editor
                    .as_ref()
                    .unwrap()
                    .fields;
                let i = fields
                    .iter()
                    .position(|f| f.read(cx).focus_handle(cx).is_focused(w))
                    .unwrap_or_default();
                focus(
                    &fields[if shift { (i + 5) % 6 } else { (i + 1) % 6 }],
                    w,
                    cx,
                );
            }
            _ => return false,
        }
        true
    }
}
pub(super) fn portable(selected: &[&Step]) -> Result<String, &'static str> {
    for s in selected {
        s.validate()?;
        if !s.rules.portable() {
            return Err("Use a structural schema without literal values before copying");
        }
        if !s.expected.is_empty() && s.reference().is_none() {
            return Err("Replace literal expectations with variables before copying");
        }
    }
    const LIMIT: &str = "Check list is empty or too large";
    if selected.is_empty() {
        return Err(LIMIT);
    }
    let mut buffer = vec![0; 1024 * 1024];
    let mut cursor = std::io::Cursor::new(buffer.as_mut_slice());
    serde_json::to_writer_pretty(&mut cursor, selected).map_err(|_| LIMIT)?;
    let len = cursor.position() as usize;
    buffer.truncate(len);
    String::from_utf8(buffer).map_err(|_| LIMIT)
}

#[test]
fn shared_checks_preserve_order_and_reject_literal_values() {
    let first = Step {
        pointer: "/id".into(),
        capture: "order_id".into(),
        ..Step::default()
    };
    let mut second = Step {
        pointer: "/id".into(),
        expected: "{{order_id}}".into(),
        ..Step::default()
    };
    let text = portable(&[&first, &second]).unwrap();
    let rules: Vec<Step> = serde_json::from_str(&text).unwrap();
    assert!(rules == [first.clone(), second.clone()]);
    second.expected = "private".into();
    assert!(portable(&[&first, &second]).is_err());
    assert!(serde_json::from_str::<Step>(r#"{"stauts":201}"#).is_err());
}
