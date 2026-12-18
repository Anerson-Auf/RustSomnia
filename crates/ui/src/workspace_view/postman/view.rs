use super::*;

impl Panel {
    pub(in crate::workspace_view) fn view(&self, w: &Window, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let size = w.viewport_size();
        let busy = self.pending.is_some();
        let schedule = self.timer.is_some();
        let mut content = column().gap_3()
            .child(row().gap_2()
                .child(div().flex_1().child("Postman Cloud"))
                .when(self.editor.is_none(), |el| el.child(
                    btn("cloud-close", "×", "Close  Esc").disabled(busy)
                        .on_click(cx.listener(|v, _, w, cx| v.hide_cloud(w, cx)))
                )))
            .child(div().text_xs().text_color(t.text_secondary).child(tr(
                "Keep the mirror and its .base file private. They store shared variables in plain text. Cloud calls use your API quota."
            )));
        if let Some((stamp, editor)) = &self.editor {
            let stamp = *stamp;
            content = content
                .child(
                    column()
                        .h((size.height - px(280.)).max(px(180.)))
                        .overflow_hidden()
                        .child(
                            Editor::new(editor)
                                .disabled(busy)
                                .h_full()
                                .aria_label(tr("Edit mirror")),
                        ),
                )
                .child(
                    row()
                        .gap_2()
                        .justify_end()
                        .child(
                            btn("cloud-discard", tr("Discard edits"), "Discard edits")
                                .disabled(busy)
                                .on_click(cx.listener(|v, _, _, cx| {
                                    if let Some(s) = v.postman.as_mut() {
                                        s.editor = None;
                                        s.reset();
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            btn("cloud-save", tr("Save locally"), "Save locally")
                                .primary()
                                .disabled(busy)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    if let Some((_, editor)) =
                                        v.postman.as_ref().and_then(|s| s.editor.as_ref())
                                    {
                                        let text = editor.read(cx).value().to_string();
                                        v.cloud_run(Operation::Save { stamp, text }, w, cx);
                                    }
                                })),
                        ),
                );
        } else {
            if let Some(plan) = &self.review {
                content = content
                    .child(
                        row()
                            .gap_2()
                            .child(div().flex_1().truncate().child(read(&self.mirror, cx)))
                            .child(
                                btn("cloud-config", tr("Change settings"), "Change settings")
                                    .disabled(busy || schedule)
                                    .on_click(cx.listener(|v, _, _, cx| {
                                        if let Some(s) = &mut v.postman {
                                            s.reset();
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    .child(self.changes(plan, cx));
            } else {
                content = content.child(self.setup(cx));
            }
            content = content.child(self.actions(cx));
        }
        let card = content
            .child(
                div()
                    .text_sm()
                    .text_color(if self.failed {
                        t.accent_hover
                    } else {
                        t.text_secondary
                    })
                    .child(tr(self.message)),
            )
            .w((size.width - px(32.)).min(px(700.)))
            .max_h(size.height - px(32.))
            .p_4()
            .rounded_lg()
            .shadow_lg()
            .bg(t.bg_panel)
            .text_color(t.text_primary)
            .border_1()
            .border_color(t.border)
            .id("postman-sync")
            .overflow_y_scroll();
        column()
            .absolute()
            .inset_0()
            .occlude()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x07070D99))
            .child(card)
    }

    fn setup(&self, cx: &Cx) -> gpui::Div {
        let busy = self.pending.is_some();
        let pick = |id, label: &'static str, kind| {
            btn(id, tr(label), label)
                .disabled(busy)
                .on_click(cx.listener(move |v, _, w, cx| v.cloud_file(kind, w, cx)))
        };
        column()
            .gap_2()
            .child(
                Input::new(&self.key)
                    .disabled(busy)
                    .aria_label(tr("Postman API key")),
            )
            .child(
                row()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .child(tr("Enter the collection UID and optional resource IDs")),
                    )
                    .child(pick("cloud-manifest", "Open manifest", FileKind::Manifest)),
            )
            .child(
                column().h(px(174.)).overflow_hidden().child(
                    Editor::new(&self.manifest)
                        .disabled(busy)
                        .h_full()
                        .aria_label(tr("Postman manifest")),
                ),
            )
            .child(
                row()
                    .gap_2()
                    .child(
                        div().flex_1().child(
                            Input::new(&self.mirror)
                                .disabled(busy)
                                .aria_label(tr("Private mirror path")),
                        ),
                    )
                    .child(pick("cloud-path", "Open mirror", FileKind::Existing))
                    .child(pick("cloud-new", "New mirror", FileKind::New)),
            )
    }

    fn changes(&self, plan: &Review, cx: &Cx) -> gpui::Div {
        let mut rows = column().gap_2();
        for (i, r) in plan.rows.iter().enumerate() {
            let label = match r.change {
                Change::Download => "Download",
                Change::Upload => "Upload",
                Change::Merge => "Merge and upload",
                Change::Unchanged => "Unchanged",
                Change::Conflict => "Conflict",
            };
            let mut item = row()
                .gap_2()
                .flex_wrap()
                .child(div().flex_1().truncate().child(r.name.clone()))
                .child(tr(label))
                .when(r.removes, |el| el.child(tr("Includes removals")));
            if !self.synced && (r.change == Change::Conflict || self.choices.contains_key(&r.name))
            {
                for (id, side, label) in [
                    ("cloud-local", Side::Local, "Keep local"),
                    ("cloud-remote", Side::Remote, "Use remote"),
                ] {
                    let name = r.name.clone();
                    item = item.child(
                        btn((id, i), tr(label), label)
                            .selected(self.choices.get(&name) == Some(&side))
                            .disabled(self.pending.is_some())
                            .on_click(cx.listener(move |v, _, w, cx| {
                                if let Some(s) = &mut v.postman {
                                    s.choices.insert(name.clone(), side);
                                    let choices = s.choices.clone();
                                    v.cloud_run(Operation::Preview(choices), w, cx);
                                }
                            })),
                    );
                }
            }
            rows = rows.child(item);
        }
        rows
    }

    fn actions(&self, cx: &Cx) -> gpui::Div {
        let busy = self.pending.is_some();
        let schedule = self.timer.is_some();
        let mut actions = column().gap_2();
        if let Some(plan) = &self.review {
            let has_removals = !self.synced && plan.rows.iter().any(|r| r.removes);
            let options = row()
                .flex_wrap()
                .gap_2()
                .child(
                    btn("cloud-uploads", tr("Allow uploads"), "Allow uploads")
                        .selected(self.uploads)
                        .disabled(busy || schedule)
                        .on_click(cx.listener(|v, _, _, cx| {
                            if let Some(s) = &mut v.postman {
                                s.uploads = !s.uploads;
                                s.removals = false;
                                cx.notify();
                            }
                        })),
                )
                .when(has_removals, |el| {
                    el.child(
                        btn("cloud-removals", tr("Allow removals"), "Allow removals")
                            .selected(self.removals)
                            .disabled(busy || !self.uploads)
                            .on_click(cx.listener(|v, _, _, cx| {
                                if let Some(s) = &mut v.postman {
                                    s.removals = !s.removals;
                                    cx.notify();
                                }
                            })),
                    )
                });
            actions = actions.child(options);
        }
        if self.synced {
            actions=actions.child(div().text_xs().child(tr(
                "Auto sync runs every 5 minutes while this workspace is open. It pauses on conflicts, cloud removals or errors. Closing this panel keeps auto sync running."
            )));
        }
        let mut buttons = row().flex_wrap().gap_2().justify_end();
        if !schedule {
            buttons = buttons
                .child(
                    btn("cloud-edit", tr("Edit mirror"), "Edit mirror")
                        .disabled(busy)
                        .on_click(cx.listener(|v, _, w, cx| v.cloud_run(Operation::Edit, w, cx))),
                )
                .child(
                    btn("cloud-preview", tr("Preview changes"), "Preview changes")
                        .disabled(busy)
                        .on_click(cx.listener(|v, _, w, cx| {
                            if let Some(s) = &mut v.postman {
                                s.reset();
                            }
                            v.cloud_run(Operation::Preview(Choices::new()), w, cx);
                        })),
                );
        }
        if self.synced {
            let label = if schedule {
                "Stop auto sync"
            } else {
                "Start auto sync"
            };
            buttons = buttons.child(btn("cloud-auto", tr(label), label).disabled(busy).on_click(
                cx.listener(|v, _, w, cx| {
                    if let Some(s) = &mut v.postman {
                        if s.timer.take().is_none() {
                            let token = Uuid::new_v4();
                            s.timer = Some(token);
                            v.schedule_cloud(token, w, cx);
                        }
                        cx.notify();
                    }
                }),
            ));
        } else if let Some(plan) = &self.review {
            let stamp = plan.stamp;
            buttons = buttons.child(
                btn("cloud-apply", tr("Apply changes"), "Apply changes")
                    .primary()
                    .disabled(busy || !plan.ready(self.uploads, self.removals))
                    .on_click(cx.listener(move |v, _, w, cx| {
                        if let Some(s) = &v.postman {
                            let action = Operation::Apply {
                                stamp,
                                choices: s.choices.clone(),
                                uploads: s.uploads,
                                removals: s.removals,
                            };
                            v.cloud_run(action, w, cx);
                        }
                    })),
            );
        }
        actions.child(buttons)
    }
}
