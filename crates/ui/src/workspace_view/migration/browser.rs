use super::*;
use gpui_component::Disableable;
use layout::{btn, column, row};
mod model;
pub(super) use model::Catalog;

pub(in crate::workspace_view) struct Browser {
    catalog: Catalog,
    input: Field,
    previous: Option<FocusHandle>,
    scroll: gpui::UniformListScrollHandle,
    cursor: usize,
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
        });
        focus(&input, w, cx);
        cx.notify();
    }

    fn finish_import(&mut self, save: bool, w: &mut Window, cx: &mut Cx) {
        let Some(b) = &self.browser else { return };
        if save && (self.writing || b.catalog.selected.is_empty()) {
            return;
        }
        let b = self.browser.take().unwrap();
        w.focus(b.previous.as_ref().unwrap_or(&self.root), cx);
        if !save {
            return self.note(tr("Import cancelled"), false, cx);
        }
        let index = self.workspaces.len();
        self.persist(
            b.catalog.into_workspace(),
            move |v, w, cx| {
                if v.runner_busy() || v.tabs.iter().any(|t| t.dirty || t.running.is_some()) {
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
                if let Some(&i) = b.catalog.visible.get(b.cursor) {
                    b.catalog.toggle(b.catalog.rows[i].id);
                }
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(in crate::workspace_view) fn browser_view(&self, w: &Window, cx: &Cx) -> gpui::Div {
        let b = self.browser.as_ref().unwrap();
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
            .child(Input::new(&b.input).aria_label(tr(FILTER)))
            .child(tools)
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
                        tr("Skipped requests or scripts"),
                        c.preview.skipped
                    ))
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
                    .child(div().flex_1().truncate().child(tr("New workspace")))
                    .child(
                        btn("import-cancel", tr("Cancel"), "Cancel")
                            .on_click(cx.listener(|v, _, w, cx| v.finish_import(false, w, cx))),
                    )
                    .child(
                        btn(
                            "import-confirm",
                            format!("{}  Ctrl+Enter", tr("Import selected")),
                            "Import selected",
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
        let label = format!("{} {} {} {}", method(&r.method), r.path, r.name, r.folder);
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
                .cursor_pointer()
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
                        .child(if selected { "✓" } else { "□" }),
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
                .child(
                    div()
                        .max_w(px(170.))
                        .truncate()
                        .text_xs()
                        .text_color(t.text_secondary)
                        .child(r.folder.clone()),
                )
                .on_click(cx.listener(move |v, _, w, cx| {
                    if let Some(b) = &mut v.browser {
                        b.cursor = i;
                        b.catalog.toggle(id);
                        w.focus(&b.input.focus_handle(cx), cx);
                        cx.notify();
                    }
                })),
        )
    }
}
