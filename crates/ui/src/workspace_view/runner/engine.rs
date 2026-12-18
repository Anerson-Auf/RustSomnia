use super::*;
use crate::bridge::Transport;
use std::sync::Arc;
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
    time::{Instant, sleep_until, timeout},
};

#[derive(Default)]
pub(super) struct Target {
    pub rpc: Option<Arc<RpcCall>>,
    pub step: scenario::Step,
    pub request: Request,
    pub options: Option<Transport>,
    pub delay: Duration,
}

#[derive(Clone, Default)]
pub(super) struct Plan {
    pub profile: Arc<javascript::Profile>,
    pub checks: Arc<insomnia_plugin_host::Checks>,
    pub workspace: Uuid,
    pub env: Option<Environment>,
    pub chained: bool,
    pub targets: Arc<Vec<Target>>,
    pub order: Arc<[usize]>,
    pub inputs: Option<Arc<data::Inputs>>,
    pub parallel: usize,
    pub interval: Duration,
    pub timeout: Duration,
    pub stop_on_error: bool,
}

#[derive(Clone, Default, serde::Serialize)]
pub(super) struct Record {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<rpc::StreamStats>,
    pub number: usize,
    pub target: usize,
    pub status: Option<u16>,
    pub elapsed_ms: u64,
    pub bytes: u64,
    #[serde(skip)]
    pub issue: Option<&'static str>,
    pub success: bool,
}

impl Record {
    pub(super) fn skipped(&self) -> bool {
        self.success && self.issue == Some("Skipped")
    }
}

#[derive(Default)]
pub(super) struct Outcome {
    pub next: Option<usize>,
    pub extra: usize,
    pub failure: Option<insomnia_plugin_host::Failure>,
    pub record: Record,
    pub preview: Option<String>,
    pub html: Option<String>,
    pub interactive: Option<String>,
    pub finished: Duration,
}

fn skipped(index: usize, target: usize, extra: usize, finished: Duration) -> Outcome {
    Outcome {
        record: Record {
            number: index + 1 + extra,
            target,
            issue: Some("Skipped"),
            success: true,
            ..Default::default()
        },
        extra,
        finished,
        ..Default::default()
    }
}

const PREVIEW_SIZE: usize = 32 * 1024;
const PREVIEW_BUDGET: usize = 8 * 1024 * 1024;

pub(super) fn preview(response: &ExecutionResponse) -> String {
    let n = response.body.len().min(PREVIEW_SIZE);
    let mut body = String::from_utf8_lossy(&response.body[..n]).into_owned();
    if response.body_size > n as u64 || response.full_body.is_some() {
        body.push_str("\n… [partial response]");
    }
    body
}

