use super::{
    layout::{btn, column, row},
    *,
};
use crate::contracts::{Contract, MAX_BODY, MAX_SPEC};
use std::io::{Read, Write};

pub(super) struct Draft {
    pub visible: bool,
    pub dirty: bool,
    source: Code,
    result: Code,
    operation: Field,
    base: String,
    job: Uuid,
}

fn diagnose(
    source: &str,
    base: &str,
    response: Option<(&str, u16, &str, &[u8])>,
) -> Result<String, String> {
    let spec = Contract::parse(source.as_bytes())?;
    if let Some((id, status, mime, body)) = response {
        spec.response(id.trim(), status, mime, body)?;
        return Ok(format!("{}  HTTP {status}  OK", id.trim()));
    }
    let mut report = String::new();
    if !base.is_empty() && base != source {
        let changes = Contract::parse(base.as_bytes()).map(|b| b.compare(&spec));
        match changes {
            Ok(lines) => {
                report.push_str(&lines.join("\n"));
                report.push_str("\n\n");
            }
            Err(_) => report.push_str("Invalid baseline, comparison unavailable\n\n"),
        }
    }
    report.push_str("Operations\n");
    for id in spec.names() {
        report.push_str(id);
        report.push('\n');
    }
    Ok(report)
}

fn location(s: &str) -> Option<gpui_component::input::Position> {
    let (line, col) = s
        .strip_prefix("Invalid specification at line ")?
        .split_once(", column ")?;
    Some(gpui_component::input::Position::new(
        line.parse::<u32>().ok()?.saturating_sub(1),
        col.parse::<u32>().ok()?.saturating_sub(1),
    ))
}

fn open_file(path: &std::path::Path) -> Result<String, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_SPEC as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| "Cannot read specification")?;
    if bytes.len() > MAX_SPEC {
        return Err("Specification exceeds 4 MiB".into());
    }
    String::from_utf8(bytes).map_err(|_| "Expected UTF-8".into())
}
fn save_file(path: &std::path::Path, text: &str) -> Result<(), String> {
    if text.len() > MAX_SPEC {
        return Err("Specification exceeds 4 MiB".into());
    }
    let mut file = std::fs::File::create_new(path).map_err(|_| "Choose a new file name")?;
    file.write_all(text.as_bytes())
        .and_then(|_| file.sync_all())
        .map_err(|_| "Cannot save specification".into())
}

