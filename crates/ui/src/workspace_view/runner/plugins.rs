use super::*;
use base64::{Engine as _, engine::general_purpose::STANDARD};
use gpui_component::Disableable;
use insomnia_plugin_host::{Access, Checks, MAX_MODULE_BYTES, WasmCheck};
use layout::{btn, column, row};
use std::io::Read;
use std::path::Path;

const CAPACITY: usize = 4;
const LOAD_ERROR: &str = "Cannot load plugins";
const SAVE_ERROR: &str = "Cannot save plugins";
const FILE_ERROR: &str = "Choose a local .wasm file";
const LIMIT: &str = "Up to four plugins per workspace";

// Only an explicit action in this Runner can enable a saved module.
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Plugin {
    name: String,
    binary: Arc<str>,
    #[serde(skip)]
    enabled: Option<WasmCheck>,
    #[serde(skip)]
    access: Access,
}

impl Plugin {
    fn read(path: &Path) -> Result<Self, &'static str> {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(FILE_ERROR)?;
        if !valid_name(name) || !path.is_file() {
            return Err(FILE_ERROR);
        }
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .and_then(|f| f.take(MAX_MODULE_BYTES as u64 + 1).read_to_end(&mut bytes))
            .map_err(|_| FILE_ERROR)?;
        WasmCheck::compile(&bytes)?;
        Ok(Self {
            name: name.into(),
            binary: STANDARD.encode(bytes).into(),
            enabled: None,
            access: Access::default(),
        })
    }

    fn toggle(&mut self) -> Result<(), &'static str> {
        if self.enabled.take().is_none() {
            let bytes = STANDARD
                .decode(self.binary.as_bytes())
                .map_err(|_| LOAD_ERROR)?;
            self.enabled = Some(WasmCheck::compile(&bytes)?);
        }
        Ok(())
    }
}

fn valid_name(name: &str) -> bool {
    name.len() <= 96
        && name.to_ascii_lowercase().ends_with(".wasm")
        && !name.contains(['/', '\\', ':'])
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}

fn decode(data: Option<String>) -> Result<Vec<Plugin>, &'static str> {
    let Some(text) = data else { return Ok(vec![]) };
    if text.len() > 1024 * 1024 {
        return Err(LOAD_ERROR);
    }
    let list: Vec<Plugin> = serde_json::from_str(&text).map_err(|_| LOAD_ERROR)?;
    if list.len() > CAPACITY {
        return Err(LOAD_ERROR);
    }
    for (i, p) in list.iter().enumerate() {
        if !valid_name(&p.name)
            || p.binary.len() > MAX_MODULE_BYTES.div_ceil(3) * 4
            || installed(&list[..i], p)
        {
            return Err(LOAD_ERROR);
        }
    }
    Ok(list)
}

fn installed(list: &[Plugin], plugin: &Plugin) -> bool {
    list.iter()
        .any(|p| p.name.eq_ignore_ascii_case(&plugin.name) || p.binary == plugin.binary)
}

enum Action {
    Open,
    Add,
    Toggle(usize),
    Status(usize),
    Media(usize),
    Remove(usize),
}

#[derive(Default)]
pub(super) struct Library {
    pub open: bool,
    entries: Option<Vec<Plugin>>,
}

impl Library {
    fn items(&self) -> &[Plugin] {
        self.entries.as_deref().unwrap_or_default()
    }

    pub fn enabled(&self) -> usize {
        self.items().iter().filter(|p| p.enabled.is_some()).count()
    }

    pub fn register(&self, checks: &mut Checks) {
        for plugin in self.items() {
            if let Some(check) = &plugin.enabled {
                checks.add_plugin(&plugin.name, check.with_access(plugin.access));
            }
        }
    }

    pub fn view(&self, busy: bool, cx: &Cx) -> gpui::Div {
        let t = Theme::default();
        let mut list = column()
            .gap_2()
            .child(
                row()
                    .gap_2()
                    .child(div().flex_1().child(tr("Response checks")))
                    .child(format!("{}/{}", self.items().len(), CAPACITY))
                    .child(
                        btn("add-plugin", tr("Add .wasm"), "Add .wasm")
                            .primary()
                            .disabled(
                                busy || self.items().len() >= CAPACITY || self.entries.is_none(),
                            )
                            .on_click(
                                cx.listener(|v, _, w, cx| v.change_plugin(Action::Add, w, cx)),
                            ),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(t.text_secondary)
                    .child(tr("Select the fields each check can read, then enable it.")),
            );
        if self.items().is_empty() {
            list = list.child(
                column()
                    .h(px(56.))
                    .items_center()
                    .justify_center()
                    .text_color(t.text_secondary)
                    .child(tr(if busy {
                        "Loading plugins…"
                    } else {
                        "No plugins installed"
                    })),
            );
        }
        for (i, p) in self.items().iter().enumerate() {
            let on = p.enabled.is_some();
            let button = if on { "Disable" } else { "Enable" };
            list =
                list.child(
                    row()
                        .h(px(46.))
                        .px_2()
                        .rounded_md()
                        .bg(t.bg_elevated)
                        .child(div().flex_1().truncate().child(p.name.clone()))
                        .child(
                            btn(("grant-status", i), tr("HTTP status"), "Share status")
                                .selected(p.access.status)
                                .disabled(busy)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.change_plugin(Action::Status(i), w, cx)
                                })),
                        )
                        .child(
                            btn(("grant-media", i), "MIME", "Share media type")
                                .selected(p.access.media_type)
                                .disabled(busy)
                                .on_click(cx.listener(move |v, _, w, cx| {
                                    v.change_plugin(Action::Media(i), w, cx)
                                })),
                        )
                        .child(
                            btn(
                                SharedString::from(format!("toggle-plugin-{}", p.name)),
                                tr(button),
                                button,
                            )
                            .selected(on)
                            .disabled(busy || (!p.access.status && !p.access.media_type))
                            .on_click(cx.listener(
                                move |v, _, w, cx| v.change_plugin(Action::Toggle(i), w, cx),
                            )),
                        )
                        .child(
                            btn(
                                SharedString::from(format!("remove-plugin-{}", p.name)),
                                tr("Remove"),
                                "Remove",
                            )
                            .disabled(busy)
                            .on_click(cx.listener(
                                move |v, _, w, cx| v.change_plugin(Action::Remove(i), w, cx),
                            )),
                        ),
                );
        }
        let hint = if cfg!(windows) {
            "Closing Runner resets permissions and disables saved checks."
        } else {
            "Plugins are removed when you close Runner."
        };
        list.child(
            div()
                .pt_1()
                .text_xs()
                .text_color(t.text_secondary)
                .child(tr(hint)),
        )
    }
}

