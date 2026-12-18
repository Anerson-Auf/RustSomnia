mod data;
mod dataset;
mod engine;
mod interaction;
pub(crate) mod javascript;
mod plugins;
mod portable;
mod report;
mod rpc;
mod scenario;
mod view;
use super::*;
use engine::{Outcome, Plan, Target};
pub(super) use rpc::Call as RpcCall;
use std::{collections::HashMap, sync::Arc};
use tokio::sync::{mpsc, watch};

pub mod batch;

struct Entry {
    rpc: Option<Arc<RpcCall>>,
    id: Uuid,
    label: String,
    selected: bool,
    step: scenario::Step,
    delay: Option<Field>,
}

mod steps;

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub(crate) struct Scenario {
    steps: Vec<(Uuid, scenario::Step, Option<String>)>,
    settings: [String; 6],
    stop: bool,
}

struct Job {
    pause: watch::Sender<bool>,
    abort: tokio::task::AbortHandle,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.abort.abort();
    }
}

struct Report {
    plan: Arc<Plan>,
    rows: Vec<Outcome>,
    timings: Vec<u64>,
    extra: usize,
    elapsed: Duration,
    summary: String,
    failed: usize,
    stopped: bool,
    selected: Option<usize>,
    detail: Option<Code>,
    show_html: bool,
    live: Option<interaction::Panel>,
}

pub(super) struct Runner {
    plugins: plugins::Library,
    visible: bool,
    confirming: bool,
    entries: Vec<Entry>,
    preset: Uuid,
    scenario_name: Field,
    stream: Option<rpc::Controls>,
    editor: Option<steps::Editor>,
    cursor: usize,
    scroll: gpui::UniformListScrollHandle,
    settings: [Field; 6],
    dataset: dataset::Picker,
    stop_on_error: bool,
    job: Option<Job>,
    report: Option<Report>,
    message: Option<String>,
}

fn order(count: usize, iterations: usize) -> Result<Vec<usize>, &'static str> {
    if count == 0 {
        return Err("Select an HTTP request");
    }
    let total = count.saturating_mul(iterations);
    if !(1..=10_000).contains(&total) {
        return Err("Use 1–10,000 requests per run");
    }
    Ok((0..count).cycle().take(total).collect())
}

fn number(
    field: &Field,
    min: u64,
    max: u64,
    error: &'static str,
    cx: &App,
) -> Result<u64, &'static str> {
    read(field, cx)
        .trim()
        .parse::<u64>()
        .ok()
        .filter(|n| (min..=max).contains(n))
        .ok_or(error)
}

fn delay(field: &Field, cx: &App) -> Result<Duration, &'static str> {
    duration::parse(&read(field, cx), duration::MILLISECOND).ok_or("Delay must be 0–86,400,000 ms")
}

