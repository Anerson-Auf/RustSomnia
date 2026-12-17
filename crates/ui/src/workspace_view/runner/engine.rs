use super::*;
use crate::bridge::Transport;
use std::sync::Arc;
use tokio::{
    sync::{mpsc, watch},
    task::JoinSet,
    time::{Instant, sleep_until, timeout},
};

pub(super) struct Target {
    pub request: Request,
    pub options: Option<Transport>,
    pub delay: Duration,
}

#[derive(Clone)]
pub(super) struct Plan {
    pub checks: Arc<insomnia_plugin_host::Checks>,
    pub workspace: Uuid,
    pub env: Option<Environment>,
    pub targets: Arc<Vec<Target>>,
    pub order: Vec<usize>,
    pub parallel: usize,
    pub interval: Duration,
    pub timeout: Duration,
    pub stop_on_error: bool,
}

#[derive(Clone, serde::Serialize)]
pub(super) struct Record {
    pub number: usize,
    pub target: usize,
    pub status: Option<u16>,
    pub elapsed_ms: u64,
    pub bytes: u64,
    pub success: bool,
}

pub(super) struct Outcome {
    pub failure: Option<&'static str>,
    pub record: Record,
    pub preview: Option<String>,
    pub finished: Duration,
}

const PREVIEW_SIZE: usize = 32 * 1024;
const PREVIEW_BUDGET: usize = 8 * 1024 * 1024;

fn preview(response: &ExecutionResponse) -> String {
    let n = response.body.len().min(PREVIEW_SIZE);
    let mut body = String::from_utf8_lossy(&response.body[..n]).into_owned();
    if response.body_size > n as u64 || response.full_body.is_some() {
        body.push_str("\n… [partial response]");
    }
    body
}

async fn execute(services: SharedServices, plan: Arc<Plan>, index: usize) -> Outcome {
    let target = plan.order[index];
    let item = &plan.targets[target];
    let start = Instant::now();
    let result = timeout(
        plan.timeout,
        services.execute_request(
            plan.workspace,
            item.request.clone(),
            plan.env.clone(),
            item.options.clone(),
        ),
    )
    .await;
    let elapsed_ms = start.elapsed().as_millis() as u64;
    let (status, bytes, body, failure) = match result {
        Ok(Ok(response)) => {
            let content_type = response
                .headers
                .iter()
                .find(|h| h.name.eq_ignore_ascii_case("content-type"))
                .map(|h| h.value.as_str());
            let failure = plan.checks.failure(response.status, content_type);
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
    Outcome {
        record: Record {
            number: index + 1,
            target,
            status,
            elapsed_ms,
            bytes,
            success: status.is_some() && failure.is_none(),
        },
        failure,
        preview: Some(body),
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
    schedule(&plan, paused, tx, |index| {
        execute(services.clone(), plan.clone(), index)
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
    dispatch: impl Fn(usize) -> F,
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
                halted |= plan.stop_on_error && !out.record.success;
                if let Some(text) = &out.preview {
                    if text.len() <= budget {
                        budget -= text.len();
                    } else {
                        out.preview = None;
                    }
                }
                out.finished=started.elapsed();
                if tx.send(out).await.is_err() { return Ok(()); }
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
            checks: Arc::new(insomnia_plugin_host::Checks::http("200-399", "").unwrap()),
            workspace: Uuid::nil(),
            env: None,
            targets: Arc::new(vec![Target {
                request: transfer::blank(),
                options: None,
                delay: Duration::ZERO,
            }]),
            order: vec![0; 15],
            parallel,
            interval: Duration::ZERO,
            timeout: Duration::from_secs(1),
            stop_on_error: true,
        }
    }

    fn result(index: usize, success: bool) -> Outcome {
        Outcome {
            failure: None,
            record: Record {
                number: index + 1,
                target: 0,
                status: None,
                elapsed_ms: 1,
                bytes: 0,
                success,
            },
            preview: None,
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
}
