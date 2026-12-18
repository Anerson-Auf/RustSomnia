use rquickjs::{Context, Function, Promise, Runtime};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

const FLAG: &str = "--runner-js-worker";
const INPUT: usize = 8 * 1024 * 1024;
const OUTPUT: usize = 256 * 1024;
const INVALID: &str = "JavaScript failed or exceeded its limits";

fn evaluate(input: &str, sdk: Option<String>) -> Option<String> {
    use std::{cell::RefCell, rc::Rc};
    let rt = Runtime::new().ok()?;
    rt.set_memory_limit(if sdk.is_some() { 64 } else { 32 } * 1024 * 1024);
    rt.set_max_stack_size(if sdk.is_some() { 3072 } else { 384 } * 1024);
    let deadline = Instant::now() + Duration::from_millis(if sdk.is_some() { 2000 } else { 500 });
    let until = Rc::new(std::cell::Cell::new(deadline));
    let interrupted = until.clone();
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() >= interrupted.get())));
    let outstanding = Rc::new(RefCell::new(0usize));
    let pending = outstanding.clone();
    rt.set_host_promise_rejection_tracker(Some(Box::new(move |_, _, _, handled| {
        let mut count = pending.borrow_mut();
        *count = if handled {
            count.saturating_sub(1)
        } else {
            count.saturating_add(1)
        };
    })));
    let context = Context::full(&rt).ok()?;
    let result = context.with(|ctx| {
        if let Some(code) = sdk {
            let timer = until.clone();
            let wait = Function::new(ctx.clone(), move |ms: u32| {
                std::thread::sleep(
                    Duration::from_millis(ms as u64)
                        .min(timer.get().saturating_duration_since(Instant::now())),
                );
            })
            .ok()?;
            let api: Function = ctx.eval(include_str!("postman.js")).ok()?;
            let network = until.clone();
            let request = Function::new(ctx.clone(), move |call: String| {
                let started = Instant::now();
                let result = exchange(call);
                network.set(network.get() + started.elapsed());
                result
            })
            .ok()?;
            let query = Function::new(ctx.clone(), super::datasets::handler(input)?).ok()?;
            let tick: Function = api.call((code, input, wait, request, query)).ok()?;
            // Drain microtasks before each timer. An unfinished job without a timer fails.
            for _ in 0..4096 {
                ctx.drain_jobs().ok()?;
                if Instant::now() >= until.get() {
                    return None;
                }
                let s: String = tick.call(()).ok()?;
                if !s.is_empty() {
                    return Some(s);
                }
            }
            return None;
        }
        let api: Function = ctx.eval(include_str!("runtime.js")).ok()?;
        let job: Promise = api.call((input,)).ok()?;
        job.finish::<String>().ok()
    })?;
    if *outstanding.borrow() != 0 || rt.is_job_pending() || result.len() > OUTPUT {
        return None;
    }
    Some(result)
}

fn worker(input: String) -> Option<String> {
    let Some(path) = std::env::args_os().nth(2) else {
        return evaluate(&input, None);
    };
    // Loading the browser SDK uses a deeper stack than the small built-in runtime.
    std::thread::Builder::new()
        .stack_size(12 * 1024 * 1024)
        .spawn(move || {
            super::datasets::limit_worker()?;
            let code = super::sandbox::load(std::path::Path::new(&path)).ok()?;
            let output = evaluate(&input, Some(code))?;
            super::visualizer::render(output, std::path::Path::new(&path))
                .filter(|s| s.len() <= OUTPUT)
        })
        .ok()?
        .join()
        .ok()?
}

// Line frames keep the worker alive while Runner checks and executes a request.
pub(super) fn read_frame(limit: usize) -> Option<String> {
    use std::io::BufRead;
    let mut line = String::new();
    std::io::stdin()
        .lock()
        .take(limit as u64 + 1)
        .read_line(&mut line)
        .ok()?;
    if line.len() > limit || !line.ends_with('\n') {
        return None;
    }
    Some(line)
}

fn exchange(call: String) -> Option<String> {
    if call.len() > OUTPUT || call.contains(['\n', '\r']) {
        return None;
    }
    let mut stdout = std::io::stdout().lock();
    writeln!(stdout, "?{call}").ok()?;
    stdout.flush().ok()?;
    read_frame(INPUT)
}

