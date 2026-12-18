use super::*;
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};

pub(super) const MAX: usize = 5 * 1024 * 1024;
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Serialize, Deserialize, PartialEq, Eq, Hash, Clone)]
#[serde(deny_unknown_fields)]
struct Key {
    method: String,
    path: Vec<String>,
}
#[derive(Default)]
struct Index {
    by_id: HashMap<Uuid, Key>,
    by_path: HashMap<Key, Option<Uuid>>,
}
impl Index {
    fn new(collections: &[Collection]) -> Self {
        fn visit(index: &mut Index, nodes: &[Collection], path: &mut Vec<String>) {
            for node in nodes {
                path.push(node.name.clone());
                for request in &node.requests {
                    if request.method.is_stream() {
                        continue;
                    }
                    path.push(request.name.clone());
                    let key = Key {
                        method: method(&request.method).to_string(),
                        path: path.clone(),
                    };
                    index.by_id.insert(request.id, key.clone());
                    index
                        .by_path
                        .entry(key)
                        .and_modify(|id| *id = None)
                        .or_insert(Some(request.id));
                    path.pop();
                }
                visit(index, &node.collections, path);
                path.pop();
            }
        }
        let mut index = Self::default();
        visit(&mut index, collections, &mut Vec::new());
        index
    }
    fn resolve(&self, s: &Link) -> Result<Uuid> {
        if let Some(id) = s.id
            && let Some(key) = self.by_id.get(&id)
        {
            return (key.method == s.request.method)
                .then_some(id)
                .ok_or("Scenario request method changed");
        }
        self.by_path
            .get(&s.request)
            .ok_or("Scenario request missing")?
            .ok_or("Ambiguous scenario request path")
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Link {
    #[serde(default)]
    pub id: Option<Uuid>,
    request: Key,
    #[serde(default)]
    pub checks: scenario::Step,
    #[serde(default)]
    pub delay_ms: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct File {
    pub name: String,
    #[serde(default = "one")]
    pub iterations: usize,
    #[serde(default = "one")]
    pub concurrency: usize,
    #[serde(default)]
    pub interval_ms: u64,
    #[serde(default = "timeout")]
    pub timeout_seconds: u64,
    #[serde(default = "success")]
    pub status: String,
    #[serde(default)]
    pub media_type: String,
    #[serde(default)]
    pub stop_on_error: bool,
    pub steps: Vec<Link>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<data::Table>,
}
fn one() -> usize {
    1
}
fn timeout() -> u64 {
    30
}
fn success() -> String {
    "200-399".into()
}

impl File {
    pub(super) fn parse(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX {
            return Err("Scenario file exceeds 5 MiB");
        }
        let mut doc: Self = serde_json::from_slice(bytes).map_err(|_| "Invalid scenario JSON")?;
        steps::scenario_name(&doc.name)?;
        if !(1..=32).contains(&doc.concurrency)
            || !(1..=3600).contains(&doc.timeout_seconds)
            || doc.interval_ms > 86400000
            || doc.steps.iter().any(|s| s.delay_ms > 86400000)
        {
            return Err("Invalid scenario timings or concurrency");
        }
        insomnia_plugin_host::Checks::http(&doc.status, &doc.media_type)?;
        let rows = doc.data.as_ref().map_or(1, |t| t.rows.len());
        order(doc.steps.len(), rows.saturating_mul(doc.iterations))?;
        let mut names = HashSet::new();
        for link in &doc.steps {
            link.checks.validate()?;
            if !link.checks.javascript.empty() && doc.concurrency != 1 {
                return Err("Use concurrency 1 for JavaScript");
            }
            for key in link.checks.outputs() {
                if doc.concurrency != 1 || !names.insert(key) {
                    return Err("Use unique outputs with concurrency 1");
                }
            }
        }
        if let Some(t) = &mut doc.data {
            for values in std::mem::take(&mut t.rows) {
                t.push(values)?;
            }
            data::Inputs::new(
                Arc::new(t.clone()),
                t.columns.clone(),
                doc.steps.len(),
                doc.iterations,
            )?;
        }
        Ok(doc)
    }
    pub(super) fn resolve(&mut self, collections: &[Collection]) -> Result<()> {
        let index = Index::new(collections);
        let mut seen = HashSet::new();
        for s in &mut self.steps {
            let id = index.resolve(s)?;
            if !seen.insert(id) {
                return Err("Duplicate scenario request");
            }
            s.id = Some(id);
        }
        Ok(())
    }
    fn snapshot(r: &Runner, plan: &Plan, collections: &[Collection], cx: &App) -> Result<Vec<u8>> {
        let index = Index::new(collections);
        let items = r.entries.iter().filter(|e| e.selected).collect::<Vec<_>>();
        steps::portable(&items.iter().map(|e| &e.step).collect::<Vec<_>>())?;
        let mut steps = Vec::new();
        for (e, t) in items.into_iter().zip(plan.targets.iter()) {
            let key = index
                .by_id
                .get(&e.id)
                .ok_or("Save requests before exporting")?;
            if !index.by_path.get(key).is_some_and(Option::is_some) {
                return Err("Ambiguous scenario request path");
            }
            if key.method != method(&t.request.method) || key.path.last() != Some(&t.request.name) {
                return Err("Save requests before exporting");
            }
            steps.push(Link {
                id: Some(e.id),
                request: key.clone(),
                checks: e.step.clone(),
                delay_ms: t.delay.as_millis() as u64,
            });
        }
        let doc = Self {
            name: steps::scenario_name(&read(&r.scenario_name, cx))?.to_owned(),
            iterations: plan.order.len() / plan.targets.len() / r.dataset.len(),
            concurrency: plan.parallel,
            interval_ms: plan.interval.as_millis() as u64,
            timeout_seconds: plan.timeout.as_secs(),
            status: read(&r.settings[4], cx),
            media_type: read(&r.settings[5], cx),
            stop_on_error: r.stop_on_error,
            steps,
            data: r.dataset.snapshot(cx),
        };
        let mut buffer = vec![0; MAX];
        let mut cursor = std::io::Cursor::new(buffer.as_mut_slice());
        serde_json::to_writer_pretty(&mut cursor, &doc)
            .map_err(|_| "Scenario file exceeds 5 MiB")?;
        let len = cursor.position() as usize;
        buffer.truncate(len);
        Ok(buffer)
    }
    fn apply(mut self, v: &mut InsomniaAppView, w: &mut Window, cx: &mut Cx) -> Result<()> {
        self.resolve(&v.ws().collections)?;
        let r = v.runner.as_mut().ok_or("Runner closed")?;
        let scenario = Scenario {
            steps: self
                .steps
                .into_iter()
                .map(|s| {
                    (
                        s.id.unwrap(),
                        s.checks,
                        (s.delay_ms != 0).then(|| s.delay_ms.to_string()),
                    )
                })
                .collect(),
            settings: [
                self.iterations.to_string(),
                self.concurrency.to_string(),
                self.interval_ms.to_string(),
                self.timeout_seconds.to_string(),
                self.status,
                self.media_type,
            ],
            stop: self.stop_on_error,
        };
        r.restore(&scenario, w, cx)?;
        r.scenario_name
            .update(cx, |x, cx| x.set_value(self.name, w, cx));
        if let Some(data) = self.data {
            r.dataset = dataset::Picker::with(data, w, cx)
        }
        Ok(())
    }
}
enum Action {
    Load(File),
    Saved,
    Cancelled,
}
fn open(path: &std::path::Path) -> Result<Action> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX as u64 + 1).read_to_end(&mut bytes))
        .map_err(|_| "Cannot read scenario")?;
    File::parse(&bytes).map(Action::Load)
}
fn save(path: &std::path::Path, bytes: &[u8]) -> Result<Action> {
    let mut f = std::fs::File::create_new(path).map_err(|_| "Choose a new file name")?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|_| "Cannot save scenario")?;
    Ok(Action::Saved)
}
impl InsomniaAppView {
    pub(super) fn scenario_file(&mut self, export: bool, w: &mut Window, cx: &mut Cx) {
        if self.runner_busy() {
            return;
        }
        if export && !self.ensure_runner_selection(|v, w, cx| v.scenario_file(true, w, cx), w, cx) {
            return;
        }
        let Some(r) = &self.runner else { return };
        let source = if export {
            match self
                .plan(r, cx)
                .and_then(|p| File::snapshot(r, &p, &self.ws().collections, cx))
            {
                Ok(bytes) => Some(bytes),
                Err(e) => {
                    self.runner.as_mut().unwrap().message = Some(tr(e).to_owned());
                    return cx.notify();
                }
            }
        } else {
            None
        };
        let identity = r.scenario_name.clone();
        let confirm = export.then(|| {
            w.prompt(
                PromptLevel::Warning,
                tr("Export scenario as plain JSON?"),
                Some(tr("Includes names, script source, checks and all input rows. WebAssembly plugins stay local. Remove sensitive data first.")),
                &[tr("Cancel"), tr("Export")],
                cx,
            )
        });
        let input = (!export).then(|| {
            cx.prompt_for_paths(gpui::PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            })
        });
        self.runner.as_mut().unwrap().confirming = true;
        cx.notify();
        cx.spawn_in(w, async move |this, cx| {
            let task = async {
                if let Some(bytes) = source {
                    if !matches!(confirm.unwrap().await, Ok(1)) {
                        return Ok(Action::Cancelled);
                    }
                    let home = std::env::var_os("USERPROFILE")
                        .or_else(|| std::env::var_os("HOME"))
                        .unwrap_or_else(|| ".".into());
                    let prompt = this
                        .update(cx, |_, cx| {
                            cx.prompt_for_new_path(
                                std::path::Path::new(&home),
                                Some("scenario.json"),
                            )
                        })
                        .map_err(|_| "Runner closed")?;
                    let Ok(Ok(Some(path))) = prompt.await else {
                        return Ok(Action::Cancelled);
                    };
                    tokio::task::spawn_blocking(move || save(&path, &bytes))
                        .await
                        .map_err(|_| "Cannot save scenario")?
                } else {
                    let Ok(Ok(Some(mut files))) = input.unwrap().await else {
                        return Ok(Action::Cancelled);
                    };
                    let Some(path) = files.pop() else {
                        return Ok(Action::Cancelled);
                    };
                    tokio::task::spawn_blocking(move || open(&path))
                        .await
                        .map_err(|_| "Cannot read scenario")?
                }
            }
            .await;
            let _ = this.update_in(cx, |v, w, cx| {
                let Some(r) = v.runner.as_mut().filter(|r| r.scenario_name == identity) else {
                    return;
                };
                r.confirming = false;
                let message = match task {
                    Ok(Action::Load(file)) => file
                        .apply(v, w, cx)
                        .map(|_| "Scenario loaded")
                        .unwrap_or_else(|e| e),
                    Ok(Action::Saved) => "Scenario exported",
                    Ok(Action::Cancelled) => "",
                    Err(e) => e,
                };
                v.runner.as_mut().unwrap().message = Some(tr(message).to_owned());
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
    fn stable_id_survives_rename_and_path_fallback_refuses_ambiguity() {
        let mut root = Collection::new("root");
        let mut a = transfer::blank();
        a.name = "first".into();
        let id = a.id;
        let mut b = transfer::blank();
        b.name = "next".into();
        root.requests = vec![b, a];
        let mut file = File::parse(
            br#"{"name":"demo","steps":[{"request":{"method":"GET","path":["root","first"]}}]}"#,
        )
        .unwrap();
        file.resolve(std::slice::from_ref(&root)).unwrap();
        assert_eq!(file.steps[0].id, Some(id));
        root.requests.reverse();
        root.requests[0].name = "next".into();
        file.resolve(std::slice::from_ref(&root)).unwrap();
        assert_eq!(file.steps[0].id, Some(id));
        file.steps[0].id = None;
        assert!(file.resolve(std::slice::from_ref(&root)).is_err());
        file.steps[0].request.path[1] = "next".into();
        assert!(file.resolve(&[root]).is_err());
    }
}
