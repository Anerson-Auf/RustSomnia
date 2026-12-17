use super::*;
use gpui_component::Disableable;
use gpui_kit_assets::IconName as Icon;
use layout::{btn, column, row};

type Tool = (Action, Icon, &'static str);

const GROUPS: &[(&str, &[Tool])] = &[
    (
        "REQUEST",
        &[
            (Action::Duplicate, Icon::Copy, "Duplicate"),
            (Action::Move, Icon::FolderInput, "Move to folder"),
            (Action::Rename, Icon::Pencil, "Rename"),
        ],
    ),
    (
        "RUN",
        &[
            (Action::Runner, Icon::FastForward, "Run series"),
            (Action::Repeat, Icon::Repeat, "Repeat on timer"),
        ],
    ),
    (
        "SETTINGS",
        &[
            (Action::OAuth, Icon::KeyRound, "OAuth 2.0"),
            (Action::Transport, Icon::Globe, "Proxy and TLS"),
            (Action::Capture, Icon::Braces, "Save to variable"),
        ],
    ),
    (
        "EXPORT",
        &[
            (Action::Generate, Icon::Code, "Generate code"),
            (Action::Export, Icon::SquareTerminal, "Copy cURL"),
        ],
    ),
];

fn unavailable(
    action: Action,
    method: &SomniaMethod,
    saved: bool,
    environment: bool,
) -> Option<&'static str> {
    use Action::*;
    match action {
        Repeat if !execution::can_poll(method) => {
            Some("Polling is available for GET, HEAD and OPTIONS")
        }
        Runner | OAuth | Transport | Capture | Generate | Export if method.is_stream() => {
            Some("HTTP requests only")
        }
        Move | OAuth | Transport | Capture if !saved => Some("Save the request first"),
        Capture if !environment => Some("Select an environment first"),
        _ => None,
    }
}

impl InsomniaAppView {
    fn tool_button(&self, tab: &Tab, (action, icon, label): Tool, cx: &Cx) -> Button {
        let theme = Theme::default();
        let id = tab.id;
        let has_environment = action == Action::Capture && self.environment().is_some();
        let reason = unavailable(action, &tab.method, tab.saved, has_environment);
        let label = tr(label);
        let key = self.binding(action);
        let color = match action {
            _ if reason.is_some() => theme.text_muted,
            Action::Delete => theme.danger,
            _ => theme.text_primary,
        };
        Button::new(SharedString::from(format!("tool-{action:?}")))
            .ghost()
            .small()
            .w_full()
            .h(px(if self.desktop.compact { 28. } else { 34. }))
            .accessibility_label(label)
            .tooltip(tr(reason.unwrap_or_else(|| action.title())))
            .disabled(reason.is_some())
            .child(
                row()
                    .w_full()
                    .gap_2()
                    .text_color(color)
                    .child(icon)
                    .child(div().flex_1().truncate().child(label))
                    .when(!key.is_empty(), |s| {
                        s.child(
                            div()
                                .text_xs()
                                .text_color(theme.text_secondary)
                                .child(key.to_owned()),
                        )
                    }),
            )
            .on_click(cx.listener(move |v, _, w, cx| {
                if v.active == Some(id) {
                    v.run(action, w, cx);
                }
            }))
    }

    pub(super) fn inspector(&self, tab: &Tab, width: f32, cx: &Cx) -> gpui::Div {
        let theme = Theme::default();
        let mut list = column().id("request-tools").flex_1().overflow_y_scroll();
        for &(heading, tools) in GROUPS {
            list = list.child(
                div()
                    .flex_shrink_0()
                    .px_2()
                    .pt_2()
                    .pb_1()
                    .text_xs()
                    .text_color(theme.text_secondary)
                    .child(tr(heading)),
            );
            for &tool in tools {
                let tool = if tool.0 == Action::Repeat && self.repeat.is_some_and(|r| r.0 == tab.id)
                {
                    (Action::Repeat, Icon::Square, "Stop polling")
                } else {
                    tool
                };
                list = list.child(self.tool_button(tab, tool, cx));
            }
        }
        let footer = if tab.saved {
            (Action::Delete, Icon::Trash, "Delete request")
        } else {
            (Action::Close, Icon::Close, "Close draft")
        };
        column()
            .w(px(width))
            .h_full()
            .flex_shrink_0()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.bg_sidebar)
            .p_2()
            .child(
                row()
                    .h(px(36.))
                    .flex_shrink_0()
                    .px_2()
                    .child(
                        div()
                            .flex_1()
                            .text_base()
                            .text_color(theme.text_primary)
                            .child(tr("Actions")),
                    )
                    .child(
                        btn("close-tools", "×", "Close request tools")
                            .on_click(cx.listener(|v, _, w, cx| v.run(Action::Tools, w, cx))),
                    ),
            )
            .child(list)
            .child(
                div()
                    .flex_shrink_0()
                    .pt_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .child(self.tool_button(tab, footer, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::AssetSource;

    #[test]
    fn tools_have_commands_and_embedded_icons() {
        for &(_, tools) in GROUPS {
            for &(action, icon, _) in tools {
                assert!(COMMANDS.iter().any(|c| c.0 == action));
                assert!(crate::AppAssets.load(&icon.path()).unwrap().is_some());
            }
        }
    }

    #[test]
    fn request_tools_follow_method_and_save_state() {
        use Action::*;
        use SomniaMethod::*;
        for method in [Get, Head, Options] {
            assert!(unavailable(Repeat, &method, false, false).is_none());
        }
        for method in [Post, Put, Patch, SomniaMethod::Delete, WebSocket, Sse] {
            assert!(unavailable(Repeat, &method, true, true).is_some());
        }
        for action in [Move, OAuth, Transport, Capture] {
            assert!(unavailable(action, &Get, false, true).is_some());
            assert!(unavailable(action, &Get, true, true).is_none());
        }
        assert!(unavailable(Capture, &Get, true, false).is_some());
        for method in [WebSocket, Sse] {
            for action in [Runner, Generate, Export, OAuth, Transport, Capture] {
                assert!(unavailable(action, &method, true, true).is_some());
            }
            assert!(unavailable(Move, &method, true, false).is_none());
        }
    }
}