impl InsomniaAppView {
    pub(super) fn runner_visible(&self) -> bool {
        self.runner.as_ref().is_some_and(|r| r.visible)
    }
    pub(super) fn runner_busy(&self) -> bool {
        self.runner
            .as_ref()
            .is_some_and(|r| r.job.is_some() || r.confirming)
    }
    pub(super) fn runner_label(&self) -> String {
        if let Some(report) = self.runner.as_ref().and_then(|r| r.report.as_ref()) {
            return format!(
                "Runner  {}/{}",
                report.rows.len(),
                report.plan.order.len() + report.extra
            );
        }
        "Runner".into()
    }
    pub(super) fn runner_key(
        &mut self,
        key: &str,
        ctrl: bool,
        shift: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        let Some(r) = &mut self.runner else {
            return false;
        };
        if r.confirming {
            return false;
        }
        if r.editor.is_some() {
            return self.step_key(key, ctrl, shift, w, cx);
        }
        if key == "escape" {
            self.close_runner(w, cx);
        } else if r.plugins.open {
            return false;
        } else if ctrl && key == "p" && r.report.is_none() {
            self.manage_plugins(w, cx);
        } else if key == "enter" && ctrl && shift {
            if let Some(job) = &r.job {
                job.abort.abort();
            }
        } else if key == "enter" && ctrl {
            self.start_runner(false, w, cx);
        } else if r.report.is_some() {
            if key == "space"
                && ctrl
                && let Some(job) = &r.job
            {
                job.pause.send_modify(|paused| *paused = !*paused);
                cx.notify();
            } else {
                return false;
            }
        } else if key == "tab" {
            let fields: Vec<_> = r
                .settings
                .iter()
                .map(|f| (f, None))
                .chain(
                    r.entries
                        .iter()
                        .enumerate()
                        .filter_map(|(i, e)| e.delay.as_ref().map(|f| (f, Some(i)))),
                )
                .collect();
            let current = fields
                .iter()
                .position(|(f, _)| f.read(cx).focus_handle(cx).is_focused(w));
            let n = fields.len();
            let index = current.map_or(0, |i| if shift { (i + n - 1) % n } else { (i + 1) % n });
            let (field, row) = fields[index];
            if let Some(i) = row {
                r.cursor = i;
                r.scroll.scroll_to_item(i, gpui::ScrollStrategy::Nearest);
            }
            focus(field, w, cx);
            cx.notify();
        } else if matches!(key, "up" | "down") || ctrl && key == "space" {
            if ctrl && key != "space" {
                r.reorder(r.cursor, key == "up");
                cx.notify();
                return true;
            }
            match key {
                "up" => r.cursor = r.cursor.saturating_sub(1),
                "down" => r.cursor = (r.cursor + 1).min(r.entries.len() - 1),
                _ => {
                    let e = &mut r.entries[r.cursor];
                    e.selected = !e.selected;
                }
            }
            r.scroll
                .scroll_to_item(r.cursor, gpui::ScrollStrategy::Nearest);
            cx.notify();
        } else {
            return false;
        }
        true
    }

