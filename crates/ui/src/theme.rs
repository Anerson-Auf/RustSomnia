use gpui::{Hsla, rgb};

/// RustSomnia dark visual system.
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

thread_local! {static PALETTE:std::cell::Cell<u8>=const{std::cell::Cell::new(0)};}
pub(crate) fn set_palette(index: u8) {
    PALETTE.set(index)
}
impl Default for Theme {
    fn default() -> Self {
        let mut t = Self {
            // Deep graphite surfaces with a restrained violet accent.
            bg_app: rgb(0x101016).into(),
            bg_sidebar: rgb(0x15151F).into(),
            bg_panel: rgb(0x191925).into(),
            bg_elevated: rgb(0x222232).into(),
            bg_input: rgb(0x11111A).into(),
            bg_hover: rgb(0x29283B).into(),
            bg_selected: rgb(0x302849).into(),
            border: rgb(0x2B293B).into(),
            border_focus: rgb(0xA78BFA).into(),
            text_primary: rgb(0xF1EFFA).into(),
            text_secondary: rgb(0xB6B1C9).into(),
            text_muted: rgb(0x777287).into(),
            accent: rgb(0x9B7BFA).into(),
            accent_hover: rgb(0xB095FF).into(),
            accent_fg: rgb(0xFFFFFF).into(),
            success: rgb(0x45D6A0).into(),
            warning: rgb(0xF0B85B).into(),
            danger: rgb(0xFF6B81).into(),
            method_get: rgb(0x45D6A0).into(),
            method_post: rgb(0xF0B85B).into(),
            method_put: rgb(0x69AFFF).into(),
            method_patch: rgb(0xB095FF).into(),
            method_delete: rgb(0xFF6B81).into(),
            method_other: rgb(0xA09AAF).into(),
        };
        match PALETTE.get() {
            1 => {
                t.bg_app = rgb(0x081718).into();
                t.bg_panel = rgb(0x112224).into();
                t.bg_sidebar = rgb(0x0C1C1E).into();
                t.bg_input = rgb(0x081516).into();
                t.bg_elevated = rgb(0x173034).into();
                t.bg_selected = rgb(0x164243).into();
                t.bg_hover = rgb(0x1C3839).into();
                t.accent = rgb(0x45D6B6).into();
                t.accent_hover = rgb(0x83E9D1).into();
                t.border = rgb(0x264042).into();
                t.border_focus = t.accent;
            }
            2 => {
                t.bg_app = rgb(0x090E19).into();
                t.bg_panel = rgb(0x111C32).into();
                t.bg_sidebar = rgb(0x0C1628).into();
                t.bg_input = rgb(0x090E19).into();
                t.bg_elevated = rgb(0x182744).into();
                t.bg_selected = rgb(0x16355D).into();
                t.bg_hover = rgb(0x1D304B).into();
                t.accent = rgb(0x7EBFFF).into();
                t.accent_hover = rgb(0xA6D8FF).into();
                t.border = rgb(0x223653).into();
                t.border_focus = t.accent;
            }
            _ => (),
        }
        t
    }
}
