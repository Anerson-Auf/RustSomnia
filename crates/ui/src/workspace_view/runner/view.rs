use super::*;
use layout::{btn, column, row};

const LABELS: [&str; 6] = [
    "Iterations",
    "Concurrency",
    "Interval, ms",
    "Timeout, s",
    "Expected status",
    "Content-Type (optional)",
];

impl InsomniaAppView {
    pub(in crate::workspace_view) fn runner_view(&self, w: &Window, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let width: f32 = w.viewport_size().width.into();
        let height: f32 = w.viewport_size().height.into();
        let r = self.runner.as_ref().unwrap();
        let environment = r
            .report
            .as_ref()
            .map_or_else(|| self.environment(), |report| report.plan.env.as_ref());
        let title = row()
            .flex_shrink_0()
            .gap_2()
            .child(tr(if r.plugins.open {
                "Plugins"
            } else {
                "Request Runner"
            }))
            .child(
                div()
                    .flex_1()
                    .truncate()
                    .text_color(t.text_secondary)
                    .child(if r.plugins.open {
                        self.ws().name.clone()
                    } else {
                        environment
                            .map_or_else(|| tr("No environment").to_owned(), |e| e.name.clone())
                    }),
            )
            .when(r.report.is_none() && !r.plugins.open, |title| {
                title.child(
                    btn(
                        "runner-plugins",
                        format!("{}  {}", tr("Plugins"), r.plugins.enabled()),
                        "Plugins  Ctrl+P",
                    )
                    .selected(r.plugins.enabled() > 0)
                    .on_click(cx.listener(|v, _, w, cx| v.manage_plugins(w, cx))),
                )
            })
            .child(
                btn(
                    "runner-close",
                    if r.job.is_some() {
                        tr("Minimize")
                    } else if r.plugins.open {
                        tr("Done")
                    } else {
                        "×"
                    },
                    if r.plugins.open { "Done" } else { "Close  Esc" },
                )
                .on_click(cx.listener(|v, _, w, cx| v.close_runner(w, cx))),
            );
        let mut card = column()
            .w(px((width - 32.).min(890.)))
            .h(px((height - 48.).min(680.)))
            .p_3()
            .gap_2()
            .rounded_lg()
            .shadow_lg()
            .border_1()
            .border_color(t.border)
            .bg(t.bg_panel)
            .text_color(t.text_primary)
            .on_mouse_down_out(cx.listener(|v, _, w, cx| v.close_runner(w, cx)))
            .child(title);
        if r.plugins.open {
            card = card
                .w(px((width - 32.).min(646.)))
                .h_auto()
                .max_h(px(height - 48.))
                .p_4()
                .gap_3()
                .child(r.plugins.view(r.confirming, cx));
        } else if let Some(report) = &r.report {
            card = card.child(report.view(r.job.as_ref(), cx));
        } else {
            card = card.child(r.configure(cx));
        }
        if let Some(message) = &r.message {
            card = card.child(div().text_xs().text_color(t.warning).child(message.clone()));
        }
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

impl Runner {
    fn configure(&self, cx: &Cx) -> gpui::Div {
        if let Some(editor) = &self.editor {
            return editor.view(self, cx);
        }
        let t = Theme::default();
        let controls = self
            .settings
            .chunks(4)
            .zip(LABELS.chunks(4))
            .map(|(fields, labels)| {
                row()
                    .gap_2()
                    .flex_shrink_0()
                    .children(fields.iter().zip(labels).map(|(f, &name)| {
                        column()
                            .flex_1()
                            .gap_1()
                            .text_xs()
                            .child(tr(name))
                            .child(Input::new(f).small().aria_label(tr(name)))
                    }))
            });
        let count = self.entries.iter().filter(|e| e.selected).count();
        let mut tools = row()
            .flex_wrap()
            .child(format!("{count}/{}", self.entries.len()));
        for (id, label, selected) in [
            ("run-all", "Select all", true),
            ("run-clear", "Clear selection", false),
        ] {
            tools = tools.child(btn(id, tr(label), label).on_click(cx.listener(
                move |v, _, _, cx| {
                    if let Some(r) = &mut v.runner {
                        for entry in &mut r.entries {
                            entry.selected = selected;
                        }
                        r.message = None;
                        cx.notify();
                    }
                },
            )));
        }
        tools = tools
            .child(
                div().w(px(150.)).child(
                    Input::new(&self.scenario_name)
                        .small()
                        .aria_label(tr("Scenario name")),
                ),
            )
            .child(
                btn("next-run", tr("Next name"), "Next saved scenario name")
                    .on_click(cx.listener(|v, _, w, cx| v.next_scenario(w, cx))),
            );
        for (id, label, save) in [
            ("save-run", "Save scenario", true),
            ("load-run", "Load scenario", false),
        ] {
            tools = tools.child(
                btn(id, tr(label), label)
                    .on_click(cx.listener(move |v, _, w, cx| v.scenario_action(save, w, cx))),
            );
        }
        tools = tools.child(
            btn("copy-rules", tr("Copy checks"), "Copy checks")
                .on_click(cx.listener(|v, _, _, cx| v.copy_rules(cx))),
        );
        for (id, label, export) in [
            ("run-file-in", "Open scenario file", false),
            ("run-file-out", "Export scenario", true),
        ] {
            tools = tools.child(
                btn(id, tr(label), label)
                    .on_click(cx.listener(move |v, _, w, cx| v.scenario_file(export, w, cx))),
            )
        }
        tools = tools.child(div().flex_1()).child(
            div()
                .text_xs()
                .text_color(t.text_secondary)
                .child(tr("Wait before each start, ms")),
        );
        let list = gpui::uniform_list(
            "runner-items",
            self.entries.len(),
            cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                let Some(r) = &v.runner else { return vec![] };
                range
                    .filter_map(|i| {
                        let e = r.entries.get(i)?;
                        let mut line = row()
                            .w_full()
                            .px_1()
                            .h(px(36.))
                            .rounded_md()
                            .when(e.selected, |s| s.bg(t.bg_selected))
                            .child(div().text_color(t.accent_hover).child(if r.cursor == i {
                                "›"
                            } else {
                                " "
                            }))
                            .child(
                                btn(
                                    ("pick-target", i),
                                    if e.selected { "✓" } else { "+" },
                                    &e.label,
                                )
                                .selected(e.selected)
                                .on_click(cx.listener(move |v, _, _, cx| toggle(v, i, cx))),
                            )
                            .child(
                                div()
                                    .id(("target-name", i))
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |v, _, _, cx| toggle(v, i, cx)))
                                    .child(e.label.clone()),
                            );
                        line = line.child(
                            btn(
                                ("step-edit", i),
                                if !e.step.javascript.empty() {
                                    "JavaScript".to_owned()
                                } else if !e.step.chained() {
                                    tr("Checks").to_owned()
                                } else {
                                    format!("→ {}", e.step.outputs().collect::<Vec<_>>().join(", "))
                                },
                                "Step checks and outputs",
                            )
                            .selected(e.step != scenario::Step::default())
                            .on_click(cx.listener(move |v, _, w, cx| v.edit_step(i, None, w, cx))),
                        );
                        for (id, label, hint, up) in [
                            ("step-up", "↑", "Move up  Ctrl+↑", true),
                            ("step-down", "↓", "Move down  Ctrl+↓", false),
                        ] {
                            line = line.child(btn((id, i), label, hint).on_click(cx.listener(
                                move |v, _, _, cx| {
                                    if let Some(r) = &mut v.runner {
                                        r.reorder(i, up);
                                        cx.notify();
                                    }
                                },
                            )));
                        }
                        if let Some(f) = &e.delay {
                            line = line
                                .child(
                                    div()
                                        .w(px(108.))
                                        .child(Input::new(f).small().aria_label(tr("Delay, ms"))),
                                )
                                .child(btn(("reset-delay", i), "×", "Clear delay").on_click(
                                    cx.listener(move |v, _, w, cx| {
                                        if let Some(e) =
                                            v.runner.as_mut().and_then(|r| r.entries.get_mut(i))
                                        {
                                            e.delay = None;
                                            w.focus(&v.root, cx);
                                            cx.notify();
                                        }
                                    }),
                                ));
                        } else {
                            line = line.child(
                                btn(("add-delay", i), tr("+ Delay"), "Delay, ms").on_click(
                                    cx.listener(move |v, _, w, cx| {
                                        if let Some(e) =
                                            v.runner.as_mut().and_then(|r| r.entries.get_mut(i))
                                        {
                                            let f = field("0", "0", false, w, cx);
                                            focus(&f, w, cx);
                                            e.delay = Some(f);
                                            cx.notify();
                                        }
                                    }),
                                ),
                            );
                        }
                        Some(line)
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        let chained = self
            .entries
            .iter()
            .any(|e| e.step.chained() || e.selected && !e.step.javascript.empty());
        let stop = tr("Stop on error");
        column()
            .flex_1()
            .gap_2()
            .child(self.dataset.view(cx))
            .children(controls)
            .when_some(
                self.stream
                    .as_ref()
                    .filter(|_| self.entries.iter().any(|e| e.selected && e.rpc.is_some())),
                |el, ctrl| el.child(ctrl.view(cx)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(t.text_secondary)
                    .child(tr(if chained {
                        "Values reset on each iteration. A failed step stops the scenario."
                    } else {
                        "Concurrency 1 runs in order. Interval sets minimum spacing between starts."
                    })),
            )
            .child(tools)
            .child(column().flex_1().overflow_hidden().child(list))
            .child(
                row()
                    .flex_shrink_0()
                    .child(
                        btn(
                            "run-stop-error",
                            format!(
                                "{} {stop}",
                                if chained || self.stop_on_error {
                                    "✓"
                                } else {
                                    "○"
                                }
                            ),
                            stop,
                        )
                        .selected(chained || self.stop_on_error)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if !chained && let Some(r) = &mut v.runner {
                                r.stop_on_error = !r.stop_on_error;
                                cx.notify();
                            }
                        })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_xs()
                            .text_color(t.text_secondary)
                            .child("↑ ↓  Ctrl+Space"),
                    )
                    .child(
                        btn("run-start", format!("{}  Ctrl+Enter", tr("Run")), "Run")
                            .primary()
                            .on_click(cx.listener(|v, _, w, cx| v.start_runner(false, w, cx))),
                    ),
            )
    }
}

fn toggle(v: &mut InsomniaAppView, i: usize, cx: &mut Cx) {
    if let Some(r) = &mut v.runner
        && let Some(e) = r.entries.get_mut(i)
    {
        r.cursor = i;
        e.selected = !e.selected;
        r.message = None;
        cx.notify();
    }
}

impl Report {
    fn view(&self, job: Option<&Job>, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let count = self.rows.len();
        let failed = self.failed;
        let total = self.plan.order.len() + self.extra;
        let skipped = count - self.timings.len();
        let paused = job.is_some_and(|job| *job.pause.borrow());
        let status = match job {
            Some(_) if paused => "Paused",
            Some(_) => "Running",
            None if self.stopped => "Stopped",
            None => "Finished",
        };
        let mut body = column()
            .flex_1()
            .gap_1()
            .when(self.plan.chained && self.stopped && failed > 0, |c| {
                c.child(
                    div()
                        .text_xs()
                        .text_color(t.warning)
                        .child(tr("A step failed. Remaining requests were skipped.")),
                )
            })
            .child(
                row()
                    .flex_wrap()
                    .gap_2()
                    .child(format!("{}  {count}/{total}", tr(status)))
                    .child(
                        div()
                            .text_color(t.success)
                            .child(format!("✓ {}", count - failed - skipped)),
                    )
                    .child(
                        div()
                            .text_color(t.danger)
                            .child(format!("{} {failed}", tr("Errors"))),
                    )
                    .when(skipped > 0, |r| {
                        r.child(format!("{} {skipped}", tr("Skipped")))
                    })
                    .child(div().text_xs().child(self.summary.clone())),
            )
            .child(
                div().h(px(3.)).w_full().bg(t.border).child(
                    div()
                        .h_full()
                        .bg(t.accent)
                        .w(relative(count as f32 / total as f32)),
                ),
            );
        if count > 0 {
            let recent = &self.rows[count.saturating_sub(80)..];
            let max = recent
                .iter()
                .map(|o| o.record.elapsed_ms)
                .max()
                .unwrap_or(1)
                .max(1);
            let mut chart = row().items_end().gap_1().h(px(30.)).flex_shrink_0();
            for out in recent {
                chart = chart.child(
                    div()
                        .flex_1()
                        .max_w(px(12.))
                        .bg(if out.record.skipped() {
                            t.border
                        } else if out.record.success {
                            t.success
                        } else {
                            t.danger
                        })
                        .h(px(3. + 27. * out.record.elapsed_ms as f32 / max as f32)),
                );
            }
            body = body.child(chart);
        }
        let list = gpui::uniform_list(
            "runner-results",
            count,
            cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                let Some(report) = v.runner.as_ref().and_then(|r| r.report.as_ref()) else {
                    return vec![];
                };
                range
                    .filter_map(|i| {
                        let out = report.rows.get(i)?;
                        let rec = &out.record;
                        let req = &report.plan.targets[rec.target].request;
                        let status = rec.status.map_or_else(
                            || {
                                tr(if rec.stream.as_ref().is_some_and(|s| s.sampled) {
                                    "Sample"
                                } else {
                                    "Error"
                                })
                                .to_owned()
                            },
                            |s| s.to_string(),
                        );
                        let select = report.selected == Some(i);
                        let mut line = row()
                            .px_1()
                            .w_full()
                            .h(px(32.))
                            .rounded_md()
                            .when(select, |s| s.bg(t.bg_selected))
                            .when_some(
                                report.plan.targets[rec.target].step.failure_detail(rec, tr),
                                |line, issue| {
                                    line.child(div().text_xs().text_color(t.danger).child(issue))
                                },
                            )
                            .child(
                                btn(
                                    ("inspect", i),
                                    report.plan_row_label(rec.number),
                                    "View response",
                                )
                                .selected(select)
                                .on_click(
                                    cx.listener(move |v, _, w, cx| {
                                        v.inspect_result(i, false, w, cx)
                                    }),
                                ),
                            )
                            .child(
                                div()
                                    .text_color(if rec.skipped() {
                                        t.text_primary
                                    } else if rec.success {
                                        t.success
                                    } else if out.failure.as_ref().is_some_and(|f| f.name.is_some())
                                    {
                                        t.text_primary
                                    } else {
                                        t.danger
                                    })
                                    .child(if rec.skipped() {
                                        tr("Skipped").to_owned()
                                    } else {
                                        status
                                    }),
                            )
                            .when_some(rec.stream.as_ref(), |line, stats| {
                                line.child(div().text_xs().child(format!(
                                        "{} {}/{}   {} {} ms",
                                        tr("Sent / received"),
                                        stats.sent,
                                        stats.received,
                                        tr("First reply"),
                                        stats
                                            .first_reply_ms
                                            .map_or_else(|| "-".into(), |n| n.to_string())
                                    )))
                            })
                            .when_some(out.failure.as_ref(), |line, failure| {
                                let reason = tr(failure.reason);
                                let label = match &failure.name {
                                    Some(name) => format!("{reason}  {name}"),
                                    None => reason.to_owned(),
                                };
                                line.child(
                                    div()
                                        .max_w(px(304.))
                                        .truncate()
                                        .text_xs()
                                        .text_color(t.danger)
                                        .child(label),
                                )
                            })
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .id(("inspect-name", i))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |v, _, w, cx| {
                                        v.inspect_result(i, false, w, cx)
                                    }))
                                    .child(format!(
                                        "{}  {}",
                                        if report.plan.targets[rec.target].rpc.is_some() {
                                            "gRPC"
                                        } else {
                                            method(&req.method)
                                        },
                                        req.name
                                    )),
                            )
                            .child(format!("{} ms  {} B", rec.elapsed_ms, rec.bytes));
                        if report.selected.is_some() && !select && out.preview.is_some() {
                            line =
                                line.child(
                                    btn(
                                        ("compare-result", i),
                                        tr("Diff"),
                                        "Compare with selected response",
                                    )
                                    .on_click(cx.listener(
                                        move |v, _, w, cx| v.inspect_result(i, true, w, cx),
                                    )),
                                );
                        }
                        Some(line)
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .size_full();
        body = body.child(column().flex_1().overflow_hidden().child(list));
        if let Some(editor) = &self.detail {
            let mut pane = column().flex_1().overflow_hidden();
            let html = self
                .selected
                .and_then(|i| self.rows.get(i))
                .and_then(|out| out.html.as_ref());
            if html.is_some() {
                let label = if self.show_html {
                    tr("View response")
                } else {
                    "HTML"
                };
                let actions = row().gap_2().flex_shrink_0().child(
                    btn("runner-view-html", label, label)
                        .secondary()
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(report) = v.runner.as_mut().and_then(|r| r.report.as_mut())
                            {
                                report.show_html = !report.show_html;
                                cx.notify();
                            }
                        })),
                );
                #[cfg(windows)]
                let actions = actions.when(
                    self.selected
                        .and_then(|i| self.rows[i].interactive.as_ref())
                        .is_some(),
                    |bar| {
                        bar.child(
                            btn(
                                "runner-web-preview",
                                tr("Open web preview"),
                                tr("Run trusted template scripts in a private WebView2 window"),
                            )
                            .secondary()
                            .on_click(cx.listener(|v, _, _, cx| v.open_web_preview(false, cx))),
                        )
                        .child(
                            btn(
                                "runner-web-assets",
                                tr("With assets…"),
                                tr("Choose a local script and stylesheet manifest"),
                            )
                            .secondary()
                            .on_click(cx.listener(|v, _, _, cx| v.open_web_preview(true, cx))),
                        )
                    },
                );
                pane = pane.child(actions);
            }
            if self.show_html
                && let Some(html) = html
            {
                let mut preview = column().gap_2();
                if let Some(panel) = &self.live {
                    preview = preview.child(panel.controls(cx));
                }
                let content = self.live.as_ref().and_then(|p| p.html()).unwrap_or(html);
                pane = pane.child(
                    preview
                        .child(
                            gpui_component::text::TextView::html("runner-html", content.to_owned())
                                .selectable(true),
                        )
                        .id("runner-visualizer")
                        .flex_1()
                        .overflow_y_scroll(),
                );
            } else {
                pane = pane.child(
                    Editor::new(editor)
                        .readonly(true)
                        .h(relative(1.))
                        .aria_label(tr("View response")),
                );
            }
            body = body.child(pane);
        }
        let mut actions = row().flex_wrap().flex_shrink_0();
        if let Some(job) = job {
            let label = if paused { "Resume" } else { "Pause" };
            let pause = job.pause.clone();
            let stop = job.abort.clone();
            actions = actions
                .child(
                    btn(
                        "runner-pause",
                        tr(label),
                        &format!("{}  Ctrl+Space", tr(label)),
                    )
                    .secondary()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        pause.send_replace(!paused);
                        cx.notify();
                    })),
                )
                .child(
                    btn(
                        "runner-stop",
                        tr("Stop"),
                        &format!("{}  Ctrl+Shift+Enter", tr("Stop")),
                    )
                    .danger()
                    .on_click(cx.listener(move |_, _, _, _| stop.abort())),
                );
        } else {
            for (id, json) in [("JSON", true), ("CSV", false)] {
                actions = actions.child(
                    btn(id, id, "Export timings and statuses")
                        .on_click(cx.listener(move |v, _, _, cx| v.export_report(json, cx))),
                );
            }
            if failed > 0 && !self.plan.chained {
                actions = actions.child(
                    btn("retry", tr("Retry failed"), "Retry failed")
                        .secondary()
                        .on_click(cx.listener(|v, _, w, cx| v.start_runner(true, w, cx))),
                );
            }
            actions = actions.child(div().flex_1()).child(
                btn("runner-new", tr("New run"), "New run")
                    .primary()
                    .on_click(cx.listener(|v, _, w, cx| {
                        if !v.runner_busy() {
                            if let Some(r) = &mut v.runner {
                                r.report = None;
                                r.message = None;
                                focus(&r.settings[0], w, cx);
                                cx.notify();
                            }
                        }
                    })),
            );
        }
        body.child(actions)
    }
}
