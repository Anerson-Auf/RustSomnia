use super::*;

pub(super) struct Picker {
    source: Uuid,
    title: String,
    items: Vec<refresh::Choice>,
    cursor: usize,
    scroll: gpui::UniformListScrollHandle,
}

impl InsomniaAppView {
    pub(super) fn pick_endpoint(&mut self, i: usize, w: &mut Window, cx: &mut Cx) {
        let Some(b) = &self.browser else { return };
        let Some(&index) = b.catalog.visible.get(i) else {
            return;
        };
        let row = &b.catalog.rows[index];
        let id = row.id;
        let picker = b.catalog.review.as_ref().and_then(|review| {
            if review.changes[&id] != refresh::Change::Ambiguous {
                return None;
            }
            Some(Picker {
                source: id,
                title: format!("{} {}", method(&row.method), row.path),
                items: review.choices(self.ws(), &self.desktop.openapi, &b.catalog.links[&id]),
                cursor: 0,
                scroll: gpui::UniformListScrollHandle::new(),
            })
        });
        let b = self.browser.as_mut().unwrap();
        b.cursor = i;
        b.picker = picker;
        if b.picker.is_some() {
            w.focus(&self.root, cx);
        } else {
            b.catalog.toggle(id);
            if !b.catalog.selected.contains(&id)
                && let Some(review) = &mut b.catalog.review
            {
                review.release(id);
            }
            w.focus(&b.input.focus_handle(cx), cx);
        }
        cx.notify();
    }

    fn finish_choice(&mut self, index: Option<usize>, w: &mut Window, cx: &mut Cx) {
        let Some(b) = &mut self.browser else { return };
        let Some(mut picker) = b.picker.take() else {
            return;
        };
        if let Some(i) = index
            && i < picker.items.len()
            && let Some(review) = &mut b.catalog.review
            && review.resolve(picker.source, picker.items.swap_remove(i))
        {
            b.catalog.selected.insert(picker.source);
        }
        w.focus(&b.input.focus_handle(cx), cx);
        cx.notify();
    }

    pub(super) fn choice_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) {
        let Some(p) = self.browser.as_mut().and_then(|b| b.picker.as_mut()) else {
            return;
        };
        match key {
            "escape" => self.finish_choice(None, w, cx),
            "enter" | "space" => {
                let i = p.cursor;
                self.finish_choice(Some(i), w, cx);
            }
            "up" | "down" => {
                p.cursor = if key == "up" {
                    p.cursor.saturating_sub(1)
                } else {
                    (p.cursor + 1).min(p.items.len().saturating_sub(1))
                };
                p.scroll
                    .scroll_to_item(p.cursor, gpui::ScrollStrategy::Nearest);
                cx.notify();
            }
            _ => {}
        }
    }
}

impl Picker {
    pub(super) fn view(&self, w: &Window, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let size = w.viewport_size();
        let list = gpui::uniform_list(
            "source-choices",
            self.items.len(),
            cx.processor(move |v, range: std::ops::Range<usize>, _, cx| {
                let Some(p) = v.browser.as_ref().and_then(|b| b.picker.as_ref()) else {
                    return vec![];
                };
                range
                    .filter_map(|i| {
                        let option = p.items.get(i)?;
                        let fields = option
                            .fields
                            .iter()
                            .map(|s| tr(s))
                            .collect::<Vec<_>>()
                            .join(", ");
                        let detail = format!("{}   {}", tr(option.change.label()), fields);
                        Some(
                            column()
                                .id(SharedString::from(format!("choose-{}", option.id)))
                                .role(gpui::Role::Button)
                                .aria_label(format!("{} {}", option.label, detail))
                                .aria_position_in_set(i + 1)
                                .aria_size_of_set(p.items.len())
                                .w_full()
                                .h(px(50.))
                                .px_2()
                                .justify_center()
                                .rounded_md()
                                .cursor_pointer()
                                .when(p.cursor == i, |s| s.bg(t.bg_selected))
                                .hover(|s| s.bg(t.bg_hover))
                                .child(div().truncate().child(option.label.clone()))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_secondary)
                                        .truncate()
                                        .child(detail),
                                )
                                .on_click(
                                    cx.listener(move |v, _, w, cx| v.finish_choice(Some(i), w, cx)),
                                ),
                        )
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&self.scroll)
        .size_full();
        column()
            .absolute()
            .inset_0()
            .occlude()
            .items_center()
            .justify_center()
            .bg(gpui::rgba(0x07070D99))
            .child(
                column()
                    .w((size.width - px(32.)).min(px(680.)))
                    .h((size.height - px(48.)).min(px(440.)))
                    .p_4()
                    .gap_2()
                    .rounded_lg()
                    .shadow_lg()
                    .border_1()
                    .border_color(t.border)
                    .bg(t.bg_panel)
                    .text_color(t.text_primary)
                    .child(tr("Choose an existing request"))
                    .child(
                        div()
                            .truncate()
                            .text_color(t.text_secondary)
                            .child(self.title.clone()),
                    )
                    .child(
                        column()
                            .flex_1()
                            .overflow_hidden()
                            .border_y_1()
                            .border_color(t.border)
                            .when(self.items.is_empty(), |el| {
                                el.p_3().child(tr("All matches are already linked"))
                            })
                            .child(list),
                    )
                    .child(
                        row()
                            .child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .text_color(t.text_secondary)
                                    .child("↑ ↓   Enter"),
                            )
                            .child(
                                btn("cancel-choice", tr("Cancel"), "Cancel").on_click(
                                    cx.listener(|v, _, w, cx| v.finish_choice(None, w, cx)),
                                ),
                            ),
                    ),
            )
    }
}
