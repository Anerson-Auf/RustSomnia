use super::{
    ClipboardItem, Cx, Form, InsomniaAppView, KeystrokeEvent, Menu, Pair, Section, Uuid, Window,
    focus, read, tab, transfer,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Action {
    New,
    Import,
    Migrate,
    Export,
    Save,
    Send,
    Cancel,
    Close,
    Duplicate,
    Rename,
    FocusUrl,
    Previous,
    Next,
    Find,
    Palette,
    Environment,
    Cookies,
    History,
    FormatBody,
    Sidebar,
    Layout,
    Updates,
    Timeout,
    Workspace,
    Folder,
    Move,
    Delete,
    SplitQuery,
    Copy,
    Download,
    Variables,
}
use Action::*;
pub(super) const COMMANDS: &[(Action, &str, &str)] = &[
    (New, "New request", "Ctrl+N"),
    (Find, "Open request", "Ctrl+P"),
    (FocusUrl, "Focus URL", "Ctrl+L"),
    (Send, "Send or connect", "Ctrl+Enter"),
    (Cancel, "Cancel or disconnect", "Ctrl+Shift+Enter"),
    (Save, "Save request", "Ctrl+S"),
    (Duplicate, "Duplicate request", "Ctrl+D"),
    (Rename, "Rename request", "F2"),
    (Close, "Close tab", "Ctrl+W"),
    (Next, "Next tab", "Ctrl+Tab"),
    (Previous, "Previous tab", "Ctrl+Shift+Tab"),
    (Import, "Paste cURL", "Ctrl+Shift+V"),
    (Migrate, "Import Postman or Insomnia JSON…", "Ctrl+Shift+I"),
    (Export, "Copy redacted cURL", ""),
    (FormatBody, "Format JSON", "Ctrl+Shift+F"),
    (History, "Recent responses", "Ctrl+H"),
    (Environment, "Environments", "Ctrl+E"),
    (Cookies, "Manage session cookies", "Ctrl+Shift+K"),
    (Variables, "Insert variable", "Ctrl+Space"),
    (Workspace, "Switch workspace", ""),
    (Folder, "New folder", ""),
    (Move, "Move to folder", ""),
    (Delete, "Delete request…", ""),
    (SplitQuery, "Extract URL query into Params", ""),
    (Sidebar, "Toggle sidebar", "Ctrl+B"),
    (Layout, "Toggle response layout", "Ctrl+J"),
    (Timeout, "Request timeout", ""),
    (Copy, "Copy response page", ""),
    (Download, "Save response body", ""),
    (Updates, "Check for updates", ""),
    (Palette, "Command palette", "Ctrl+Shift+P"),
];
fn shortcut(key: &str, ctrl: bool, shift: bool) -> Option<Action> {
    if !ctrl {
        return (key == "f2").then_some(Rename);
    }
    let key = match key {
        "т" => "n",
        "ш" => "i",
        "з" => "p",
        "д" => "l",
        "ы" => "s",
        "в" => "d",
        "ц" => "w",
        "м" => "v",
        "а" => "f",
        "р" => "h",
        "у" => "e",
        "и" => "b",
        "л" => "k",
        "о" => "j",
        _ => key,
    };
    let chord = format!("Ctrl+{}{key}", if shift { "Shift+" } else { "" });
    COMMANDS
        .iter()
        .find(|x| x.2.eq_ignore_ascii_case(&chord))
        .map(|x| x.0)
}
impl InsomniaAppView {
    pub(super) fn keyboard(&mut self, e: &KeystrokeEvent, w: &mut Window, cx: &mut Cx) {
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        if matches!(self.update_phase, super::UpdatePhase::Restarting) {
            cx.stop_propagation();
            w.prevent_default();
            return;
        }
        if self.panel.is_some() {
            if !self.panel_key(key, m.control, m.shift, w, cx) {
                return;
            }
        } else {
            if m.alt {
                return;
            }
            let Some(action) = shortcut(
                key,
                m.control || (cfg!(target_os = "macos") && m.platform),
                m.shift,
            ) else {
                return;
            };
            if self.held.as_deref() != Some(key) || matches!(action, Next | Previous) {
                self.held = Some(key.to_owned());
                self.run(action, w, cx)
            }
        }
        cx.stop_propagation();
        w.prevent_default()
    }
    pub(super) fn run(&mut self, action: Action, w: &mut Window, cx: &mut Cx) {
        if matches!(self.update_phase, super::UpdatePhase::Restarting) {
            return;
        }
        match action {
            New => return self.draft(transfer::blank(), None, w, cx),
            Migrate => return self.import_collection(w, cx),
            Import => {
                let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
                    return self.note("Copy a cURL command first", true, cx);
                };
                return match transfer::parse_curl(&text) {
                    Ok(req) => self.draft(req, None, w, cx),
                    Err(e) => self.note(e, true, cx),
                };
            }
            Find => return self.show(Menu::Search, w, cx),
            Palette => return self.show(Menu::Commands, w, cx),
            Environment => return self.show(Menu::Environments, w, cx),
            Cookies => return self.show(Menu::Cookies, w, cx),
            Workspace => return self.show(Menu::Workspaces, w, cx),
            History => return self.show(Menu::History, w, cx),
            Folder => return self.form(Form::NewFolder(None), "", w, cx),
            Timeout => return self.form(Form::Timeout, &self.timeout.to_string(), w, cx),
            Layout => {
                self.stack = !self.stack;
                return cx.notify();
            }
            Sidebar => {
                self.sidebar = !self.sidebar;
                return cx.notify();
            }
            Updates => return self.check_update(true, cx),
            Send => return self.send(w, cx),
            Download => return self.download(cx),
            _ => (),
        }
        let Some(id) = self.active else {
            return self.note("Open a request first", false, cx);
        };
        let Some(t) = self.current() else { return };
        match action {
            FocusUrl => focus(&t.url, w, cx),
            Rename => focus(&t.name, w, cx),
            Close => return self.close(id, w, cx),
            Save => return self.save(id, false, w, cx),
            Move if !t.saved => return self.note("Save the request before moving it", false, cx),
            Move => return self.show(Menu::Move(id), w, cx),
            Delete if t.saved => return self.delete(id, w, cx),
            Delete => return self.close(id, w, cx),
            Duplicate => {
                let mut req = t.snapshot(cx);
                req.id = Uuid::new_v4();
                req.name.push_str(" copy");
                return self.draft(req, t.folder, w, cx);
            }
            Next | Previous => {
                let i = self
                    .tabs
                    .iter()
                    .position(|t| t.id == id)
                    .unwrap_or_default();
                let n = self.tabs.len();
                let index = if action == Next {
                    (i + 1) % n
                } else {
                    (i + n - 1) % n
                };
                return self.select(self.tabs[index].id, w, cx);
            }
            Cancel => {
                if let Some(t) = self.tab(id)
                    && t.running.is_some()
                {
                    if t.method == insomnia_domain::SomniaMethod::WebSocket
                        && t.live.as_mut().is_some_and(|live| live.disconnect())
                    {
                        cx.notify();
                        return;
                    }
                    t.cancel();
                    t.error = (!t.method.is_stream()).then(|| "Request cancelled".into())
                }
            }
            Export => match transfer::export_curl(&t.snapshot(cx)) {
                Ok(text) => {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.note(
                        "Copied cURL template · check the URL path before sharing",
                        false,
                        cx,
                    )
                }
                Err(e) => self.note(e, true, cx),
            },
            Copy => {
                if let Some(text) = t.response.as_ref().and_then(|r| r.copy(cx)) {
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    self.note("Copied visible response page", false, cx);
                }
            }
            FormatBody => {
                if t.format != tab::Format::Json {
                    return self.note("Choose JSON in Body first", false, cx);
                }
                match serde_json::from_str::<serde_json::Value>(&t.body.read(cx).value())
                    .and_then(|v| serde_json::to_string_pretty(&v))
                {
                    Ok(text) => {
                        t.body.update(cx, |editor, cx| {
                            editor.select_all(w, cx);
                            editor.replace(text, w, cx)
                        });
                        self.changed(id, cx)
                    }
                    Err(e) => self.note(format!("Invalid JSON · {e}"), true, cx),
                }
            }
            SplitQuery => {
                let url = read(&t.url, cx);
                let (base, fragment) = url
                    .split_once('#')
                    .map_or((url.as_str(), String::new()), |(b, f)| (b, format!("#{f}")));
                let Some((base, query)) = base.split_once('?') else {
                    return self.note("The URL has no query string", false, cx);
                };
                let Some(t) = self.tab(id) else { return };
                for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
                    t.params.push(Pair::new(id, &k, &v, true, false, w, cx))
                }
                t.url
                    .update(cx, |f, cx| f.set_value(format!("{base}{fragment}"), w, cx));
                t.section = Section::Params;
                self.changed(id, cx)
            }
            Variables => return self.show(Menu::Variables, w, cx),
            _ => (),
        }
        cx.notify()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chords() {
        assert_eq!(shortcut("enter", false, false), None);
        assert_eq!(shortcut("enter", true, false), Some(Send));
        assert_eq!(shortcut("з", true, true), Some(Palette));
        assert_eq!(shortcut("tab", true, true), Some(Previous));
        assert_eq!(shortcut("f", true, false), None);
    }
}