async fn execute(
    services: SharedServices,
    plan: Arc<Plan>,
    index: usize,
    outputs: Arc<scenario::Outputs>,
) -> Outcome {
    let target = plan.order[index];
    let item = &plan.targets[target];
    let mut env = outputs.environment(&plan, index);
    if item.step.rules.actions.before() {
        item.step
            .rules
            .actions
            .prepare(env.get_or_insert_with(|| Environment::new("Runner")));
    }
    let scripts = &item.step.javascript;
    let mut js = javascript::Run {
        grpc: item
            .rpc
            .as_ref()
            .filter(|_| !scripts.empty())
            .map(|r| r.script_context()),
        services: Some(services.clone()),
        state: outputs.script_state(),
        ..Default::default()
    };
    let mut request = item.request.clone();
    if let Err(issue) = js
        .phase(&scripts.before, index, &plan, &mut request, &mut env, None)
        .await
    {
        return Outcome {
            record: Record {
                number: index + 1,
                target,
                issue: Some(issue),
                ..Default::default()
            },
            ..Default::default()
        };
    }
    if js.skip {
        let mut out = skipped(index, target, 0, Duration::ZERO);
        if let Err(issue) = outputs.publish(js.changes) {
            out.record.issue = Some(issue);
            out.record.success = false;
        } else {
            outputs.save_state(js.state);
        }
        return out;
    }
    let mut after = (!scripts.after.trim().is_empty()).then(|| (request.clone(), env.clone()));
    let expected = item.step.expected_variable(env.as_ref());
    if let Some(rpc) = &item.rpc {
        let hooks = (!scripts.empty()).then_some(super::rpc::Hooks {
            plan: &plan,
            index,
            request: &mut request,
            env: &mut env,
            js: &mut js,
        });
        let mut out = rpc.execute(&plan, index, expected.as_deref(), hooks).await;
        if out.record.success {
            if let Err(issue) = outputs.publish(js.changes) {
                out.record.success = false;
                out.record.issue = Some(issue);
            } else {
                outputs.save_state(js.state);
                out.next = js.next;
                out.html = js.html;
                out.interactive = js.interactive;
                if js.visualizer.is_some() {
                    out.preview = js.visualizer;
                }
            }
        }
        return out;
    }
    let start = Instant::now();
    let result = timeout(
        plan.timeout,
        services.execute_request(
            plan.workspace,
            request,
            env,
            item.options.clone(),
            crate::bridge::ResponseCapture::Preview(item.step.capture_bytes(PREVIEW_SIZE)),
        ),
    )
    .await;
    let elapsed_ms = start.elapsed().as_millis() as u64;
    let rule = match &result {
        Ok(Ok(response)) => {
            let result = if let Some((req, vars)) = &mut after {
                js.phase(
                    &scripts.after,
                    index,
                    &plan,
                    req,
                    vars,
                    Some((response, elapsed_ms)),
                )
                .await
            } else {
                Ok(())
            };
            result.and_then(|_| item.step.check(response, elapsed_ms, expected.as_deref()))
        }
        _ => Ok(Vec::new()),
    };
    let (status, bytes, body, failure) = match result {
        Ok(Ok(response)) => {
            let content_type = response
                .headers
                .iter()
                .find(|h| h.name.eq_ignore_ascii_case("content-type"))
                .map(|h| h.value.as_str());
            let failure = plan.checks.evaluate(response.status, content_type);
            (
                Some(response.status),
                response.body_size,
                preview(&response),
                failure,
            )
        }
        Ok(Err(e)) => (None, 0, e.to_string().chars().take(2048).collect(), None),
        Err(_) => (
            None,
            0,
            format!("Timeout {} s", plan.timeout.as_secs()),
            None,
        ),
    };
    let issue = match rule {
        Ok(values) if failure.is_none() && status.is_some() => {
            if let Err(issue) = outputs.publish(js.changes) {
                Some(issue)
            } else {
                outputs.save_state(js.state);
                for (key, value) in values {
                    outputs.put(&key, value);
                }
                None
            }
        }
        Err(msg) => Some(msg),
        _ => None,
    };
    Outcome {
        record: Record {
            number: index + 1,
            target,
            status,
            elapsed_ms,
            bytes,
            stream: None,
            issue,
            success: status.is_some() && failure.is_none() && issue.is_none(),
        },
        failure,
        next: js.next,
        extra: 0,
        preview: Some(js.visualizer.unwrap_or(body)),
        html: js.html,
        interactive: js.interactive,
        finished: Duration::ZERO,
    }
}

// One clock for the entire queue. A full worker pool can already have
// satisfied the start interval; the per-item wait always starts at a free slot.
fn deadline(free: Instant, last: Option<Instant>, gap: Duration, before: Duration) -> Instant {
    last.map_or(free, |t| free.max(t + gap)) + before
}

