mod engine;
mod report;
mod view;
use super::*;
use engine::{Outcome, Plan, Target};
use std::{collections::HashMap, sync::Arc, time::Instant};
use tokio::sync::{mpsc, watch};

struct Entry {
    id: Uuid,
    label: String,
    selected: bool,
    delay: Option<Field>,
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
    started: Instant,
    elapsed: Duration,
    stopped: bool,
    selected: Option<usize>,
    detail: Option<Code>,
}

pub(super) struct Runner {
    visible: bool,
    confirming: bool,
    entries: Vec<Entry>,
    cursor: usize,
    scroll: gpui::UniformListScrollHandle,
    settings: [Field; 6],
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
            return format!("Runner · {}/{}", report.rows.len(), report.plan.order.len());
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
        if key == "escape" {
            self.close_runner(w, cx);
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
            if r.job.is_some() {
                r.visible = false;
            } else {
                self.runner = None;
            }
        }
        w.focus(&self.root, cx);
        cx.notify();
    }
    pub(super) fn open_runner(&mut self, folder: Option<Uuid>, w: &mut Window, cx: &mut Cx) {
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
                id,
                label,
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
            cursor,
            scroll,
            visible: true,
            confirming: false,
            entries,
            settings,
            stop_on_error: false,
            job: None,
            report: None,
            message: None,
        });
        cx.notify();
    }

    fn plan(&self, runner: &Runner, cx: &App) -> Result<Plan, &'static str> {
        let [iterations, parallel, interval, limit, status, media] = &runner.settings;
        let checks = insomnia_plugin_host::Checks::http(&read(status, cx), &read(media, cx))?;
        let iterations = number(iterations, 1, 10_000, "Iterations must be 1–10,000", cx)? as usize;
        let parallel = number(parallel, 1, 32, "Concurrency must be 1–32", cx)? as usize;
        let interval = delay(interval, cx)?;
        let timeout = Duration::from_secs(number(limit, 1, 3600, "Timeout must be 1–3600 s", cx)?);
        let selected = runner.entries.iter().filter(|item| item.selected);
        let order = order(selected.clone().count(), iterations)?;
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
            targets.push(Target {
                request,
                options: self.desktop.profiles.get(&self.profile_key(id)).cloned(),
                delay: entry
                    .delay
                    .as_ref()
                    .map(|f| delay(f, cx))
                    .transpose()?
                    .unwrap_or_default(),
            });
        }
        Ok(Plan {
            checks: Arc::new(checks),
            workspace: self.ws().id,
            env: self.environment().cloned(),
            targets: Arc::new(targets),
            order,
            parallel,
            interval,
            timeout,
            stop_on_error: runner.stop_on_error,
        })
    }

    pub(super) fn start_runner(&mut self, retry: bool, w: &mut Window, cx: &mut Cx) {
        let Some(r) = &self.runner else { return };
        if self.runner_busy() || !r.visible {
            return;
        }
        if self.writing {
            self.runner.as_mut().unwrap().message = Some(tr("Save in progress").into());
            return cx.notify();
        }
        if !retry && r.report.is_none() {
            let ids: Vec<_> = r
                .entries
                .iter()
                .filter(|e| e.selected && self.ws().unloaded.contains(&e.id))
                .map(|e| e.id)
                .collect();
            if !ids.is_empty() {
                let panel = r.settings[0].clone();
                let selected: Vec<_> = r
                    .entries
                    .iter()
                    .filter(|e| e.selected)
                    .map(|e| e.id)
                    .collect();
                return self.fetch_details(
                    ids,
                    move |v, w, cx| {
                        if let Some(r) = &v.runner
                            && r.visible
                            && r.settings[0] == panel
                            && r.entries
                                .iter()
                                .filter(|e| e.selected)
                                .map(|e| e.id)
                                .eq(selected)
                        {
                            v.start_runner(false, w, cx);
                        }
                    },
                    w,
                    cx,
                );
            }
        }
        let plan = if let Some(report) = &r.report {
            if !retry {
                return;
            }
            let mut plan = (*report.plan).clone();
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
                !matches!(
                    plan.targets[i].request.method,
                    SomniaMethod::Get | SomniaMethod::Head | SomniaMethod::Options
                )
            })
            .count();
        let prod = self.is_production();
        if writes > 0 || prod {
            let detail = format!(
                "{} · {} HTTP · {} {}",
                plan.env.as_ref().map_or("—", |e| e.name.as_str()),
                plan.order.len(),
                writes,
                tr("potential writes")
            );
            let prompt = w.prompt(
                PromptLevel::Warning,
                tr(if prod {
                    "Run against production?"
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
        let (tx, mut rx) = mpsc::channel(128);
        let plan = Arc::new(plan);
        let job = tokio::spawn(engine::run(self.services.clone(), plan.clone(), paused, tx));
        r.job = Some(Job {
            pause,
            abort: job.abort_handle(),
        });
        r.report = Some(Report {
            plan,
            rows: Vec::new(),
            started: Instant::now(),
            elapsed: Duration::ZERO,
            stopped: false,
            selected: None,
            detail: None,
        });
        r.message = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let mut batch = Vec::new();
            while rx.recv_many(&mut batch, 256).await != 0 {
                if this
                    .update(cx, |v, cx| {
                        if let Some(report) = v.runner.as_mut().and_then(|r| r.report.as_mut()) {
                            report.rows.append(&mut batch);
                            report.elapsed = report.started.elapsed();
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(32)).await;
            }
            let result = job.await;
            let _ = this.update(cx, |v, cx| {
                if let Some(r) = &mut v.runner {
                    r.job = None;
                    if let Some(report) = &mut r.report {
                        report.stopped = report.rows.len() < report.plan.order.len();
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