impl InsomniaAppView {
    pub(super) fn edit_contract(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.contract.is_none() {
            let source = code(String::new(), false, w, cx);
            let operation = field("", tr("Operation ID or METHOD /path"), false, w, cx);
            let result = code(tr("Open a file or paste YAML or JSON").into(), false, w, cx);
            cx.subscribe(&source, |v, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change)
                    && let Some(s) = v.contract.as_mut()
                {
                    s.dirty = true;
                    s.job = Uuid::new_v4();
                    cx.notify()
                }
            })
            .detach();
            cx.subscribe(&operation, |v, _, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change)
                    && let Some(s) = v.contract.as_mut()
                {
                    s.job = Uuid::new_v4();
                    cx.notify()
                }
            })
            .detach();
            self.contract = Some(Draft {
                source,
                operation,
                result,
                visible: true,
                dirty: false,
                job: Uuid::new_v4(),
                base: String::new(),
            });
        }
        let s = self.contract.as_mut().unwrap();
        s.visible = true;
        w.focus(&s.source.focus_handle(cx), cx);
        cx.notify();
    }
    pub(super) fn hide_contract(&mut self, cx: &mut Cx) {
        if let Some(s) = &mut self.contract {
            s.visible = false;
            s.job = Uuid::new_v4();
        }
        cx.notify()
    }
    fn spec_file(&mut self, save: bool, w: &mut Window, cx: &mut Cx) {
        let Some(s) = &mut self.contract else { return };
        let text = s.source.read(cx).value().to_string();
        if !save && s.dirty && !text.is_empty() {
            s.result = code(
                tr("Save a copy or clear the editor before opening another file").into(),
                false,
                w,
                cx,
            );
            return cx.notify();
        }
        let job = Uuid::new_v4();
        s.job = job;
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .unwrap_or_else(|| ".".into());
        let target =
            save.then(|| cx.prompt_for_new_path(std::path::Path::new(&home), Some("api.yaml")));
        let file = (!save).then(|| {
            cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            })
        });
        cx.spawn_in(w, async move |this, cx| {
            let path = if let Some(target) = target {
                let Ok(Ok(Some(path))) = target.await else {
                    return;
                };
                path
            } else {
                let Ok(Ok(Some(mut files))) = file.unwrap().await else {
                    return;
                };
                let Some(path) = files.pop() else { return };
                path
            };
            let result = tokio::task::spawn_blocking(move || {
                if save {
                    save_file(&path, &text).map(|_| text)
                } else {
                    open_file(&path)
                }
            })
            .await
            .unwrap_or_else(|_| Err("File operation failed".into()));
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(s) = v.contract.as_mut().filter(|s| s.job == job) else {
                    return;
                };
                match result {
                    Ok(source) => {
                        if !save {
                            s.source
                                .update(cx, |e, cx| e.set_value(source.clone(), w, cx));
                        }
                        s.base = source;
                        s.dirty = false;
                        if save {
                            s.result = code(tr("Copy saved").into(), false, w, cx)
                        } else {
                            v.check_spec(false, w, cx)
                        }
                    }
                    Err(e) => s.result = code(e, false, w, cx),
                }
                cx.notify()
            });
        })
        .detach()
    }
    fn check_spec(&mut self, check: bool, w: &mut Window, cx: &mut Cx) {
        let response = if check {
            self.current()
                .and_then(|t| t.response.as_ref())
                .filter(|r| {
                    !r.historical
                        && r.result.full_body.is_none()
                        && r.result.body.len() <= MAX_BODY
                        && r.result.body_size == r.result.body.len() as u64
                })
                .map(|r| {
                    let mime = r
                        .result
                        .headers
                        .iter()
                        .find(|h| h.name.eq_ignore_ascii_case("content-type"))
                        .map(|h| h.value.clone())
                        .unwrap_or_default();
                    (r.result.status, mime, r.result.body.clone())
                })
        } else {
            None
        };
        let Some(s) = &mut self.contract else { return };
        let job = Uuid::new_v4();
        s.job = job;
        if check && response.is_none() {
            s.result = code(
                tr("Send a request first. A complete response up to 4 MiB is required.").into(),
                false,
                w,
                cx,
            );
            return cx.notify();
        }
        let source = s.source.read(cx).value().to_string();
        let operation = read(&s.operation, cx);
        let base = s.base.clone();
        s.result = code(tr("Checking…").into(), false, w, cx);
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                diagnose(
                    &source,
                    &base,
                    response.as_ref().map(|(status, mime, body)| {
                        (operation.as_str(), *status, mime.as_str(), body.as_slice())
                    }),
                )
            })
            .await
            .unwrap_or_else(|_| Err("Validation failed".into()));
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(s) = v.contract.as_mut().filter(|s| s.job == job) else {
                    return;
                };
                if let Err(e) = &result
                    && let Some(pos) = location(e)
                {
                    s.source
                        .update(cx, |ed, cx| ed.set_cursor_position(pos, w, cx))
                }
                s.result = code(result.unwrap_or_else(|e| e), false, w, cx);
                cx.notify();
            });
        })
        .detach()
    }
    pub(super) fn spec_view(&self, cx: &Cx) -> gpui::Div {
        let d = self.contract.as_ref().unwrap();
        column()
            .absolute()
            .inset_0()
            .occlude()
            .bg(Theme::default().bg_panel)
            .p_3()
            .gap_2()
            .child(
                row()
                    .child(if d.dirty { "OpenAPI *" } else { "OpenAPI" })
                    .child(
                        btn("spec-load", tr("Open file"), "Open file")
                            .on_click(cx.listener(|v, _, w, cx| v.spec_file(false, w, cx))),
                    )
                    .child(
                        btn("spec-save", tr("Save a copy"), "Save a copy")
                            .on_click(cx.listener(|v, _, w, cx| v.spec_file(true, w, cx))),
                    )
                    .child(
                        btn(
                            "spec-check",
                            tr("Validate and compare"),
                            "Validate and compare",
                        )
                        .on_click(cx.listener(|v, _, w, cx| v.check_spec(false, w, cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        btn("spec-hide", "×", "Close  Esc")
                            .on_click(cx.listener(|v, _, _, cx| v.hide_contract(cx))),
                    ),
            )
            .child(
                row()
                    .flex_1()
                    .min_h_0()
                    .items_start()
                    .child(
                        column().flex_1().h_full().child(
                            Editor::new(&d.source)
                                .h_full()
                                .aria_label("OpenAPI YAML / JSON"),
                        ),
                    )
                    .child(
                        column()
                            .w(relative(0.39))
                            .h_full()
                            .gap_2()
                            .child(
                                Input::new(&d.operation)
                                    .aria_label(tr("Operation ID or METHOD /path")),
                            )
                            .child(
                                btn(
                                    "spec-response",
                                    tr("Check active response"),
                                    "Check active response",
                                )
                                .on_click(cx.listener(|v, _, w, cx| v.check_spec(true, w, cx))),
                            )
                            .child(
                                column().flex_1().child(
                                    Editor::new(&d.result)
                                        .readonly(true)
                                        .h_full()
                                        .aria_label("OpenAPI results"),
                                ),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const YAML: &str = "openapi: 3.1.0\npaths:\n  /orders:\n    get:\n      operationId: orders\n      responses:\n        '200':\n          description: OK\n          content:\n            application/json:\n              schema: {type: array}\n";
    #[test]
    fn compare_validate_and_locate_errors() {
        assert!(diagnose(YAML, "", None).unwrap().contains("orders"));
        assert!(diagnose(YAML, "", Some(("orders", 200, "application/json", b"[]"))).is_ok());
        assert!(
            diagnose(
                YAML,
                "",
                Some(("orders", 200, "application/json", br#"{"token":"private"}"#))
            )
            .unwrap_err()
            .contains("/type")
        );
        let changed = YAML.replace("array", "object");
        assert!(diagnose(&changed, YAML, None).unwrap().lines().count() > 2);
        let err = diagnose("openapi: [\n", "", None).unwrap_err();
        assert!(location(&err).is_some());
    }
    #[test]
    fn export_never_replaces_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("api.yaml");
        save_file(&file, YAML).unwrap();
        assert!(save_file(&file, "replace").is_err());
        assert_eq!(open_file(&file).unwrap(), YAML);
    }
}