pub(super) async fn run(
    services: SharedServices,
    plan: Arc<Plan>,
    paused: watch::Receiver<bool>,
    tx: mpsc::Sender<Outcome>,
) -> Result<(), &'static str> {
    javascript::preflight(&plan).await?;
    let outputs = Arc::new(scenario::Outputs::new());
    let scripted = plan.targets.iter().any(|t| !t.step.javascript.empty())
        && javascript::sandbox::installed()?.is_some();
    let mut temporary = None::<(usize, SharedServices)>;
    schedule(&plan, paused, tx, |index| {
        let session = if scripted {
            // Scripted steps are sequential. A backward jump stays in the same iteration.
            let round = index / plan.targets.len();
            match &temporary {
                Some((n, http)) if *n == round => http.clone(),
                _ => {
                    let http = services.temporary_http();
                    temporary = Some((round, http.clone()));
                    http
                }
            }
        } else {
            services.clone()
        };
        execute(session, plan.clone(), index, outputs.clone())
    })
    .await
}

// Keep receiving while the UI is between frames. The plan caps the number of
// outcomes and the scheduler accounts for all retained previews before sending.
pub(super) async fn collect(mut rx: mpsc::Receiver<Outcome>, updates: mpsc::Sender<Vec<Outcome>>) {
    let mut batch = Vec::new();
    let mut next = Instant::now();
    loop {
        tokio::select! {
            biased;
            _=updates.closed()=>return,
            _=sleep_until(next),if !batch.is_empty()=>{
                if let Ok(permit)=updates.try_reserve(){
                    permit.send(std::mem::take(&mut batch));
                }
                next=Instant::now()+Duration::from_millis(32);
            }
            count=rx.recv_many(&mut batch,256)=>{
                if count==0{
                    if !batch.is_empty(){let _=updates.send(batch).await;}
                    return;
                }
            }
        }
    }
}

