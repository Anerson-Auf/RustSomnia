use gpui::{Hsla, rgb};

#[derive(Clone, Copy)]
pub struct Theme {
    pub bg_app: Hsla,
    pub bg_sidebar: Hsla,
    pub bg_panel: Hsla,
    pub bg_elevated: Hsla,
    pub bg_input: Hsla,
    pub bg_hover: Hsla,
    pub bg_selected: Hsla,
    pub border: Hsla,
    pub border_focus: Hsla,
    pub text_primary: Hsla,
    pub text_secondary: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    pub accent_hover: Hsla,
    pub accent_fg: Hsla,
    pub success: Hsla,
    pub warning: Hsla,
    pub danger: Hsla,
    pub method_get: Hsla,
    pub method_post: Hsla,
    pub method_put: Hsla,
    pub method_patch: Hsla,
    pub method_delete: Hsla,
    pub method_other: Hsla,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            bg_app: rgb(0x13151a).into(),
            bg_sidebar: rgb(0x181b22).into(),
            bg_panel: rgb(0x1c2029).into(),
            bg_elevated: rgb(0x232834).into(),
            bg_input: rgb(0x14171e).into(),
            bg_hover: rgb(0x262c3a).into(),
            bg_selected: rgb(0x2b3346).into(),
            border: rgb(0x2a303e).into(),
            border_focus: rgb(0x7c6af6).into(),
            text_primary: rgb(0xe6eaf2).into(),
            text_secondary: rgb(0xa6b0c3).into(),
            text_muted: rgb(0x6b7589).into(),
            accent: rgb(0x7c6af6).into(),
            accent_hover: rgb(0x8e7ef8).into(),
            accent_fg: rgb(0xffffff).into(),
            success: rgb(0x3fb950).into(),
            warning: rgb(0xd29922).into(),
            danger: rgb(0xf85149).into(),
            method_get: rgb(0x3fb950).into(),
            method_post: rgb(0xd29922).into(),
            method_put: rgb(0x58a6ff).into(),
            method_patch: rgb(0xbc8cff).into(),
            method_delete: rgb(0xf85149).into(),
            method_other: rgb(0x8b949e).into(),
        }
    }
}