impl InsomniaAppView {
    pub(super) fn manage_plugins(&mut self, w: &mut Window, cx: &mut Cx) {
        self.change_plugin(Action::Open, w, cx)
    }

    fn change_plugin(&mut self, action: Action, w: &mut Window, cx: &mut Cx) {
        let key = format!("runner-plugins-v1/{}", self.ws().id);
        let Some(r) = &mut self.runner else { return };
        if r.confirming || r.report.is_some() {
            return;
        }
        if matches!(action, Action::Open) {
            r.plugins.open = true;
            r.message = None;
            w.focus(&self.root, cx);
            if r.plugins.entries.is_some() {
                return cx.notify();
            }
        }
        let prompt = matches!(action, Action::Add).then(|| {
            cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            })
        });
        let services = self.services.clone();
        let mut current = r.plugins.items().to_vec();
        r.confirming = true;
        r.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let path = if let Some(paths) = prompt {
                match paths.await {
                    Ok(Ok(selection)) => Ok(selection.and_then(|v| v.into_iter().next())),
                    _ => Err(FILE_ERROR),
                }
            } else {
                Ok(None)
            };
            let result = tokio::task::spawn_blocking(move || {
                match action {
                    Action::Open => {
                        return decode(services.read_local(&key).map_err(|_| LOAD_ERROR)?);
                    }
                    Action::Toggle(i) => {
                        current.get_mut(i).ok_or(LOAD_ERROR)?.toggle()?;
                        return Ok(current);
                    }
                    Action::Status(i) | Action::Media(i) => {
                        let p = current.get_mut(i).ok_or(LOAD_ERROR)?;
                        if matches!(action, Action::Status(_)) {
                            p.access.status = !p.access.status;
                        } else {
                            p.access.media_type = !p.access.media_type;
                        }
                        if !p.access.status && !p.access.media_type {
                            p.enabled = None;
                        }
                        return Ok(current);
                    }
                    Action::Add => {
                        let Some(path) = path? else {
                            return Ok(current);
                        };
                        if current.len() >= CAPACITY {
                            return Err(LIMIT);
                        }
                        let plugin = Plugin::read(&path)?;
                        if installed(&current, &plugin) {
                            return Err("Plugin already installed");
                        }
                        current.push(plugin);
                    }
                    Action::Remove(i) => {
                        if i >= current.len() {
                            return Err(LOAD_ERROR);
                        }
                        current.remove(i);
                    }
                }
                if cfg!(windows) {
                    let data = serde_json::to_string(&current).map_err(|_| SAVE_ERROR)?;
                    services.write_local(&key, data).map_err(|_| SAVE_ERROR)?;
                }
                Ok(current)
            })
            .await
            .unwrap_or(Err(LOAD_ERROR));
            let _ = this.update(cx, |v, cx| {
                let Some(r) = &mut v.runner else { return };
                r.confirming = false;
                match result {
                    Ok(entries) => r.plugins.entries = Some(entries),
                    Err(msg) => r.message = Some(tr(msg).into()),
                }
                cx.notify()
            });
        })
        .detach()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_data_cannot_enable_a_check_or_bypass_validation() {
        let text = r#"[{"name":"check.wasm","binary":"AA==","enabled":true,"access":{"status":true,"media_type":true}}]"#;
        let mut entries = decode(Some(text.into())).unwrap();
        assert!(!entries[0].access.status && !entries[0].access.media_type);
        assert!(!serde_json::to_string(&entries).unwrap().contains("access"));
        assert!(entries[0].enabled.is_none());
        assert!(entries[0].toggle().is_err());
        assert!(entries[0].enabled.is_none());
        assert!(!serde_json::to_string(&entries).unwrap().contains("enabled"));
    }

    #[test]
    fn storage_rejects_duplicate_oversized_or_ambiguous_entries() {
        let entry = |name: &str, data: &str| serde_json::json!({"name": name, "binary": data});
        let sample = entry("demo.wasm", "AA==");
        for bad in [
            vec![sample.clone(), entry("DEMO.wasm", "AQ==")],
            vec![sample.clone(), entry("copy.wasm", "AA==")],
            vec![entry("../demo.wasm", "")],
            vec![entry("bad\u{202e}.wasm", "")],
            vec![entry(
                "large.wasm",
                &"A".repeat(MAX_MODULE_BYTES.div_ceil(3) * 4 + 1),
            )],
            (0..=CAPACITY)
                .map(|i| entry(&format!("{i}.wasm"), &STANDARD.encode([i as u8])))
                .collect(),
        ] {
            assert!(decode(Some(serde_json::to_string(&bad).unwrap())).is_err());
        }
        assert!(decode(None).unwrap().is_empty());
    }
}