// Both binaries branch here before opening a database or creating any windows.
pub fn run_script_worker() -> bool {
    #[cfg(windows)]
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == super::web::FLAG)
    {
        let ok = std::thread::Builder::new()
            .stack_size(12 * 1024 * 1024)
            .spawn(super::web::serve)
            .ok()
            .and_then(|t| t.join().ok())
            .flatten()
            .is_some();
        if !ok {
            std::process::exit(2);
        }
        return true;
    }
    if std::env::args_os()
        .nth(1)
        .is_some_and(|s| s == super::visualizer::FLAG)
    {
        let _ = std::thread::Builder::new()
            .stack_size(12 * 1024 * 1024)
            .spawn(super::visualizer::serve)
            .and_then(|t| t.join().map_err(|_| std::io::Error::other(INVALID)));
        return true;
    }
    if std::env::args_os().nth(1).is_none_or(|s| s != FLAG) {
        return false;
    }
    if let Some(raw) = read_frame(INPUT)
        && let Some(result) = worker(raw)
    {
        let _ = std::io::stdout().write_all(result.as_bytes());
    }
    true
}

pub(super) async fn invoke<T: serde::de::DeserializeOwned>(
    data: &impl serde::Serialize,
    host: Option<super::requests::Host<'_>>,
) -> Result<T, &'static str> {
    use std::process::Stdio;
    use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
    let bytes = serde_json::to_vec(data).map_err(|_| INVALID)?;
    if bytes.len() > INPUT {
        return Err("JavaScript input exceeds 8 MiB");
    }
    let sandbox = super::sandbox::installed()?;
    let task = async {
        let executable = std::env::current_exe()?;
        #[cfg(test)]
        let executable = std::env::var_os("RUSTSOMNIA_TEST_RUNNER")
            .map(std::path::PathBuf::from)
            .unwrap_or(executable);
        let mut cmd = tokio::process::Command::new(executable);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        let mut child = cmd
            .arg(FLAG)
            .args(sandbox)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(&bytes).await?;
        stdin.write_all(b"\n").await?;
        let mut stdout = tokio::io::BufReader::new(child.stdout.take().unwrap());
        // Cookie operations share the worker pipe. The host still caps HTTP calls separately.
        for _ in 0..=128 {
            let mut line = Vec::new();
            tokio::time::timeout(
                Duration::from_secs(3),
                (&mut stdout)
                    .take(OUTPUT as u64 + 2)
                    .read_until(b'\n', &mut line),
            )
            .await??;
            if line.len() > OUTPUT + 1 || line.is_empty() {
                break;
            }
            if !line.starts_with(b"?") {
                if line.len() > OUTPUT || !child.wait().await?.success() {
                    break;
                }
                return Ok(line);
            }
            let Some(host) = host.as_ref() else {
                break;
            };
            let result = match host.call(&line[1..]).await {
                Ok(value) => value,
                Err(_) => serde_json::json!({"error":true}),
            };
            let response = serde_json::to_vec(&result)?;
            if response.len() >= INPUT {
                break;
            }
            stdin.write_all(&response).await?;
            stdin.write_all(b"\n").await?;
        }
        Err(std::io::Error::other(INVALID))
    };
    let out = tokio::time::timeout(Duration::from_secs(30), task)
        .await
        .map_err(|_| INVALID)?
        .map_err(|_| INVALID)?;
    serde_json::from_slice(&out).map_err(|_| INVALID)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn run(src: &str) -> Option<String> {
        evaluate(
            &serde_json::json!({"source":src,"variables":{},"request":{"headers":[]},
            "response":{"headers":[],"status":200,"body":"{\"id\":42}"}})
            .to_string(),
            None,
        )
    }
    #[test]
    fn javascript_has_no_host_capabilities_and_reports_rejections() {
        let result=run(r#"for(const key of ['fetch','require','process','Deno','std','os','XMLHttpRequest','WebSocket'])pm.expect(globalThis[key]).to.be.undefined;
        insomnia.test('order', async()=> {await Promise.resolve();insomnia.expect(insomnia.response.json()).to.deep.equal({id:42});});
        pm.environment.set('next',pm.response.json().id);"#).unwrap();
        assert!(result.contains(r#""next":"42""#));
        for fail in [
            "pm.test('bad',()=>pm.response.to.have.status(418))",
            "pm.test('unknown',()=>pm.response.to.be.unknown)",
            "pm.test('async',async()=>{throw Error()})",
            "Promise.reject('private')",
            "await new Promise(()=>{})",
            "fetch('http://localhost')",
            "import('std')",
            "while(true){}",
        ] {
            assert!(run(fail).is_none(), "{fail}");
        }
    }
}
