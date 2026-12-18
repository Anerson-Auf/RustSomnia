use super::*;
use gpui_component::Disableable;
use layout::{btn, column, row};
mod choice;
mod model;
pub(super) use model::Catalog;

pub(in crate::workspace_view) struct Browser {
    catalog: Catalog,
    input: Field,
    previous: Option<FocusHandle>,
    scroll: gpui::UniformListScrollHandle,
    cursor: usize,
    picker: Option<choice::Picker>,
    scripts: Option<Code>,
    import_scripts: bool,
}

const FILTER: &str = "Filter by method, path, name or folder";

impl InsomniaAppView {
    pub(super) fn browse_import(&mut self, catalog: Catalog, w: &mut Window, cx: &mut Cx) {
        if self.panel.is_some() || self.browser.is_some() || self.runner_visible() {
            return self.note(
                tr("Close the current dialog and retry the import"),
                true,
                cx,
            );
        }
        let input = field("", tr(FILTER), false, w, cx);
        cx.subscribe(&input, |v, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change)
                && let Some(b) = &mut v.browser
            {
                b.catalog.filter(&read(&input, cx));
                b.cursor = 0;
                b.scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                cx.notify();
            }
        })
        .detach();
        self.defer_restart();
        self.browser = Some(Browser {
            catalog,
            input: input.clone(),
            previous: w.focused(cx),
            scroll: gpui::UniformListScrollHandle::new(),
            cursor: 0,
            picker: None,
            scripts: None,
            import_scripts: false,
        });
        focus(&input, w, cx);
        cx.notify();
    }

    fn toggle_refresh(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(b) = &self.browser
            && !self.ws().unloaded.is_empty()
        {
            let input = b.input.clone();
            return self.fetch_collection(
                move |v, w, cx| {
                    if v.browser.as_ref().is_some_and(|b| b.input == input) {
                        v.toggle_refresh(w, cx);
                    }
                },
                w,
                cx,
            );
        }
        let Some(b) = &self.browser else { return };
        let review = b
            .catalog
            .review
            .is_none()
            .then(|| refresh::Review::new(self.ws(), &self.desktop.openapi, &b.catalog.links));
        let c = &mut self.browser.as_mut().unwrap().catalog;
        c.selected.clear();
        if review.is_none() {
            c.selected.extend(c.rows.iter().map(|r| r.id));
        }
        c.review = review;
        cx.notify();
    }

    fn finish_import(&mut self, save: bool, w: &mut Window, cx: &mut Cx) {
        let Some(b) = &self.browser else { return };
        if save && (self.writing || b.catalog.selected.is_empty()) {
            return;
        }
        if save
            && let Some(review) = &b.catalog.review
            && (review.workspace != self.ws().id
                || !self.can_switch()
                || self.tabs.iter().any(|t| t.live.is_some()))
        {
            return self.note(
                tr("Finish requests and save drafts before updating"),
                true,
                cx,
            );
        }
        let mut b = self.browser.take().unwrap();
        w.focus(b.previous.as_ref().unwrap_or(&self.root), cx);
        if !save {
            return self.note(tr("Import cancelled"), false, cx);
        }
        let mut links = std::mem::take(&mut b.catalog.links);
        links.retain(|id, _| b.catalog.selected.contains(id));
        if let Some(review) = b.catalog.review.take() {
            let (ws, changed, ids) = review.apply(
                self.ws(),
                &self.desktop.openapi,
                &links,
                b.catalog.into_workspace(),
            );
            self.repeat = None;
            self.persist(
                ws,
                move |v, w, cx| {
                    v.desktop.openapi.extend(changed);
                    v.revision += 1;
                    let mut stale = false;
                    for i in 0..v.tabs.len() {
                        let t = &v.tabs[i];
                        if !ids.contains(&t.id) {
                            continue;
                        }
                        if t.dirty || t.running.is_some() || t.live.is_some() {
                            stale = true;
                            continue;
                        }
                        if let Some((folder, r)) = locate(&v.ws().collections, t.id) {
                            v.tabs[i] = Tab::new(r.clone(), Some(folder), true, w, cx);
                        }
                    }
                    if stale {
                        v.note(tr("Updated. Open edits were kept"), false, cx);
                    }
                    cx.notify();
                },
                w,
                cx,
            );
            return;
        }
        let mut hooks = std::mem::take(&mut b.catalog.preview.hooks);
        hooks.retain(|id, _| b.import_scripts && b.catalog.selected.contains(id));
        let index = self.workspaces.len();
        let workspace = b.catalog.preview.workspace.id;
        let ids = b.catalog.preview.v5_ids.take();
        self.persist(
            b.catalog.into_workspace(),
            move |v, w, cx| {
                v.desktop.runner_scripts.extend(hooks);
                v.desktop.openapi.extend(links);
                if let Some(ids) = ids {
                    v.desktop
                        .insomnia_ids
                        .insert(workspace, std::sync::Arc::new(ids));
                }
                v.revision += 1;
                if !v.can_switch() {
                    v.note("Imported. Open the workspace from Switch.", false, cx)
                } else {
                    v.switch_workspace(index, w, cx)
                }
            },
            w,
            cx,
        );
    }

    pub(in crate::workspace_view) fn browser_key(
        &mut self,
        key: &str,
        ctrl: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        let Some(b) = &mut self.browser else {
            return false;
        };
        if b.picker.is_some() {
            self.choice_key(key, w, cx);
            return true;
        }
        match key {
            "escape" => self.finish_import(false, w, cx),
            "enter" if ctrl => self.finish_import(true, w, cx),
            "up" | "down" => {
                b.cursor = if key == "up" {
                    b.cursor.saturating_sub(1)
                } else {
                    (b.cursor + 1).min(b.catalog.visible.len().saturating_sub(1))
                };
                b.scroll
                    .scroll_to_item(b.cursor, gpui::ScrollStrategy::Nearest);
            }
            "enter" | "space" if key == "enter" || ctrl => {
                let i = b.cursor;
                self.pick_endpoint(i, w, cx);
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(in crate::workspace_view) fn browser_view(&self, w: &Window, cx: &Cx) -> gpui::Div {
        let b = self.browser.as_ref().unwrap();
        if let Some(p) = &b.picker {
            return p.view(w, cx);
        }
        let c = &b.catalog;
        let t = Theme::default();
        let width: f32 = w.viewport_size().width.into();
        let height: f32 = w.viewport_size().height.into();
        let list = gpui::uniform_list(
            "import-list",
            c.visible.len(),
            cx.processor(|v, range: std::ops::Range<usize>, _, cx| {
                let Some(b) = &v.browser else { return vec![] };
                range.filter_map(|i| b.entry(i, cx)).collect::<Vec<_>>()
            }),
        )
        .track_scroll(&b.scroll)
        .size_full();
        let mut tools = row()
            .flex_wrap()
            .child(div().text_xs().text_color(t.text_secondary).child(format!(
                "{} {} / {}",
                tr("Found"),
                c.visible.len(),
                c.rows.len()
            )))
            .child(div().flex_1());
        for (id, label, replace) in [
            ("import-only", "Only matches", true),
            ("import-add", "Add matches", false),
        ] {
            tools = tools.child(
                btn(id, tr(label), label)
                    .disabled(c.visible.is_empty())
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(b) = &mut v.browser {
                            b.catalog.select_matches(replace);
                            cx.notify()
                        }
                    })),
            );
        }
        tools = tools.child(
            btn("import-clear", tr("Clear selection"), "Clear selection").on_click(cx.listener(
                |v, _, _, cx| {
                    if let Some(b) = &mut v.browser {
                        b.catalog.selected.clear();
                        b.catalog.release_unselected();
                        cx.notify()
                    }
                },
            )),
        );
        let card = column()
            .w(px((width - 32.).min(820.)))
            .h(px((height - 48.).min(650.)))
            .p_4()
            .gap_2()
            .rounded_lg()
            .shadow_lg()
            .border_1()
            .border_color(t.border)
            .bg(t.bg_panel)
            .text_color(t.text_primary)
            .child(
                row()
                    .gap_3()
                    .child(tr("Browse requests"))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(t.text_secondary)
                            .child(c.preview.workspace.name.clone()),
                    )
                    .child(
                        btn("import-close", "×", "Close  Esc")
                            .on_click(cx.listener(|v, _, w, cx| v.finish_import(false, w, cx))),
                    ),
            )
            .when(!c.links.is_empty(), |card| {
                card.child(
                    row()
                        .gap_2()
                        .child(
                            btn("refresh-openapi", tr("Update current"), "Update current")
                                .selected(c.review.is_some())
                                .on_click(cx.listener(|v, _, w, cx| v.toggle_refresh(w, cx))),
                        )
                        .child(div().truncate().text_xs().child(self.ws().name.clone()))
                        .when_some(c.review.as_ref(), |s, review| {
                            s.child(format!(
                                "{} {}",
                                tr("Kept outside the spec"),
                                review.retained
                            ))
                        }),
                )
            })
            .when(c.duplicate_ids > 0, |card| {
                card.child(div().text_xs().text_color(t.accent_hover).child(format!(
                    "{} {}. {}",
                    tr("Repeated operation IDs"),
                    c.duplicate_ids,
                    tr("Check the method and path before importing")
                )))
            })
            .child(Input::new(&b.input).aria_label(tr(FILTER)))
            .child(tools)
            .when(
                !c.preview.hooks.is_empty() || c.preview.unsupported_js,
                |el| {
                    el.child(
                        row()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                btn(
                                    "collect-runner-scripts",
                                    tr("Import scripts into Runner"),
                                    "Import scripts into Runner",
                                )
                                .disabled(c.preview.unsupported_js)
                                .selected(b.import_scripts)
                                .on_click(cx.listener(
                                    |v, _, _, cx| {
                                        if let Some(b) = v.browser.as_mut() {
                                            b.import_scripts = !b.import_scripts;
                                            cx.notify();
                                        }
                                    },
                                )),
                            )
                            .child(div().text_xs().child(tr(if c.preview.unsupported_js {
                                "External or invalid scripts cannot be imported"
                            } else if b.import_scripts {
                                "Review JavaScript in step checks before running"
                            } else {
                                "JavaScript excluded by default"
                            }))),
                    )
                },
            )
            .when_some(
                b.scripts.as_ref().filter(|_| !b.import_scripts),
                |card, editor| {
                    card.child(
                        column().h(px(120.)).child(
                            Editor::new(editor)
                                .readonly(true)
                                .aria_label(tr("Skipped Postman scripts"))
                                .h_full(),
                        ),
                    )
                },
            )
            .child(
                column()
                    .flex_1()
                    .overflow_hidden()
                    .border_y_1()
                    .border_color(t.border)
                    .when(c.visible.is_empty(), |s| {
                        s.p_3().text_color(t.text_secondary).child(tr("No matches"))
                    })
                    .child(list),
            )
            .child(
                row()
                    .flex_wrap()
                    .text_xs()
                    .gap_3()
                    .child(format!("{} {}", tr("Selected"), c.selected.len()))
                    .text_color(t.text_secondary)
                    .child(format!(
                        "{} {}",
                        tr("Environments"),
                        c.preview.workspace.environments.len()
                    ))
                    .child(format!(
                        "{} {}",
                        tr(if b.import_scripts {
                            "Omissions before script import"
                        } else {
                            "Skipped requests or scripts"
                        }),
                        c.preview.skipped + c.preview.scripts.len()
                    ))
                    .when(!b.import_scripts && !c.preview.scripts.is_empty(), |el| {
                        el.child(
                            btn(
                                "show-postman-skips",
                                tr("Skipped Postman scripts"),
                                "Skipped Postman scripts",
                            )
                            .selected(b.scripts.is_some())
                            .on_click(cx.listener(|v, _, w, cx| {
                                if let Some(b) = v.browser.as_mut() {
                                    if b.scripts.take().is_none() {
                                        b.scripts = Some(code(
                                            b.catalog.preview.scripts.join("\n"),
                                            false,
                                            w,
                                            cx,
                                        ));
                                    }
                                    cx.notify()
                                }
                            })),
                        )
                    })
                    .child(div().flex_1())
                    .child("↑ ↓   Ctrl+Space"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(t.text_secondary)
                    .child(tr("Check authentication and variables before sending.")),
            )
            .child(
                row()
                    .child(div().flex_1().truncate().child(tr(if c.review.is_some() {
                        "Existing environment and local edits stay in place"
                    } else {
                        "New workspace"
                    })))
                    .child(
                        btn("import-cancel", tr("Cancel"), "Cancel")
                            .on_click(cx.listener(|v, _, w, cx| v.finish_import(false, w, cx))),
                    )
                    .child(
                        btn(
                            "import-confirm",
                            format!(
                                "{}  Ctrl+Enter",
                                tr(if c.review.is_some() {
                                    "Apply selected"
                                } else {
                                    "Import selected"
                                })
                            ),
                            if c.review.is_some() {
                                "Apply selected"
                            } else {
                                "Import selected"
                            },
                        )
                        .primary()
                        .disabled(c.selected.is_empty() || self.writing)
                        .on_click(cx.listener(|v, _, w, cx| v.finish_import(true, w, cx))),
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

impl Browser {
    fn entry(&self, i: usize, cx: &Cx) -> Option<impl IntoElement + use<>> {
        let r = self.catalog.rows.get(*self.catalog.visible.get(i)?)?;
        let id = r.id;
        let selected = self.catalog.selected.contains(&id);
        let t = Theme::default();
        let change = self.catalog.review.as_ref().map(|s| s.changes[&id]);
        let fields = self
            .catalog
            .review
            .as_ref()
            .and_then(|s| s.fields.get(&id))
            .map(|fields| fields.iter().map(|f| tr(f)).collect::<Vec<_>>().join(", "))
            .unwrap_or_default();
        let label = format!(
            "{} {} {} {} {}",
            change.map_or("", |c| tr(c.label())),
            method(&r.method),
            r.path,
            r.name,
            r.folder
        );
        Some(
            row()
                .id(SharedString::from(format!("endpoint-{id}")))
                .role(gpui::Role::CheckBox)
                .aria_label(label)
                .aria_toggled(selected.into())
                .aria_position_in_set(i + 1)
                .aria_size_of_set(self.catalog.visible.len())
                .w_full()
                .h(px(46.))
                .px_2()
                .gap_2()
                .rounded_md()
                .when(
                    change.is_none_or(|c| c.allowed() || c == refresh::Change::Ambiguous),
                    |el| el.cursor_pointer(),
                )
                .when(self.cursor == i, |s| s.bg(t.bg_selected))
                .hover(|s| s.bg(t.bg_hover))
                .child(
                    div()
                        .w(px(18.))
                        .text_color(if selected {
                            t.accent_hover
                        } else {
                            t.text_muted
                        })
                        .child(if selected {
                            "✓"
                        } else if change == Some(refresh::Change::Ambiguous) {
                            "?"
                        } else {
                            "□"
                        }),
                )
                .child(
                    div()
                        .w(px(62.))
                        .text_xs()
                        .text_color(layout::method_color(&r.method))
                        .child(method(&r.method)),
                )
                .child(
                    column()
                        .flex_1()
                        .child(div().truncate().child(r.path.clone()))
                        .when(!r.name.is_empty(), |s| {
                            s.child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_secondary)
                                    .truncate()
                                    .child(r.name.clone()),
                            )
                        }),
                )
                .when_some(change, |el, c| {
                    el.child(
                        column()
                            .max_w(px(246.))
                            .text_xs()
                            .text_color(if c.allowed() || c == refresh::Change::Ambiguous {
                                t.accent_hover
                            } else {
                                t.text_muted
                            })
                            .child(tr(c.label()))
                            .when(!fields.is_empty(), |el| {
                                el.child(div().truncate().child(fields))
                            }),
                    )
                })
                .child(
                    div()
                        .max_w(px(170.))
                        .truncate()
                        .text_xs()
                        .text_color(t.text_secondary)
                        .child(
                            self.catalog
                                .review
                                .as_ref()
                                .and_then(|s| s.manual.get(&id))
                                .unwrap_or(&r.folder)
                                .clone(),
                        ),
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    v.pick_endpoint(i, w, cx);
                })),
        )
    }
}