async fn schedule<F>(
    plan: &Plan,
    mut paused: watch::Receiver<bool>,
    tx: mpsc::Sender<Outcome>,
    mut dispatch: impl FnMut(usize) -> F,
) -> Result<(), &'static str>
where
    F: std::future::Future<Output = Outcome> + Send + 'static,
{
    let mut workers = JoinSet::<Outcome>::new();
    let started = Instant::now();
    let mut next = 0;
    let mut last = None;
    let mut ready = None;
    let mut budget = PREVIEW_BUDGET;
    let mut halted = false;
    let mut extra = 0;
    let allowance = 100.min(10_000usize.saturating_sub(plan.order.len()));
    loop {
        let queued = !halted && next < plan.order.len();
        if !queued && workers.is_empty() {
            return Ok(());
        }
        let can_start = queued && workers.len() < plan.parallel && !*paused.borrow_and_update();
        let now = Instant::now();
        if can_start && ready.is_none() {
            let item = &plan.targets[plan.order[next]];
            ready = Some(deadline(now, last, plan.interval, item.delay));
        }
        tokio::select! {
            biased;
            changed = paused.changed() => {
                if changed.is_err() { return Ok(()); }
            }
            Some(result) = workers.join_next(), if !workers.is_empty() => {
                let mut out = result.map_err(|_| "Worker interrupted")?;
                let mut jump = None;
                if plan.parallel == 1 && out.record.success && let Some(to) = out.next {
                    if to < next && extra + (next-to) > allowance {
                        out.record.success = false;
                        out.record.issue = Some("Postman loop limit exceeded");
                    } else {
                        jump = Some(to);
                    }
                }
                out.record.number += extra;
                out.extra = extra;
                halted |= plan.stop_on_error && !out.record.success;
                for slot in [&mut out.preview, &mut out.html, &mut out.interactive] {
                    if let Some(text) = slot {
                        if text.len() <= budget {
                            budget -= text.len();
                        } else {
                            *slot = None;
                        }
                    }
                }
                out.finished=started.elapsed();
                if tx.send(out).await.is_err() { return Ok(()); }
                if let Some(to)=jump {
                    // Forward jumps still produce a report row for each omitted request.
                    for i in next..to {
                        if tx.send(skipped(i,plan.order[i],extra,started.elapsed())).await.is_err(){return Ok(())}
                    }
                    extra += next.saturating_sub(to);
                    next=to;
                }
            }
            _ = async {
                if let Some(at) = ready && at > now { sleep_until(at).await; }
            }, if can_start => {
                workers.spawn(dispatch(next));
                next += 1;
                last = Some(Instant::now());
                ready = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan(parallel: usize) -> Plan {
        Plan {
            profile: Default::default(),
            checks: Arc::new(insomnia_plugin_host::Checks::http("200-399", "").unwrap()),
            workspace: Uuid::nil(),
            env: None,
            chained: false,
            targets: Arc::new(vec![Target {
                rpc: None,
                step: scenario::Step::default(),
                request: transfer::blank(),
                options: None,
                delay: Duration::ZERO,
            }]),
            order: vec![0; 15].into(),
            inputs: None,
            parallel,
            interval: Duration::ZERO,
            timeout: Duration::from_secs(1),
            stop_on_error: true,
        }
    }

    #[test]
    fn rows_and_captures_share_one_isolated_request_environment() {
        let mut p = plan(1);
        p.chained = true;
        Arc::get_mut(&mut p.targets)
            .unwrap()
            .push(Target::default());
        let table = Arc::new(data::Table {
            columns: vec!["id".into()],
            rows: vec![vec!["one".into()], vec!["two".into()]],
        });
        p.inputs = Some(Arc::new(
            data::Inputs::new(table, vec!["id".into()], 2, 1).unwrap(),
        ));
        p.env = Some(Environment::new("base"));
        let out = scenario::Outputs::new();
        let a = out.environment(&p, 0).unwrap();
        out.put("code", "42".into());
        let b = out.environment(&p, 1).unwrap();
        let c = out.environment(&p, 2).unwrap();
        assert_eq!(a.variables["row.id"].value, "one");
        assert_eq!(b.variables["row.id"].value, "one");
        assert_eq!(b.variables["code"].value, "42");
        assert!(b.variables.values().all(|v| v.secret));
        assert_eq!(c.variables["row.id"].value, "two");
        assert!(!c.variables.contains_key("code"));
        assert!(p.env.unwrap().variables.is_empty());
    }
    #[test]
    fn outputs_are_private_to_one_round_and_retry() {
        let mut p = plan(1);
        p.chained = true;
        let ts = Arc::get_mut(&mut p.targets).unwrap();
        ts.push(Target {
            rpc: None,
            step: scenario::Step::default(),
            request: transfer::blank(),
            options: None,
            delay: Duration::ZERO,
        });
        let vars = scenario::Outputs::new();
        let first = vars.environment(&p, 0).unwrap();
        assert!(first.variables.is_empty());
        vars.put("id", "42".into());
        let second = vars.environment(&p, 1).unwrap();
        assert_eq!(second.id, first.id);
        assert!(second.variables["id"].secret);
        assert_eq!(second.variables["id"].value, "42");
        assert!(
            scenario::Outputs::new()
                .environment(&p, 0)
                .unwrap()
                .variables
                .is_empty()
        );
        assert!(vars.environment(&p, 2).unwrap().variables.is_empty());
        assert!(p.env.is_none());
    }

    fn result(index: usize, success: bool) -> Outcome {
        Outcome {
            next: None,
            extra: 0,
            failure: None,
            record: Record {
                number: index + 1,
                target: 0,
                status: None,
                elapsed_ms: 1,
                bytes: 0,
                stream: None,
                issue: None,
                success,
            },
            preview: None,
            html: None,
            interactive: None,
            finished: Duration::ZERO,
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn sequential_failure_stops_remaining_starts() {
        let (_control, paused) = watch::channel(false);
        let (tx, mut rx) = mpsc::channel(15);
        schedule(&plan(1), paused, tx, |i| async move { result(i, i != 2) })
            .await
            .unwrap();
        assert_eq!(rx.len(), 3);
        for n in 1..=3 {
            assert_eq!(rx.recv().await.unwrap().record.number, n);
        }
    }

    #[tokio::test(flavor = "current_thread")]
    async fn paused_queue_resumes_and_obeys_worker_limit() {
        use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
        let (control, paused) = watch::channel(true);
        let (tx, rx) = mpsc::channel(15);
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let counter = active.clone();
        let highest = peak.clone();
        let job = tokio::spawn(async move {
            schedule(&plan(3), paused, tx, move |i| {
                let active = counter.clone();
                let peak = highest.clone();
                peak.fetch_max(active.fetch_add(1, SeqCst) + 1, SeqCst);
                async move {
                    tokio::task::yield_now().await;
                    active.fetch_sub(1, SeqCst);
                    result(i, true)
                }
            })
            .await
        });
        tokio::task::yield_now().await;
        assert_eq!(peak.load(SeqCst), 0);
        control.send(false).unwrap();
        timeout(Duration::from_secs(2), job)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert_eq!(peak.load(SeqCst), 3);
        assert_eq!(active.load(SeqCst), 0);
        assert_eq!(rx.len(), 15);
    }

    #[test]
    fn spacing_and_custom_waits() {
        let start = Instant::now();
        let gap = Duration::from_millis(250);
        let before = Duration::from_millis(50);
        assert_eq!(deadline(start, None, gap, before), start + before);
        assert_eq!(
            deadline(start, Some(start), gap, before),
            start + gap + before
        );
        let free = start + Duration::from_secs(2);
        assert_eq!(deadline(free, Some(start), gap, before), free + before);
        assert_eq!(
            deadline(start, Some(start), Duration::ZERO, Duration::ZERO),
            start
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn a_blocked_view_cannot_stall_the_scheduler_or_lose_the_last_batch() {
        let (_control, paused) = watch::channel(false);
        let (tx, rx) = mpsc::channel(128);
        let (updates, mut batches) = mpsc::channel(1);
        let collector = tokio::spawn(collect(rx, updates));
        let mut p = plan(32);
        p.order = std::iter::repeat_n(0, 10_000).collect();
        let mut rows = Vec::new();
        timeout(
            Duration::from_secs(5),
            schedule(&p, paused, tx, |i| async move { result(i, true) }),
        )
        .await
        .unwrap()
        .unwrap();
        while let Some(mut batch) = batches.recv().await {
            assert!(!batch.is_empty());
            rows.append(&mut batch);
        }
        collector.await.unwrap();
        assert_eq!(rows.len(), 10_000);
        assert!(
            rows.windows(2)
                .all(|pair| pair[0].finished <= pair[1].finished)
        );
        rows.sort_unstable_by_key(|row| row.record.number);
        assert!(
            rows.iter()
                .enumerate()
                .all(|(i, row)| row.record.number == i + 1)
        );
    }

    #[tokio::test(flavor = "current_thread")]
    async fn pause_can_publish_partial_results_and_cancellation_flushes_the_tail() {
        let (tx, rx) = mpsc::channel(128);
        let (updates, mut batches) = mpsc::channel(1);
        let collector = tokio::spawn(collect(rx, updates));
        tx.send(result(0, true)).await.unwrap();
        let first = timeout(Duration::from_secs(2), batches.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(first.len(), 1);
        tx.send(result(1, false)).await.unwrap();
        drop(tx);
        assert!(!batches.recv().await.unwrap()[0].record.success);
        assert!(batches.recv().await.is_none());
        collector.await.unwrap();
    }

    #[tokio::test]
    async fn repeated_jump_stops_at_the_extra_step_budget() {
        let p = plan(1);
        let (_control, paused) = watch::channel(false);
        let (tx, mut rx) = mpsc::channel(128);
        schedule(&p, paused, tx, |i| async move {
            Outcome {
                next: Some(0),
                ..result(i, true)
            }
        })
        .await
        .unwrap();
        for n in 1..=101 {
            let out = rx.recv().await.unwrap();
            assert_eq!(out.record.number, n);
            assert_eq!(out.record.success, n <= 100);
        }
        assert!(rx.recv().await.is_none());
    }
}
