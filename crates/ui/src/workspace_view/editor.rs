use super::*;
use layout::{btn, column, command, input, row};
impl InsomniaAppView {
    fn pairs(&self, t: &Tab, rows: &[Pair], files: bool, cx: &Cx) -> gpui::Div {
        let id = t.id;
        let mut toolbar = row().flex_shrink_0().child(
            btn("add-pair", "+ Add row", "Add key and value")
                .secondary()
                .on_click(cx.listener(move |v, _, w, cx| {
                    let Some(t) = v.tab(id) else { return };
                    let pair = Pair::new(id, "", "", true, false, w, cx);
                    focus(&pair.key, w, cx);
                    t.rows().push(pair);
                    cx.notify()
                })),
        );
        if t.section == Section::Params {
            toolbar = toolbar.child(command(Action::SplitQuery, "Extract from URL", cx))
        }
        let mut list = column()
            .gap_1()
            .flex_1()
            .id("edit-rows")
            .overflow_y_scroll();
        if rows.is_empty() {
            list = list.child(div().py_2().child("Add a row to enter a key and value."))
        }
        for (i, p) in rows.iter().enumerate() {
            list = list.child(
                row()
                    .flex_shrink_0()
                    .child(
                        btn(
                            ("enabled", i),
                            if p.enabled { "On" } else { "Off" },
                            "Include in request",
                        )
                        .selected(p.enabled)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if let Some(p) = v.tab(id).and_then(|t| t.rows().get_mut(i)) {
                                p.enabled = !p.enabled;
                                v.changed(id, cx)
                            }
                        })),
                    )
                    .child(
                        btn(
                            ("remove", i),
                            tr("Remove"),
                            if t.section == Section::Headers {
                                "Remove header"
                            } else {
                                "Remove row"
                            },
                        )
                        .on_click(cx.listener(move |v, _, w, cx| {
                            if let Some(t) = v.tab(id)
                                && i < t.rows().len()
                            {
                                t.rows().remove(i);
                                w.focus(&v.root, cx);
                                v.changed(id, cx)
                            }
                        })),
                    )
                    .child(input(&p.key, "Key"))
                    .when(files, |el| {
                        el.child(
                            btn(
                                ("file", i),
                                if p.file { "File" } else { "Text" },
                                "Toggle text or file path",
                            )
                            .on_click(cx.listener(
                                move |v, _, _, cx| {
                                    if let Some(p) = v.tab(id).and_then(|t| t.rows().get_mut(i)) {
                                        p.file = !p.file;
                                        v.changed(id, cx)
                                    }
                                },
                            )),
                        )
                    })
                    .child(input(&p.value, if p.file { "File path" } else { "Value" })),
            );
        }
        column().flex_1().gap_2().child(toolbar).child(list)
    }
    fn auth_view(&self, t: &Tab, cx: &Cx) -> gpui::Div {
        let id = t.id;
        let mut bar = row().flex_wrap();
        for (name, kind) in [
            ("None", AuthMode::None),
            ("Bearer", AuthMode::Bearer),
            ("Basic", AuthMode::Basic),
            ("API key · Header", AuthMode::Header),
            ("API key · Query", AuthMode::Query),
        ] {
            bar = bar.child(
                btn(name, name, name)
                    .selected(t.auth == kind)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(t) = v.tab(id) {
                            t.auth = kind;
                            v.changed(id, cx)
                        }
                    })),
            )
        }
        let view = column().flex_1().gap_2().child(bar);
        let line = |label: &'static str, f: &Field| {
            row()
                .child(div().w(px(90.)).child(label))
                .child(input(f, label))
        };
        match t.auth {
            AuthMode::None => view.child("No authentication configured."),
            AuthMode::Basic => view
                .child(line("Username", &t.user))
                .child(line("Password", &t.password)),
            AuthMode::Bearer => view.child(line("Token", &t.token)),
            AuthMode::Header | AuthMode::Query => view
                .child(line("Key", &t.api_key))
                .child(line("Value", &t.api_value)),
        }
    }
    fn body_view(&self, t: &Tab, cx: &Cx) -> gpui::Div {
        let id = t.id;
        let mut bar = row().flex_wrap().flex_shrink_0();
        for (name, kind) in [
            ("None", Format::None),
            ("JSON", Format::Json),
            ("Raw", Format::Raw),
            ("Form", Format::Form),
            ("Multipart", Format::Multipart),
            ("Binary", Format::Binary),
        ] {
            bar = bar.child(
                btn(name, name, name)
                    .selected(t.format == kind)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(t) = v.tab(id) {
                            t.format = kind;
                            t.body.update(cx, |x, cx| {
                                x.set_highlighter(
                                    if kind == Format::Json { "json" } else { "text" },
                                    cx,
                                )
                            });
                            v.changed(id, cx)
                        }
                    })),
            )
        }
        if t.format == Format::Json {
            bar = bar.child(command(Action::FormatBody, "Format", cx))
        }
        let view = column().flex_1().gap_2().child(bar);
        match t.format {
            Format::None => view.child("Choose a body type to send data."),
            Format::Raw | Format::Json => view.child(
                column().flex_1().child(
                    Editor::new(&t.body)
                        .aria_label("Request body")
                        .h(relative(1.)),
                ),
            ),
            Format::Form => view.child(self.pairs(t, &t.form, false, cx)),
            Format::Multipart => view.child(self.pairs(t, &t.multipart, true, cx)),
            Format::Binary => view.child(row().child(input(&t.path, "File path")).child(
                btn("browse", "Browse", "Choose a file").on_click(cx.listener(
                    move |_, _, w, cx| {
                        let path = cx.prompt_for_paths(gpui::PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: None,
                        });
                        cx.spawn_in(w, async move |this, cx| {
                            if let Ok(Ok(Some(paths))) = path.await
                                && let Some(file) = paths.first()
                            {
                                let _ = this.update_in(cx, |v, w, cx| {
                                    if let Some(t) = v.tab(id) {
                                        t.path.update(cx, |x, cx| {
                                            x.set_value(file.to_string_lossy().to_string(), w, cx)
                                        });
                                        v.changed(id, cx)
                                    }
                                });
                            }
                        })
                        .detach()
                    },
                )),
            )),
        }
    }
    pub(super) fn request_view(&self, t: &Tab, cx: &Cx) -> gpui::Div {
        let theme = Theme::default();
        let sending = t.running.is_some();
        let mut bar = row().flex_wrap().flex_shrink_0();
        for (section, label, n) in [
            (Section::Params, "Params", t.params.len()),
            (Section::Headers, "Headers", t.headers.len()),
            (Section::Body, "Body", 0),
            (Section::Auth, "Auth", 0),
        ] {
            if t.method.is_stream() && section == Section::Body {
                continue;
            }
            let label = tr(label);
            let title = if n == 0 {
                label.to_owned()
            } else {
                format!("{label}  {n}")
            };
            let id = t.id;
            bar = bar.child(
                btn(label, title, label)
                    .selected(t.section == section)
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(t) = v.tab(id) {
                            t.section = section;
                            cx.notify()
                        }
                    })),
            )
        }
        let content = match t.section {
            Section::Params => self.pairs(t, &t.params, false, cx),
            Section::Headers => self.pairs(t, &t.headers, false, cx),
            Section::Body => self.body_view(t, cx),
            Section::Auth => self.auth_view(t, cx),
        };
        column()
            .flex_1()
            .h_full()
            .bg(theme.bg_panel)
            .p_3()
            .gap_2()
            .overflow_hidden()
            .child(
                row()
                    .flex_shrink_0()
                    .child(input(&t.name, "Request name"))
                    .when_some(self.repeat.filter(|r| r.0 == t.id), |s, r| {
                        s.child(
                            command(Action::Repeat, format!("{} · {:?}", tr("Stop"), r.2), cx)
                                .danger(),
                        )
                    })
                    .when(t.dirty, |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(theme.warning)
                                .child(tr("Unsaved")),
                        )
                    })
                    .child(command(Action::Save, "Save", cx).secondary())
                    .child(
                        btn("req-more", "···", "Request actions").on_click(cx.listener(
                            |v, _, w, cx| {
                                if let Some(id) = v.active {
                                    v.show(Menu::Request(id), w, cx)
                                }
                            },
                        )),
                    ),
            )
            .child(
                row()
                    .flex_shrink_0()
                    .child(
                        btn(
                            "method",
                            format!("{}  ▾", method(&t.method)),
                            "HTTP method, WebSocket or SSE",
                        )
                        .secondary()
                        .on_click(cx.listener(|v, _, w, cx| v.show(Menu::Method, w, cx))),
                    )
                    .child(input(&t.url, "Request URL"))
                    .child(command(Action::PreviewUrl, "↗", cx))
                    .child(if sending {
                        command(
                            Action::Cancel,
                            if t.method.is_stream() {
                                "Disconnect"
                            } else {
                                "Cancel"
                            },
                            cx,
                        )
                        .danger()
                    } else if t.method.is_stream() {
                        command(Action::Send, "Connect", cx).primary()
                    } else {
                        command(Action::Send, "Send  ↵", cx).primary()
                    }),
            )
            .when_some(self.completions(t, cx), |s, choices| {
                let id = t.id;
                let mut strip = row().flex_shrink_0().id("complete-url").overflow_x_scroll();
                for (i, key) in choices.into_iter().enumerate() {
                    strip = strip.child(
                        btn(("completion", i), key.clone(), "Insert URL variable").on_click(
                            cx.listener(move |v, _, w, cx| {
                                if let Some(t) = v.tab(id) {
                                    let old = read(&t.url, cx);
                                    if let Some((head, _)) = old.rsplit_once("{{") {
                                        let next = format!("{head}{{{{{key}}}}}");
                                        t.url.update(cx, |x, cx| {
                                            x.set_value(next, w, cx);
                                            x.focus(w, cx)
                                        });
                                        v.changed(id, cx)
                                    }
                                }
                            }),
                        ),
                    )
                }
                s.child(strip)
            })
            .child(bar)
            .child(content)
    }
    fn completions(&self, t: &Tab, cx: &Cx) -> Option<Vec<String>> {
        let text = read(&t.url, cx);
        let (_, tail) = text.rsplit_once("{{")?;
        if tail.contains(['}', '/', '?', '&', ' ']) {
            return None;
        }
        let mut keys: Vec<_> = ["$uuid", "$timestamp", "$random"]
            .into_iter()
            .map(str::to_owned)
            .chain(self.environment().into_iter().flat_map(|env| {
                env.variables
                    .iter()
                    .filter(|(_, v)| v.enabled)
                    .map(|(k, _)| k.clone())
            }))
            .filter(|key| key.starts_with(tail))
            .collect();
        keys.sort();
        keys.truncate(8);
        (!keys.is_empty()).then_some(keys)
    }
    pub(super) fn response_view(&self, t: &Tab, cx: &Cx) -> gpui::Div {
        if t.method.is_stream() {
            return self.stream_view(t, cx);
        }
        let theme = Theme::default();
        let view = column()
            .size_full()
            .overflow_hidden()
            .bg(theme.bg_sidebar)
            .p_3()
            .gap_2();
        let Some(r) = &t.response else {
            let (title, hint, color) = if t.running.is_some() {
                (
                    "Sending request",
                    "You can keep working in another tab.",
                    theme.accent,
                )
            } else if let Some(e) = t.error.as_deref() {
                ("Request stopped", e, theme.danger)
            } else {
                (
                    "Response",
                    "Send a request to see its response.",
                    theme.text_primary,
                )
            };
            return view
                .justify_center()
                .items_center()
                .child(div().text_color(color).child(tr(title)))
                .child(div().text_sm().child(tr(hint).to_owned()));
        };
        let res = &r.result;
        let id = t.id;
        let color = match res.status {
            200..=299 => theme.success,
            400..=599 => theme.danger,
            _ => theme.warning,
        };
        let size = if res.body_size < 1024 {
            format!("{} B", res.body_size)
        } else {
            format!("{:.1} KiB", res.body_size as f64 / 1024.)
        };
        let mut bar = row()
            .id("response-pages")
            .flex_shrink_0()
            .overflow_x_scroll();
        for (i, label) in [
            (0, "Pretty"),
            (responses::TREE, "Tree"),
            (1, "Raw"),
            (2, "Headers"),
            (responses::DIFF, "Diff"),
            (responses::TIMELINE, "Timeline"),
            (responses::IMAGE, "Image"),
            (responses::QUERY, "Matches"),
            (responses::INSPECT, "JWT"),
            (responses::TEXT, "Text"),
        ] {
            if !r.supports(i) {
                continue;
            }
            bar = bar.child(
                btn(
                    ("page", i),
                    tr(label),
                    if i == responses::DIFF {
                        "Compare with previous response"
                    } else {
                        label
                    },
                )
                .selected(r.page == i)
                .on_click(cx.listener(move |v, _, w, cx| v.response_page(id, i, w, cx))),
            )
        }
        if media::extension(&res.body).is_some() && !r.historical {
            bar = bar.child(command(Action::PreviewMedia, "Open…", cx));
        }
        let xml = res.body.iter().copied().find(|c| !c.is_ascii_whitespace()) == Some(b'<');
        bar = bar
            .child(command(Action::Compare, "Compare", cx))
            .when(xml, |s| s.child(command(Action::XPath, "XPath", cx)))
            .when(r.supports(responses::TREE), |s| {
                s.child(command(Action::Query, "JSONPath", cx))
            })
            .child(command(Action::FullResponse, "⤢", cx));
        view.child(
            row()
                .flex_wrap()
                .flex_shrink_0()
                .gap_2()
                .text_xs()
                .child(
                    div()
                        .text_sm()
                        .text_color(color)
                        .child(format!("HTTP {}", res.status)),
                )
                .child(format!("{} ms", res.elapsed.as_millis()))
                .child(size)
                .child(div().flex_1().truncate().child(r.environment.clone()))
                .when(
                    !matches!(r.page, responses::IMAGE | responses::TIMELINE),
                    |s| s.child(command(Action::Copy, "Copy", cx)),
                )
                .when(!r.historical, |s| {
                    s.child(command(Action::Download, "Save", cx))
                }),
        )
        .when(t.running.is_some(), |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(theme.accent_hover)
                    .child("Sending… · showing previous response"),
            )
        })
        .when_some(t.error.clone(), |el, e| {
            el.child(
                div()
                    .truncate()
                    .text_xs()
                    .text_color(theme.danger)
                    .child(format!("{e} · showing previous response")),
            )
        })
        .child(bar)
        .when(res.full_body.is_some(), |el| {
            el.child(
                div()
                    .text_xs()
                    .text_color(theme.warning)
                    .child("512 KiB preview · Save downloads the full file"),
            )
        })
        .child(r.content(id, cx))
        .child(div().truncate().text_xs().child(format!(
            "Headers {} ms   ·   Body {} ms   ·   {}",
            res.headers_elapsed.as_millis(),
            res.elapsed.saturating_sub(res.headers_elapsed).as_millis(),
            if r.page == responses::TREE {
                "Click a branch to expand"
            } else {
                "Ctrl+F to find"
            }
        )))
    }
}
