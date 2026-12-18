use super::*;
mod recovery;
pub(super) use recovery::Writer;
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, hash_map::DefaultHasher},
    hash::{Hash, Hasher},
    sync::{Arc, Mutex},
};

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Opened {
    pub id: Uuid,
    pub folder: Option<Uuid>,
    pub draft: Option<Arc<Request>>,
}
#[derive(Clone, Serialize, Deserialize, Default)]
struct Tabs {
    open: Vec<Opened>,
    active: Option<Uuid>,
}
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Recent {
    pub sequence: Uuid,
    pub workspace: Uuid,
    pub request: Request,
    pub label: String,
    pub status: u16,
    pub body: String,
    pub partial: bool,
    pub elapsed: u64,
}
#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Desktop {
    pub workspace: Option<Uuid>,
    tabs: HashMap<Uuid, Tabs>,
    bounds: Option<[f32; 4]>,
    layout: Option<(bool, bool, f32, f32, u64)>,
    pub tools: Option<bool>,
    pub pinned: HashSet<Uuid>,
    pub scenarios: HashMap<Uuid, runner::Scenario>,
    pub runner_scripts: HashMap<Uuid, runner::javascript::Scripts>,
    pub named_scenarios: HashMap<Uuid, std::collections::BTreeMap<String, runner::Scenario>>,
    pub favorites: HashSet<Uuid>,
    pub keys: HashMap<String, String>,
    pub openapi: HashMap<Uuid, migration::refresh::Source>,
    pub insomnia_ids: HashMap<Uuid, Arc<portable::V5Ids>>,
    pub history: Vec<Arc<Recent>>,
    pub no_history: bool,
    pub no_restore: bool,
    pub no_drafts: bool,
    pub palette: u8,
    pub zoom: i8,
    pub compact: bool,
    pub russian: bool,
    pub confirm_prod: bool,
    pub base_environments: HashMap<Uuid, Uuid>,
    pub profiles: HashMap<String, crate::bridge::Transport>,
    pub auth_modes: HashMap<String, automation::Policy>,
    pub shared_logins: HashMap<String, Uuid>,
    pub defaults: HashMap<Uuid, automation::Defaults>,
    pub captures: HashMap<Uuid, (String, String)>,
}
const KEY: &str = "desktop-v1";
impl Desktop {
    pub(crate) fn open_requests(&self, workspace: Uuid) -> Vec<Uuid> {
        if self.no_restore {
            return Vec::new();
        }
        self.tabs
            .get(&workspace)
            .into_iter()
            .flat_map(|t| t.open.iter().map(|o| o.id))
            .collect()
    }
    pub(crate) fn load(services: &SharedServices) -> Result<Self, String> {
        if let Some(index) = services.read_local(recovery::INDEX)? {
            return recovery::restore(&index, |key| services.read_local(key));
        }
        services
            .read_local(KEY)?
            .map(|s| serde_json::from_str(&s).map_err(|e| e.to_string()))
            .transpose()
            .map(Option::unwrap_or_default)
    }
    pub(crate) fn bounds(&self, cx: &App) -> Option<gpui::Bounds<gpui::Pixels>> {
        let [x, y, width, height] = self.bounds?;
        let b = gpui::Bounds {
            origin: gpui::point(px(x), px(y)),
            size: gpui::size(px(width.max(680.)), px(height.max(510.))),
        };
        cx.displays()
            .iter()
            .any(|d| {
                let screen = d.bounds();
                screen.contains(&b.origin)
                    && screen.contains(&gpui::point(b.origin.x + px(200.), b.origin.y + px(48.)))
            })
            .then_some(b)
    }
}
fn commit(
    services: SharedServices,
    lock: Arc<Mutex<Writer>>,
    seq: u64,
    data: Desktop,
) -> Result<(), String> {
    let mut last = lock.lock().map_err(|_| "Session lock failed")?;
    last.save(seq, data, |index, parts| {
        services.write_recovery(index, parts)
    })
}
impl InsomniaAppView {
    fn restore_opened(&mut self, opened: Opened, w: &mut Window, cx: &mut Cx) {
        if self.ws().unloaded.contains(&opened.id) && opened.draft.is_none() {
            return;
        }
        let saved = locate(&self.ws().collections, opened.id);
        let folder = saved.map(|(id, _)| id).or(opened.folder);
        let dirty = opened.draft.as_ref().is_some_and(|r| {
            saved.is_some()
                || !r.url.is_empty()
                || r.name != "Untitled"
                || r.body.is_some()
                || r.auth.is_some()
                || !r.headers.entries.is_empty()
                || !r.query.is_empty()
                || r.method != SomniaMethod::Get
        });
        let Some(req) = opened
            .draft
            .map(Arc::unwrap_or_clone)
            .or_else(|| saved.map(|(_, r)| r.clone()))
        else {
            return;
        };
        if req.id != opened.id || self.tabs.iter().any(|t| t.id == req.id) {
            return;
        }
        let mut t = Tab::new(req, folder, saved.is_some(), w, cx);
        t.dirty = dirty;
        self.tabs.push(t);
    }
    pub(super) fn restore_tabs(&mut self, w: &mut Window, cx: &mut Cx) {
        self.local_mock = None;
        self.expanded = self.ws().collections.iter().map(|f| f.id).collect();
        if self.desktop.no_restore {
            return;
        }
        let workspace = self.ws().id;
        if let Some(tabs) = self.desktop.tabs.remove(&workspace) {
            for entry in tabs.open {
                self.restore_opened(entry, w, cx)
            }
            self.active = tabs
                .active
                .filter(|id| self.tabs.iter().any(|t| t.id == *id))
                .or_else(|| self.tabs.first().map(|t| t.id));
            if let Some(id) = self.active {
                self.select(id, w, cx)
            }
        }
    }
    pub(super) fn restore(&mut self, w: &mut Window, cx: &mut Cx) {
        language::RUSSIAN.set(self.desktop.russian);
        self.desktop.zoom = self.desktop.zoom.clamp(-4, 5);
        w.set_rem_size(px(16. + 0.8 * self.desktop.zoom as f32));
        if let Some((sidebar, stack, left, right, timeout)) = self.desktop.layout {
            self.sidebar = sidebar;
            self.stack = stack;
            self.left = left.clamp(170., 560.);
            self.right = right.clamp(270., 1800.);
            self.timeout = timeout.clamp(1, 3600);
        }
        self.restore_tabs(w, cx)
    }
    pub(super) fn remember_tabs(&mut self, cx: &App, discard: bool) {
        if self.desktop.no_restore {
            self.desktop.tabs.clear();
            return;
        }
        let drafts = !discard && !self.desktop.no_drafts;
        let open = self
            .tabs
            .iter_mut()
            .filter(|t| t.saved || drafts)
            .map(|t| Opened {
                id: t.id,
                folder: t.folder,
                draft: (drafts && (t.dirty || !t.saved)).then(|| t.recovery_snapshot(cx)),
            })
            .collect();
        self.desktop.tabs.insert(
            self.ws().id,
            Tabs {
                open,
                active: self.active,
            },
        );
    }
    fn snapshot_state(&mut self, w: &Window, cx: &App, discard: bool) {
        self.remember_tabs(cx, discard);
        self.desktop.workspace = Some(self.ws().id);
        self.desktop.layout = Some((
            self.sidebar,
            self.stack,
            self.left,
            self.right,
            self.timeout,
        ));
        let b = w.bounds();
        self.desktop.bounds = Some([
            b.origin.x.into(),
            b.origin.y.into(),
            b.size.width.into(),
            b.size.height.into(),
        ]);
        self.checkpoint += 1;
    }
    pub(super) fn autosave(&mut self, w: &Window, cx: &mut Cx) {
        if self.recovery_error || !cfg!(windows) {
            return;
        }
        let b = w.bounds();
        let mut hash = DefaultHasher::new();
        (
            self.revision,
            self.active,
            self.ws().id,
            self.sidebar,
            self.desktop.tools,
            self.stack,
            self.left.to_bits(),
            self.right.to_bits(),
            self.timeout,
        )
            .hash(&mut hash);
        for x in [b.origin.x, b.origin.y, b.size.width, b.size.height] {
            f32::from(x).to_bits().hash(&mut hash)
        }
        for t in &self.tabs {
            (t.id, t.revision, t.dirty, t.folder, t.saved).hash(&mut hash)
        }
        let stamp = hash.finish();
        if self.last_stamp == Some(stamp) {
            return;
        }
        self.last_stamp = Some(stamp);
        self.snapshot_state(w, cx, false);
        let seq = self.checkpoint;
        let lock = self.state_lock.clone();
        let services = self.services.clone();
        let data = self.desktop.clone();
        let job = tokio::task::spawn_blocking(move || commit(services, lock, seq, data));
        cx.spawn(async move |this, cx| {
            if !matches!(job.await, Ok(Ok(()))) {
                let _ = this.update(cx, |v, cx| {
                    if v.checkpoint == seq {
                        v.last_stamp = None;
                        v.note(
                            "Draft recovery write failed. Save your request before closing.",
                            true,
                            cx,
                        )
                    }
                });
            }
        })
        .detach();
    }
    pub(super) fn flush_session(&mut self, w: &Window, cx: &mut Cx, discard: bool) -> bool {
        if self.recovery_error || !cfg!(windows) {
            return true;
        }
        self.snapshot_state(w, cx, discard);
        match commit(
            self.services.clone(),
            self.state_lock.clone(),
            self.checkpoint,
            self.desktop.clone(),
        ) {
            Ok(()) => true,
            Err(e) => {
                self.note(format!("Could not save session · {e}"), true, cx);
                self.recovery_error = true;
                false
            }
        }
    }
    pub(super) fn reopen(&mut self, w: &mut Window, cx: &mut Cx) {
        while let Some(entry) = self.closed.pop() {
            let id = entry.id;
            if self.tabs.iter().all(|t| t.id != id) && locate(&self.ws().collections, id).is_some()
            {
                return self.select(id, w, cx);
            }
        }
        self.note("No closed requests to restore", false, cx)
    }
    pub(super) fn recent(&mut self, request: Request, result: &ExecutionResponse) {
        if self.desktop.no_history {
            return;
        }
        let date = time::OffsetDateTime::now_utc();
        let label = format!(
            "{}  {}  {} · {} · {} {:02}:{:02} UTC",
            result.status,
            method(&request.method),
            request.url,
            request.name,
            date.date(),
            date.hour(),
            date.minute()
        );
        let n = result.body.len().min(32768);
        let body = String::from_utf8_lossy(&result.body[..n]).into_owned();
        let partial = result.body_size > n as u64;
        let workspace = self.ws().id;

        self.desktop.history.insert(
            0,
            Arc::new(Recent {
                sequence: Uuid::new_v4(),
                workspace,
                request,
                label,
                status: result.status,
                body,
                partial,
                elapsed: result.elapsed.as_millis() as u64,
            }),
        );
        self.desktop.history.truncate(100);
        self.revision += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn recovery_roundtrip_preserves_template_order_and_keys() {
        let mut d = Desktop::default();
        let workspace = Uuid::new_v4();
        let mut draft = transfer::blank();
        draft.url = "{{host}}/users".into();
        let id = draft.id;
        d.pinned.insert(id);
        d.tools = Some(false);
        d.keys.insert("New".into(), "Ctrl+4".into());
        d.tabs.insert(
            workspace,
            Tabs {
                active: Some(id),
                open: vec![Opened {
                    id,
                    folder: None,
                    draft: Some(Arc::new(draft)),
                }],
            },
        );
        let data = serde_json::to_vec(&d).unwrap();
        let restored: Desktop = serde_json::from_slice(&data).unwrap();
        assert_eq!(
            restored.tabs[&workspace].open[0]
                .draft
                .as_ref()
                .unwrap()
                .url,
            "{{host}}/users"
        );
        assert_eq!(restored.tabs[&workspace].active, Some(id));
        assert!(restored.pinned.contains(&id));
        assert_eq!(restored.tools, Some(false));
        assert_eq!(restored.keys["New"], "Ctrl+4");
    }
}
