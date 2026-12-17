use super::*;
use gpui::AppContext as _;
use gpui_kit_assets::IconName as Icon;

const MIN_EDITOR: f32 = 420.;
const SPLIT_WIDTH: f32 = 760.;

pub(super) struct Panes {
    pub sidebar: bool,
    pub tools: f32,
    editor: f32,
}

impl Panes {
    fn fit(width: f32, left: f32, tools: Option<bool>, zoom: i8) -> Self {
        let left = if width >= left + MIN_EDITOR { left } else { 0. };
        let panel = (250. + 12. * f32::from(zoom.max(0))).min((width - MIN_EDITOR).max(0.));
        let tools = if tools.unwrap_or(width - left - panel >= SPLIT_WIDTH) {
            panel
        } else {
            0.
        };
        let sidebar = left > 0. && width - left - tools >= MIN_EDITOR;
        let editor = width - tools - if sidebar { left } else { 0. };
        Self {
            sidebar,
            tools,
            editor,
        }
    }
}

pub(super) fn row() -> gpui::Div {
    div().flex().flex_row().items_center().gap_1().min_w_0()
}
pub(super) fn column() -> gpui::Div {
    div().flex().flex_col().min_h_0().min_w_0()
}
pub(super) fn btn(
    id: impl Into<gpui::ElementId>,
    label: impl Into<SharedString>,
    tip: &str,
) -> Button {
    let label = label.into();
    let tip = tr(tip);
    let icon = match label.as_ref() {
        "×" => Some(Icon::Close),
        "+" => Some(Icon::Plus),
        "···" => Some(Icon::Ellipsis),
        "★" => Some(Icon::Star),
        "☰" => Some(Icon::PanelLeft),
        "↗" => Some(Icon::ExternalLink),
        "⤢" => Some(Icon::Maximize),
        _ => None,
    };
    let button = Button::new(id)
        .ghost()
        .small()
        .accessibility_label(tip.to_owned())
        .tooltip(tip.to_owned());
    if let Some(icon) = icon {
        button.icon(icon)
    } else {
        button.label(label)
    }
}
fn toggle(id: String, icon: Icon, tip: &'static str, active: bool) -> Button {
    Button::new(SharedString::from(id))
        .ghost()
        .small()
        .icon(icon)
        .toggled(active)
        .tooltip(tr(tip))
        .accessibility_label(tr(tip))
        .when(active, |s| s.text_color(Theme::default().accent_hover))
}
pub(super) fn command(a: Action, label: impl Into<SharedString>, cx: &Cx) -> Button {
    let label = label.into();
    let label = if a == Action::Environment {
        label
    } else {
        SharedString::from(tr(label.as_ref()).to_owned())
    };
    btn(SharedString::from(format!("cmd-{a:?}")), label, a.title())
        .on_click(cx.listener(move |v, _, w, cx| v.run(a, w, cx)))
}
pub(super) fn icon_command(a: Action, icon: Icon, cx: &Cx) -> Button {
    let title = tr(a.title());
    Button::new(SharedString::from(format!("cmd-{a:?}")))
        .ghost()
        .small()
        .icon(icon)
        .tooltip(title)
        .accessibility_label(title)
        .on_click(cx.listener(move |v, _, w, cx| v.run(a, w, cx)))
}
pub(super) fn input(f: &Field, name: &'static str) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .child(Input::new(f).small().aria_label(name))
}
pub(super) fn method_color(m: &SomniaMethod) -> Hsla {
    let t = Theme::default();
    match m {
        SomniaMethod::Get => t.method_get,
        SomniaMethod::Post => t.method_post,
        SomniaMethod::Put => t.method_put,
        SomniaMethod::Patch => t.method_patch,
        SomniaMethod::Delete => t.method_delete,
        _ => t.method_other,
    }
}
#[derive(Clone)]
struct DragRequest {
    id: Uuid,
    source: Uuid,
    label: String,
}
#[derive(Clone)]
struct DragFolder(Uuid, String);
impl Render for DragFolder {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::default();
        div()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(t.bg_selected)
            .text_color(t.text_primary)
            .child(format!("▸  {}", self.1))
    }
}
impl Render for DragRequest {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::default();
        div()
            .px_3()
            .py_2()
            .rounded_md()
            .bg(t.bg_selected)
            .text_color(t.text_primary)
            .text_sm()
            .child(self.label.clone())
    }
}
#[derive(Clone)]
struct DragTab(Uuid, String);
impl Render for DragTab {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = Theme::default();
        div()
            .px_2()
            .py_1()
            .bg(t.bg_selected)
            .rounded_md()
            .text_color(t.text_primary)
            .child(self.1.clone())
    }
}
impl InsomniaAppView {
    pub(super) fn panes(&self, w: &Window) -> Panes {
        let focused = self.zen || self.full_response;
        let left = if self.sidebar && !focused {
            self.left + 4.
        } else {
            0.
        };
        let tools = if focused || self.active.is_none() {
            Some(false)
        } else {
            self.desktop.tools
        };
        Panes::fit(
            w.viewport_size().width.into(),
            left,
            tools,
            self.desktop.zoom,
        )
    }