    pub(super) fn close_runner(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(r) = &mut self.runner {
            if r.confirming {
                return;
            }
            if r.plugins.open {
                r.plugins.open = false;
                r.message = None;
                focus(&r.settings[0], w, cx);
                return cx.notify();
            }
            if r.job.is_some() {
                if let Some(report) = &mut r.report {
                    report.live = None;
                }
                r.visible = false;
            } else {
                self.runner = None;
            }
        }
        w.focus(&self.root, cx);
        cx.notify();
    }
    pub(super) fn open_runner(&mut self, folder: Option<Uuid>, w: &mut Window, cx: &mut Cx) {
        self.open_with_rpc(folder, None, w, cx)
    }
    pub(super) fn open_with_rpc(
        &mut self,
        folder: Option<Uuid>,
        rpc: Option<RpcCall>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if let Some(r) = &mut self.runner {
            r.visible = true;
            w.focus(&self.root, cx);
            cx.notify();
            return;
        }
        fn collect(
            nodes: &[Collection],
            parent: &str,
            inside: bool,
            folder: Option<Uuid>,
            requests: &mut Vec<(Uuid, String, bool, bool)>,
            paths: &mut HashMap<Uuid, (String, bool)>,
        ) {
            for node in nodes {
                let inside = inside || Some(node.id) == folder;
                let path = format!("{parent}{} / ", node.name);
                paths.insert(node.id, (path.clone(), inside));
                for req in &node.requests {
                    requests.push((
                        req.id,
                        format!("{}  {path}{}", method(&req.method), req.name),
                        inside,
                        req.method.is_stream(),
                    ));
                }
                collect(&node.collections, &path, inside, folder, requests, paths);
            }
        }
        let mut paths = HashMap::new();
        let mut items = Vec::new();
        collect(
            &self.ws().collections,
            "",
            false,
            folder,
            &mut items,
            &mut paths,
        );
        let mut open: HashMap<_, _> = self.tabs.iter().map(|t| (t.id, t)).collect();
        let mut entries = Vec::new();
        let mut add = |id, label, inside| {
            entries.push(Entry {
                rpc: None,
                id,
                label,
                step: scenario::Step {
                    javascript: self
                        .desktop
                        .runner_scripts
                        .get(&id)
                        .cloned()
                        .unwrap_or_default(),
                    ..Default::default()
                },
                selected: if folder.is_some() {
                    inside
                } else {
                    Some(id) == self.active
                },
                delay: None,
            })
        };
        for (id, label, inside, stream) in items {
            if let Some(t) = open.remove(&id) {
                if !t.method.is_stream() {
                    let (path, in_folder) = t
                        .folder
                        .and_then(|id| paths.get(&id))
                        .cloned()
                        .unwrap_or_default();
                    add(
                        id,
                        format!("{}  {path}{}", method(&t.method), read(&t.name, cx)),
                        in_folder,
                    );
                }
            } else if !stream {
                add(id, label, inside);
            }
        }
        for t in &self.tabs {
            if open.contains_key(&t.id) && !t.method.is_stream() {
                let (path, inside) = t
                    .folder
                    .and_then(|id| paths.get(&id))
                    .cloned()
                    .unwrap_or_default();
                add(
                    t.id,
                    format!("{}  {path}{}", method(&t.method), read(&t.name, cx)),
                    inside,
                );
            }
        }
        let stream = rpc
            .as_ref()
            .and_then(|call| rpc::Controls::new(call, w, cx));
        if let Some(call) = rpc {
            for entry in &mut entries {
                entry.selected = false;
            }
            entries.insert(
                0,
                Entry {
                    label: format!("gRPC  {}", call.method),
                    rpc: Some(Arc::new(call)),
                    id: Uuid::new_v4(),
                    selected: true,
                    step: scenario::Step::default(),
                    delay: None,
                },
            );
        }
        if entries.is_empty() {
            return self.note(
                tr("Open or save an HTTP request first").to_owned(),
                true,
                cx,
            );
        }
        let settings = [
            field("1", "1", false, w, cx),
            field("1", "1", false, w, cx),
            field("0", "0", false, w, cx),
            field(&self.timeout.to_string(), "30", false, w, cx),
            field("200-399", "201, 2xx, 200-399", false, w, cx),
            field("", "application/json", false, w, cx),
        ];
        focus(&settings[0], w, cx);
        let cursor = entries.iter().position(|e| e.selected).unwrap_or_default();
        let scroll = gpui::UniformListScrollHandle::new();
        scroll.scroll_to_item(cursor, gpui::ScrollStrategy::Nearest);
        self.runner = Some(Runner {
            plugins: plugins::Library::default(),
            cursor,
            scroll,
            visible: true,
            confirming: false,
            entries,
            preset: folder.unwrap_or(self.ws().id),
            stream,
            scenario_name: field("", tr("Scenario name"), false, w, cx),
            editor: None,
            settings,
            dataset: dataset::Picker::default(),
            stop_on_error: false,
            job: None,
            report: None,
            message: None,
        });
        cx.notify();
    }

    fn plan(&self, runner: &Runner, cx: &App) -> Result<Plan, &'static str> {
        let [iterations, parallel, interval, limit, status, media] = &runner.settings;
        let mut checks = insomnia_plugin_host::Checks::http(&read(status, cx), &read(media, cx))?;
        runner.plugins.register(&mut checks);
        let iterations = number(iterations, 1, 10_000, "Iterations must be 1–10,000", cx)? as usize;
        let parallel = number(parallel, 1, 32, "Concurrency must be 1–32", cx)? as usize;
        let interval = delay(interval, cx)?;
        let timeout = Duration::from_secs(number(limit, 1, 3600, "Timeout must be 1–3600 s", cx)?);
        let chained = scenario::validate_steps(&runner.entries, parallel)?;
        let mut env = self.environment().cloned();
        let selected = runner.entries.iter().filter(|item| item.selected);
        let count = selected.clone().count();
        let order = order(count, iterations.saturating_mul(runner.dataset.len()))?;
        let inputs = runner.dataset.inputs(count, iterations, cx)?;
        fn index<'a>(nodes: &'a [Collection], saved: &mut HashMap<Uuid, (Uuid, &'a Request)>) {
            for node in nodes {
                saved.extend(node.requests.iter().map(|req| (req.id, (node.id, req))));
                index(&node.collections, saved);
            }
        }
        let mut saved = HashMap::new();
        index(&self.ws().collections, &mut saved);
        let open: HashMap<_, _> = self.tabs.iter().map(|t| (t.id, t)).collect();
        let mut targets = Vec::new();
        for entry in selected {
            let id = entry.id;
            if let Some(call) = &entry.rpc {
                if entry.step.status.is_some()
                    || !entry.step.header.is_empty()
                    || entry.step.chained()
                    || !entry.step.rules.actions.empty()
                    || inputs.is_some()
                {
                    return Err("Use JSON checks, scripts or time limits with gRPC");
                }
                let mut request = transfer::blank();
                let mut call = call.clone();
                if let Some(inputs) = &runner.stream {
                    Arc::make_mut(&mut call).sequence = inputs.sequence(cx)?;
                }
                request.name = call.method.clone();
                request.url = call.address.clone();
                targets.push(Target {
                    rpc: Some(call),
                    request,
                    step: entry.step.clone(),
                    delay: entry
                        .delay
                        .as_ref()
                        .map(|d| delay(d, cx))
                        .transpose()?
                        .unwrap_or_default(),
                    ..Default::default()
                });
                continue;
            }
            let request = if let Some(t) = open.get(&id) {
                self.effective(t, cx)
            } else {
                if self.ws().unloaded.contains(&id) {
                    return Err("Request unavailable");
                }
                let (folder, req) = saved.get(&id).copied().ok_or("Request unavailable")?;
                self.with_defaults(req.clone(), Some(folder))
            };
            if request.method.is_stream() || request.url.trim().is_empty() {
                return Err("Check selected HTTP request URLs");
            }
            if let Some(env) = &mut env {
                for name in entry.step.outputs() {
                    env.variables.remove(name);
                }
            }
            targets.push(Target {
                rpc: None,
                step: entry.step.clone(),
                options: self.request_profile(
                    &request,
                    open.get(&id)
                        .and_then(|t| t.folder)
                        .or_else(|| saved.get(&id).map(|p| p.0)),
                )?,
                request,
                delay: entry
                    .delay
                    .as_ref()
                    .map(|f| delay(f, cx))
                    .transpose()?
                    .unwrap_or_default(),
            });
        }
        javascript::enabled(&targets, env.as_ref())?;
        if targets.iter().any(|t| !t.step.rules.actions.empty()) {
            for item in &targets {
                scenario::actions::destination(&item.request)?;
            }
        }
        if inputs.is_some() {
            for item in &targets {
                data::check_destination(&item.request)?;
            }
        }
        Ok(Plan {
            profile: Arc::new(javascript::Profile {
                writes: targets.iter().any(|t| {
                    !matches!(
                        t.request.method,
                        SomniaMethod::Get | SomniaMethod::Head | SomniaMethod::Options
                    )
                }),
                ..javascript::Profile::from_collection(env.as_ref())
            }),
            checks: Arc::new(checks),
            workspace: self.ws().id,
            env,
            chained,
            targets: Arc::new(targets),
            order: order.into(),
            inputs,
            parallel,
            interval,
            timeout,
            stop_on_error: chained || runner.stop_on_error,
        })
    }

    // Saving and starting both validate the plan against full request bodies.
    fn ensure_runner_selection(
        &mut self,
        resume: impl FnOnce(&mut Self, &mut Window, &mut Cx) + 'static,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        let Some(r) = &self.runner else { return false };
        let ids: Vec<_> = r
            .entries
            .iter()
            .filter(|e| e.selected && self.ws().unloaded.contains(&e.id))
            .map(|e| e.id)
            .collect();
        if ids.is_empty() {
            return true;
        }
        let panel = r.settings[0].clone();
        let name = read(&r.scenario_name, cx);
        let selected: Vec<_> = r
            .entries
            .iter()
            .filter(|e| e.selected)
            .map(|e| e.id)
            .collect();
        self.fetch_details(
            ids,
            move |v, w, cx| {
                if let Some(r) = &v.runner
                    && r.visible
                    && !v.runner_busy()
                    && r.report.is_none()
                    && r.editor.is_none()
                    && !r.plugins.open
                    && r.settings[0] == panel
                    && read(&r.scenario_name, cx) == name
                    && r.entries
                        .iter()
                        .filter(|e| e.selected)
                        .map(|e| e.id)
                        .eq(selected)
                {
                    resume(v, w, cx);
                }
            },
            w,
            cx,
        );
        false
    }

    pub(super) fn start_runner(&mut self, retry: bool, w: &mut Window, cx: &mut Cx) {
        let Some(r) = &self.runner else { return };
        if self.runner_busy() || !r.visible || r.plugins.open {
            return;
        }
        if r.editor.is_some() {
            return;
        }
        if self.writing {
            self.runner.as_mut().unwrap().message = Some(tr("Save in progress").into());
            return cx.notify();
        }
        if !retry
            && r.report.is_none()
            && !self.ensure_runner_selection(|v, w, cx| v.start_runner(false, w, cx), w, cx)
        {
            return;
        }
        let Some(r) = &self.runner else { return };
        let plan = if let Some(report) = &r.report {
            if !retry {
                return;
            }
            let mut plan = (*report.plan).clone();
            if plan.chained {
                self.runner.as_mut().unwrap().message =
                    Some(tr("Review the full scenario before running it again").into());
                return cx.notify();
            }
            if plan.env.as_ref().map(|e| e.id) != self.scope().1 {
                self.runner.as_mut().unwrap().message =
                    Some(tr("Restore the original environment to retry").into());
                return cx.notify();
            }
            let mut failed: Vec<_> = report
                .rows
                .iter()
                .filter(|row| !row.record.success)
                .collect();
            failed.sort_unstable_by_key(|row| row.record.number);
            if let Some(inputs) = &mut plan.inputs {
                Arc::make_mut(inputs).retry(failed.iter().map(|row| row.record.number));
            }
            plan.order = failed.iter().map(|row| row.record.target).collect();
            if plan.order.is_empty() {
                return;
            }
            plan
        } else {
            match self.plan(r, cx) {
                Ok(plan) => plan,
                Err(e) => {
                    self.runner.as_mut().unwrap().message = Some(tr(e).into());
                    return cx.notify();
                }
            }
        };
        let writes = plan
            .order
            .iter()
            .filter(|&&i| {
                plan.targets[i].rpc.is_some()
                    || !matches!(
                        plan.targets[i].request.method,
                        SomniaMethod::Get | SomniaMethod::Head | SomniaMethod::Options
                    )
            })
            .count();
        let actions = plan
            .targets
            .iter()
            .filter(|t| !t.step.rules.actions.empty())
            .count();
        let js = plan.targets.iter().find(|t| !t.step.javascript.empty());
        let prod = self.is_production();
        if writes > 0 || prod || actions > 0 || js.is_some() {
            let detail = format!(
                "{}\n{} HTTP, {} gRPC, {} {}\n{} {}",
                plan.env
                    .as_ref()
                    .map_or_else(|| tr("No environment"), |e| e.name.as_str()),
                plan.order
                    .iter()
                    .filter(|&&i| plan.targets[i].rpc.is_none())
                    .count(),
                plan.order
                    .iter()
                    .filter(|&&i| plan.targets[i].rpc.is_some())
                    .count(),
                writes,
                tr("potential writes"),
                actions,
                tr("steps with temporary variable actions")
            );
            let detail = if let Some(item) = js {
                let host = javascript::origin(&item.request, plan.env.as_ref()).unwrap_or_default();
                format!(
                    "{detail}\n{}\n{host}",
                    tr(
                        "JavaScript can read request credentials, enabled variables, metadata and responses and send additional requests to this server. Selecting a write also allows script writes. Run only trusted scripts."
                    )
                )
            } else {
                detail
            };
            let prompt = w.prompt(
                PromptLevel::Warning,
                tr(if prod {
                    "Run against production?"
                } else if js.is_some() {
                    "Allow JavaScript for this run?"
                } else if actions > 0 {
                    "Allow step actions for this run?"
                } else {
                    "Run requests that may change data?"
                }),
                Some(&detail),
                &[tr("Cancel"), tr("Run")],
                cx,
            );
            self.runner.as_mut().unwrap().confirming = true;
            cx.spawn_in(w, async move |this, cx| {
                let ok = matches!(prompt.await, Ok(1));
                let _ = this.update_in(cx, |v, w, cx| {
                    let Some(r) = &mut v.runner else { return };
                    r.confirming = false;
                    if ok {
                        v.launch(plan, w, cx)
                    } else {
                        cx.notify()
                    }
                });
            })
            .detach();
        } else {
            self.launch(plan, w, cx);
        }
    }

    fn launch(&mut self, plan: Plan, w: &mut Window, cx: &mut Cx) {
        self.defer_restart();
        self.repeat = None;
        w.focus(&self.root, cx);
        let r = self.runner.as_mut().unwrap();
        let (pause, paused) = watch::channel(false);
        let (tx, rx) = mpsc::channel(128);
        let (updates, mut batches) = mpsc::channel(1);
        let collector = tokio::spawn(engine::collect(rx, updates));
        let plan = Arc::new(plan);
        let job = tokio::spawn(engine::run(self.services.clone(), plan.clone(), paused, tx));
        r.job = Some(Job {
            pause,
            abort: job.abort_handle(),
        });
        r.report = Some(Report {
            plan,
            rows: Vec::new(),
            timings: Vec::new(),
            extra: 0,
            elapsed: Duration::ZERO,
            summary: String::new(),
            failed: 0,
            stopped: false,
            selected: None,
            detail: None,
            show_html: false,
            live: None,
        });
        r.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            while let Some(mut batch) = batches.recv().await {
                if this
                    .update(cx, |v, cx| {
                        if let Some(report) = v.runner.as_mut().and_then(|r| r.report.as_mut()) {
                            report.failed += batch.iter().filter(|row| !row.record.success).count();
                            report.timings.extend(
                                batch
                                    .iter()
                                    .filter(|row| !row.record.skipped())
                                    .map(|row| row.record.elapsed_ms),
                            );
                            report.extra = batch.last().unwrap().extra;
                            report.elapsed = batch.last().unwrap().finished;
                            report.rows.append(&mut batch);
                            report.summary = report.stats();
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = match collector.await {
                Ok(()) => job.await,
                Err(e) => {
                    job.abort();
                    Err(e)
                }
            };
            let _ = this.update(cx, |v, cx| {
                if let Some(r) = &mut v.runner {
                    r.job = None;
                    if let Some(report) = &mut r.report {
                        report.stopped = report.rows.len() < report.plan.order.len() + report.extra;
                    }
                    match result {
                        Err(e) if !e.is_cancelled() => {
                            r.message = Some(tr("Worker interrupted").into())
                        }
                        Ok(Err(e)) => r.message = Some(tr(e).into()),
                        _ => {}
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn run_in_rounds_and_reject_invalid_totals() {
        assert_eq!(order(3, 2).unwrap(), [0, 1, 2, 0, 1, 2]);
        assert_eq!(order(1, 15).unwrap(), [0; 15]);
        assert!(order(0, 1).is_err());
        assert!(order(2, 5001).is_err());
        assert!(order(1, 0).is_err());
    }
}