    fn visible_count(&self, nodes: &[Collection]) -> usize {
        nodes
            .iter()
            .map(|folder| {
                if self.expanded.contains(&folder.id) {
                    1 + folder.requests.len() + self.visible_count(&folder.collections)
                } else {
                    1
                }
            })
            .sum()
    }
    fn visible_rows(
        &self,
        nodes: &[Collection],
        depth: usize,
        range: &std::ops::Range<usize>,
        offset: &mut usize,
        rows: &mut Vec<gpui::AnyElement>,
        cx: &Cx,
    ) {
        let theme = Theme::default();
        for folder in nodes {
            if *offset >= range.end {
                return;
            }
            let id = folder.id;
            let open = self.expanded.contains(&id);
            let pad = px(6. + (depth.min(5) as f32) * 12.);
            if range.contains(&*offset) {
                rows.push(
                    row()
                        .id(SharedString::from(format!("folder-{id}")))
                        .w_full()
                        .pl(pad)
                        .rounded_md()
                        .h(px(if self.desktop.compact { 25. } else { 32. }))
                        .cursor_pointer()
                        .hover(move |s| s.bg(theme.bg_hover))
                        .drag_over::<DragFolder>(move |s, d, _, _| {
                            if d.0 != id {
                                s.bg(theme.bg_selected)
                                    .border_b_2()
                                    .border_color(theme.accent)
                            } else {
                                s
                            }
                        })
                        .on_drop(cx.listener(move |v, d: &DragFolder, w, cx| {
                            v.move_folder(d.0, Some(id), w, cx)
                        }))
                        .drag_over::<DragRequest>(move |s, _, _, _| {
                            s.bg(theme.bg_selected)
                                .border_1()
                                .border_color(theme.accent)
                        })
                        .on_drop(cx.listener(move |v, drag: &DragRequest, w, cx| {
                            v.move_to(drag.id, drag.source, id, None, w, cx)
                        }))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |v, _, w, cx| v.show(Menu::Folder(id), w, cx)),
                        )
                        .child(
                            row()
                                .id(SharedString::from(format!("fold-{id}")))
                                .on_drag(
                                    DragFolder(id, folder.name.chars().take(42).collect()),
                                    |d, _, _, cx| cx.new(|_| d.clone()),
                                )
                                .h_full()
                                .flex_1()
                                .on_click(cx.listener(move |v, _, _, cx| {
                                    if !v.expanded.remove(&id) {
                                        v.expanded.insert(id);
                                    }
                                    cx.notify()
                                }))
                                .child(if open {
                                    Icon::ChevronDown
                                } else {
                                    Icon::ChevronRight
                                })
                                .child(if open { Icon::FolderOpen } else { Icon::Folder })
                                .child(div().truncate().child(folder.name.clone())),
                        )
                        .child(
                            btn(
                                SharedString::from(format!("new-{id}")),
                                "+",
                                "New request in this folder",
                            )
                            .on_click(cx.listener(
                                move |v, _, w, cx| v.draft(transfer::blank(), Some(id), w, cx),
                            )),
                        )
                        .child(
                            btn(
                                SharedString::from(format!("options-{id}")),
                                "···",
                                "Folder actions",
                            )
                            .on_click(
                                cx.listener(move |v, _, w, cx| v.show(Menu::Folder(id), w, cx)),
                            ),
                        )
                        .into_any_element(),
                );
            }
            *offset += 1;
            if !open {
                continue;
            }
            let skip = range.start.saturating_sub(*offset);
            let end = range.end.saturating_sub(*offset);
            for r in folder.requests.iter().take(end).skip(skip) {
                let target = folder.id;
                let id = r.id;
                let active = self.active == Some(id);
                let favorite = self.desktop.favorites.contains(&id);
                let label = method(&r.method);
                let drag = DragRequest {
                    id,
                    source: target,
                    label: format!("{label}  {}", r.name),
                };
                rows.push(
                    row()
                        .id(SharedString::from(format!("request-{id}")))
                        .w_full()
                        .group("request-row")
                        .pl(pad + px(8.))
                        .h(px(if self.desktop.compact { 25. } else { 32. }))
                        .rounded_md()
                        .when(active, |s| s.bg(theme.bg_selected))
                        .drag_over::<DragRequest>(move |s, d, _, _| {
                            if d.id != id {
                                s.border_t_2().border_color(theme.accent).pt_2()
                            } else {
                                s
                            }
                        })
                        .on_drop(cx.listener(move |v, d: &DragRequest, w, cx| {
                            v.move_to(d.id, d.source, target, Some(id), w, cx)
                        }))
                        .hover(move |s| s.bg(theme.bg_hover))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |v, _, w, cx| v.show(Menu::Request(id), w, cx)),
                        )
                        .child(
                            row()
                                .flex_1()
                                .h_full()
                                .cursor_pointer()
                                .id(SharedString::from(format!("open-{id}")))
                                .on_click(cx.listener(move |v, _, w, cx| v.select(id, w, cx)))
                                .on_drag(drag, |drag, _, _, cx| cx.new(|_| drag.clone()))
                                .child(
                                    div()
                                        .w(px(52.))
                                        .text_xs()
                                        .text_color(method_color(&r.method))
                                        .child(label),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .truncate()
                                        .text_color(theme.text_primary)
                                        .child(r.name.clone()),
                                ),
                        )
                        .child(
                            div()
                                .when(!active && !favorite, |s| {
                                    s.invisible().group_hover("request-row", |s| s.visible())
                                })
                                .child(
                                    toggle(
                                        format!("favorite-{id}"),
                                        if favorite { Icon::StarFill } else { Icon::Star },
                                        if favorite {
                                            "Remove from favorites"
                                        } else {
                                            "Add to favorites"
                                        },
                                        favorite,
                                    )
                                    .on_click(
                                        cx.listener(move |v, _, _, cx| v.toggle_favorite(id, cx)),
                                    ),
                                ),
                        )
                        .into_any_element(),
                );
            }
            *offset += folder.requests.len();
            self.visible_rows(&folder.collections, depth + 1, range, offset, rows, cx);
        }
    }
    fn sidebar_view(&self, cx: &Cx) -> impl IntoElement {
        let theme = Theme::default();
        column()
            .id("sidebar")
            .w(px(self.left))
            .flex_shrink_0()
            .h_full()
            .bg(theme.bg_sidebar)
            .p_2()
            .gap_2()
            .child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .text_color(theme.text_primary)
                            .child(self.ws().name.clone()),
                    )
                    .child(command(Action::Workspace, "Switch", cx)),
            )
            .child(
                row()
                    .child(command(Action::Find, "Find", cx))
                    .child(command(Action::History, "History", cx))
                    .child(command(Action::Favorites, "★", cx)),
            )
            .child(
                row()
                    .id("collection-root")
                    .drag_over::<DragFolder>(move |s, _, _, _| {
                        s.bg(theme.bg_selected)
                            .border_b_2()
                            .border_color(theme.accent)
                    })
                    .on_drop(
                        cx.listener(|v, d: &DragFolder, w, cx| v.move_folder(d.0, None, w, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .pl_1()
                            .child(if self.desktop.russian {
                                "КОЛЛЕКЦИИ"
                            } else {
                                "COLLECTIONS"
                            }),
                    )
                    .child(command(Action::Folder, "+ Folder", cx)),
            )
            .child(
                column()
                    .flex_1()
                    .overflow_hidden()
                    .when(self.ws().collections.is_empty(), |el| {
                        el.child(
                            div()
                                .px_2()
                                .py_3()
                                .child("Save a request to start a collection."),
                        )
                    })
                    .when(!self.ws().collections.is_empty(), |el| {
                        el.child(
                            gpui::uniform_list(
                                ("collection-tree", self.ws().id.as_u128() as usize),
                                self.visible_count(&self.ws().collections),
                                cx.processor(|v, range: std::ops::Range<usize>, _, cx| {
                                    let mut rows = Vec::with_capacity(range.len());
                                    let mut offset = 0;
                                    v.visible_rows(
                                        &v.ws().collections,
                                        0,
                                        &range,
                                        &mut offset,
                                        &mut rows,
                                        cx,
                                    );
                                    rows
                                }),
                            )
                            .size_full(),
                        )
                    }),
            )
            .when(!self.tabs.is_empty(), |el| {
                el.child(
                    row()
                        .flex_wrap()
                        .child(command(Action::Import, "Paste cURL", cx))
                        .child(command(Action::Migrate, "Import file", cx)),
                )
            })
    }
    fn tabs_view(&self, panes: &Panes, cx: &Cx) -> impl IntoElement {
        let theme = Theme::default();
        let tools = panes.tools > 0.;
        let mut list = row()
            .id("tabs")
            .flex_1()
            .overflow_x_scroll()
            .track_scroll(&self.tab_scroll);
        for tab in &self.tabs {
            let id = tab.id;
            let active = self.active == Some(id);
            let name = read(&tab.name, cx);
            let label = if name.is_empty() { "Untitled" } else { &name };
            let indicator = if tab.live.as_ref().is_some_and(|s| s.connected) {
                "↔ "
            } else if tab.running.is_some() {
                "… "
            } else if tab.dirty {
                "● "
            } else {
                ""
            };
            let pinned = self.desktop.pinned.contains(&id);
            list = list.child(
                row()
                    .id(SharedString::from(format!("tab-box-{id}")))
                    .on_drag(
                        DragTab(
                            id,
                            format!(
                                "{}  {}",
                                method(&tab.method),
                                label.chars().take(24).collect::<String>()
                            ),
                        ),
                        |d, _, _, cx| cx.new(|_| d.clone()),
                    )
                    .drag_over::<DragTab>(move |s, d, _, _| {
                        if d.0 == id {
                            s
                        } else {
                            s.border_l_2().border_color(theme.accent).pl_3()
                        }
                    })
                    .on_drop(cx.listener(move |v, d: &DragTab, w, cx| {
                        if d.0 == id {
                            return;
                        }
                        if let Some(from) = v.tabs.iter().position(|t| t.id == d.0) {
                            let tab = v.tabs.remove(from);
                            let to = v
                                .tabs
                                .iter()
                                .position(|t| t.id == id)
                                .unwrap_or(v.tabs.len());
                            v.tabs.insert(to, tab);
                            v.tabs.sort_by_key(|t| !v.desktop.pinned.contains(&t.id));
                            v.select(d.0, w, cx)
                        }
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |v, _, w, cx| v.show(Menu::Request(id), w, cx)),
                    )
                    .flex_shrink_0()
                    .rounded_md()
                    .when(active, |s| {
                        s.bg(theme.bg_panel).border_t_2().border_color(theme.accent)
                    })
                    .when(pinned && !active, |s| s.child(Icon::Pin))
                    .child(
                        Button::new(SharedString::from(format!("tab-{id}")))
                            .ghost()
                            .small()
                            .tooltip(label.to_owned())
                            .accessibility_label(format!("{} {label}", method(&tab.method)))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(method_color(&tab.method))
                                    .child(format!("{indicator}{}", method(&tab.method))),
                            )
                            .child(
                                div()
                                    .pl_1()
                                    .max_w(px(180.))
                                    .truncate()
                                    .child(label.to_owned()),
                            )
                            .on_click(cx.listener(move |v, _, w, cx| v.select(id, w, cx))),
                    )
                    .when(active, |s| {
                        s.child(
                            toggle(
                                format!("pin-{id}"),
                                Icon::Pin,
                                if pinned { "Unpin tab" } else { "Pin tab" },
                                pinned,
                            )
                            .selected(pinned)
                            .on_click(cx.listener(|v, _, w, cx| v.run(Action::Pin, w, cx))),
                        )
                    })
                    .child(
                        btn(SharedString::from(format!("close-{id}")), "×", "Close tab")
                            .on_click(cx.listener(move |v, _, w, cx| v.close(id, w, cx))),
                    ),
            );
        }
        if self.tabs.len() > 1 {
            list = list.child(
                div()
                    .id("tab-end")
                    .w(px(18.))
                    .h_full()
                    .flex_shrink_0()
                    .drag_over::<DragTab>(move |s, _, _, _| {
                        s.border_l_2().border_color(theme.accent)
                    })
                    .on_drop(cx.listener(|v, d: &DragTab, w, cx| {
                        if let Some(i) = v.tabs.iter().position(|t| t.id == d.0) {
                            let t = v.tabs.remove(i);
                            v.tabs.push(t);
                            v.tabs.sort_by_key(|t| !v.desktop.pinned.contains(&t.id));
                            v.select(d.0, w, cx)
                        }
                    })),
            );
        }
        row()
            .h(px(39.))
            .px_2()
            .flex_shrink_0()
            .bg(theme.bg_sidebar)
            .border_b_1()
            .border_color(theme.border)
            .child(list)
            .when(!self.tabs.is_empty(), |el| {
                el.child(command(Action::New, "+", cx))
            })
            .when(
                self.active.is_some() && panes.editor >= SPLIT_WIDTH && !self.full_response,
                |s| {
                    s.child(
                        icon_command(Action::Layout, Icon::PanelBottom, cx).selected(self.stack),
                    )
                },
            )
            .when(
                self.active.is_some() && !self.zen && !self.full_response,
                |s| {
                    s.child(
                        command(Action::Tools, "Tools", cx)
                            .icon(Icon::PanelRight)
                            .selected(tools)
                            .toggled(tools)
                            .when(tools, |s| {
                                s.bg(theme.bg_selected).text_color(theme.accent_hover)
                            }),
                    )
                },
            )
    }
    fn divider(&self, left: bool, cx: &Cx) -> impl IntoElement {
        let t = Theme::default();
        div()
            .id(if left { "left-split" } else { "right-split" })
            .w(px(4.))
            .h_full()
            .flex_shrink_0()
            .bg(t.border)
            .cursor_col_resize()
            .hover(move |el| el.bg(t.accent))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |v, _, _, cx| {
                    v.resize = Some(left);
                    cx.notify()
                }),
            )
    }
    fn resize(&mut self, e: &MouseMoveEvent, w: &mut Window, cx: &mut Cx) {
        let Some(left) = self.resize else { return };
        if e.pressed_button != Some(MouseButton::Left) {
            self.resize = None;
            return;
        }
        let x: f32 = e.position.x.into();
        let width = f32::from(w.viewport_size().width) - self.panes(w).tools;
        if left {
            self.left = x.clamp(218., (width - MIN_EDITOR - 4.).clamp(218., 420.))
        } else {
            self.right = (width - x).clamp(310., 850.)
        }
        cx.notify()
    }
    fn welcome(&self, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        column()
            .flex_1()
            .items_center()
            .justify_center()
            .gap_3()
            .child(
                div()
                    .text_xl()
                    .text_color(t.text_primary)
                    .child("Make your first request"),
            )
            .child("Start with a URL or paste a cURL command from your clipboard.")
            .child(
                row()
                    .gap_2()
                    .child(command(Action::New, "New request", cx).primary())
                    .child(command(Action::Import, "Paste cURL", cx).secondary()),
            )
            .child(command(Action::Find, "Open a saved request", cx))
            .child(command(
                Action::Migrate,
                "Import Postman or Insomnia JSON…",
                cx,
            ))
    }
}
impl Render for InsomniaAppView {
    fn render(&mut self, w: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let t = Theme::default();
        let width: f32 = w.viewport_size().width.into();
        let layout = self.panes(w);
        let stack = self.stack || layout.editor < SPLIT_WIDTH;
        let short = stack && !self.full_response && w.viewport_size().height < px(640.);
        let mut center = column()
            .flex_1()
            .h_full()
            .child(self.tabs_view(&layout, cx));
        if let Some(tab) = self.current() {
            let response = self.response_view(tab, short, cx);
            let panes = if self.full_response {
                column().flex_1().child(response)
            } else if stack {
                column()
                    .flex_1()
                    .child(self.request_view(tab, cx).when(short, |s| s.py_1().gap_1()))
                    .child(
                        column()
                            .h(relative(if short { 0.5 } else { 0.42 }))
                            .border_t_1()
                            .border_color(t.border)
                            .child(response),
                    )
            } else {
                row()
                    .gap_0()
                    .flex_1()
                    .min_h_0()
                    .child(self.request_view(tab, cx))
                    .child(self.divider(false, cx))
                    .child(
                        column()
                            .w(px(self.right.min(layout.editor - 400.)))
                            .flex_shrink_0()
                            .h_full()
                            .child(response),
                    )
            };
            center = center.child(
                row()
                    .gap_0()
                    .flex_1()
                    .min_h_0()
                    .child(
                        column()
                            .flex_1()
                            .h_full()
                            .when(!self.full_response, |s| {
                                s.child(
                                    self.request_header(tab, cx)
                                        .when(short, |s| s.py_1().gap_1()),
                                )
                            })
                            .child(panes),
                    )
                    .when(layout.tools > 0., |s| {
                        s.child(self.inspector(tab, layout.tools, cx))
                    }),
            );
        } else {
            center = center.child(self.welcome(cx))
        }
        let mut root = column()
            .relative()
            .track_focus(&self.root)
            .size_full()
            .bg(t.bg_app)
            .text_sm()
            .text_color(t.text_secondary)
            .capture_key_up(cx.listener(|v, _, _, _| v.held = None))
            .on_scroll(cx.listener(|v, e: &gpui::ScrollEvent, w, cx| {
                if e.modifiers.control {
                    let dy: f32 = e.delta.pixel_delta(px(16.)).y.into();
                    v.desktop.zoom = (v.desktop.zoom + dy.signum() as i8).clamp(-4, 5);
                    w.set_rem_size(px(16. + 0.8 * v.desktop.zoom as f32));
                    v.revision += 1;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(Self::resize))
            .on_mouse_up(MouseButton::Left, cx.listener(|v, _, _, _| v.resize = None))
            .child(
                row()
                    .flex_shrink_0()
                    .px_2()
                    .h(px(42.))
                    .border_b_1()
                    .border_color(t.border)
                    .child(command(Action::Sidebar, "☰", cx))
                    .child(div().text_color(t.text_primary).child("Rustsomnia"))
                    .child(command(
                        Action::Palette,
                        if width < 820. {
                            "Commands"
                        } else {
                            "Commands  ▾"
                        },
                        cx,
                    ))
                    .child(div().flex_1())
                    .child(
                        command(
                            Action::Environment,
                            format!(
                                "{}{}  ▾",
                                if self.is_production() { "⚠ " } else { "" },
                                self.environment()
                                    .map(|e| e
                                        .name
                                        .chars()
                                        .take(if width < 820. { 14 } else { 22 })
                                        .collect::<String>())
                                    .unwrap_or_else(|| tr("No environment").into())
                            ),
                            cx,
                        )
                        .secondary(),
                    )
                    .child(command(Action::Timeout, format!("{} s", self.timeout), cx)),
            );
        if let Some(version) = &self.update {
            root = root.child(self.update_banner(version, cx));
        }
        if let Some(local_mock) = &self.local_mock {
            root = root.child(local_mock.banner(cx));
        }
        root = root.child(
            row()
                .gap_0()
                .flex_1()
                .min_h_0()
                .when(layout.sidebar, |el| {
                    el.child(self.sidebar_view(cx))
                        .child(self.divider(true, cx))
                })
                .child(center),
        );
        let (msg, error) = self.message.clone().unwrap_or_else(|| {
            let state = if self.writing {
                "Saving…"
            } else if self.login_pending.is_some() {
                "Waiting for sign-in in your browser…"
            } else {
                "Ready"
            };
            (state.into(), false)
        });
        root = root.child(
            row()
                .px_2()
                .flex_shrink_0()
                .h(px(32.))
                .border_t_1()
                .border_color(t.border)
                .text_xs()
                .child(
                    div()
                        .flex_1()
                        .truncate()
                        .text_color(if error { t.danger } else { t.text_secondary })
                        .child(tr(&msg).to_owned()),
                )
                .when(self.login_pending.is_some(), |s| {
                    s.child(
                        btn("cancel-login", tr("Cancel sign-in"), "Cancel sign-in")
                            .secondary()
                            .on_click(cx.listener(|v, _, _, cx| v.cancel_login(cx))),
                    )
                })
                .when(self.zen, |s| s.child(command(Action::Zen, "Exit Zen", cx)))
                .when(self.full_response, |s| {
                    s.child(
                        btn("restore-pane", "Restore", "Restore split view").on_click(cx.listener(
                            |v, _, _, cx| {
                                v.full_response = false;
                                cx.notify()
                            },
                        )),
                    )
                })
                .child(
                    command(Action::Runner, self.runner_label(), cx)
                        .selected(self.runner.is_some()),
                )
                .when_some(self.postman.as_ref(), |el, s| {
                    el.child(command(Action::PostmanCloud, tr(s.label()), cx))
                })
                .when_some(
                    self.git_sync.as_ref().and_then(|s| s.label()),
                    |el, label| el.child(command(Action::GitSync, tr(label), cx)),
                )
                .child(command(Action::Settings, "Settings", cx))
                .child(command(Action::Cookies, "Cookies", cx))
                .child(command(
                    Action::Updates,
                    if self.checking {
                        "Checking…"
                    } else {
                        concat!("v", env!("CARGO_PKG_VERSION"))
                    },
                    cx,
                )),
        );
        if self.contract.as_ref().is_some_and(|s| s.visible) {
            root = root.child(self.spec_view(cx))
        } else if let Some(rpc) = &self.grpc {
            root = root.child(rpc.view(w, cx))
        } else if self.browser.is_some() {
            root = root.child(self.browser_view(w, cx))
        } else if let Some(mcp) = &self.mcp {
            root = root.child(mcp.view(w, cx))
        } else if self.runner_visible() {
            root = root.child(self.runner_view(w, cx))
        } else if let Some(s) = self.postman.as_ref().filter(|s| s.visible) {
            root = root.child(s.view(w, cx))
        } else if let Some(sync) = self.git_sync.as_ref().filter(|s| s.visible) {
            root = root.child(sync.view(&self.ws().name, w, cx))
        } else if self.panel.is_some() {
            root = root.child(self.panel_view(w, cx))
        }
        if let Some(single) = &self.single {
            root = root.child(single.view(w, cx))
        }
        root.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_tools_keep_both_panes_visible() {
        let wide = Panes::fit(1360., 254., None, 0);
        assert!(wide.sidebar && wide.editor >= SPLIT_WIDTH);
        assert_eq!(wide.tools, 250.);
        let medium = Panes::fit(1100., 254., None, 0);
        assert!(medium.sidebar && medium.editor >= SPLIT_WIDTH);
        assert_eq!(medium.tools, 0.);
        assert_eq!(Panes::fit(1360., 254., Some(false), 0).tools, 0.);
    }

    #[test]
    fn explicit_tools_leave_space_for_the_editor_at_minimum_size() {
        for zoom in [-4, 0, 5] {
            let narrow = Panes::fit(680., 254., Some(true), zoom);
            assert!(!narrow.sidebar);
            assert!(narrow.tools > 0. && narrow.editor >= MIN_EDITOR);
            assert_eq!(narrow.tools + narrow.editor, 680.);
            assert!(Panes::fit(680., 254., Some(false), zoom).sidebar);
        }
    }
}
