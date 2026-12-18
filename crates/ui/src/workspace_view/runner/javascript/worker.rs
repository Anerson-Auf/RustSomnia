use rquickjs::{Context, Function, Promise, Runtime};
use std::io::{Read, Write};
use std::time::{Duration, Instant};

const FLAG: &str = "--runner-js-worker";
const INPUT: usize = 8 * 1024 * 1024;
const OUTPUT: usize = 256 * 1024;
const INVALID: &str = "JavaScript failed or exceeded its limits";

fn evaluate(input: &str) -> Option<String> {
    use std::{cell::RefCell, rc::Rc};
    let rt = Runtime::new().ok()?;
    rt.set_memory_limit(32 * 1024 * 1024);
    rt.set_max_stack_size(384 * 1024);
    let deadline = Instant::now() + Duration::from_millis(500);
    rt.set_interrupt_handler(Some(Box::new(move || Instant::now() >= deadline)));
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
        let api: Function = ctx.eval(include_str!("runtime.js")).ok()?;
        let job: Promise = api.call((input,)).ok()?;
        job.finish::<String>().ok()
    })?;
    if *outstanding.borrow() != 0 || rt.is_job_pending() || result.len() > OUTPUT {
        return None;
    }
    Some(result)
}

// Both binaries branch here before opening a database or creating any windows.
pub fn run_script_worker() -> bool {
    if std::env::args_os().nth(1).is_none_or(|s| s != FLAG) {
        return false;
    }
    let mut raw = String::new();
    if std::io::stdin()
        .take(INPUT as u64 + 1)
        .read_to_string(&mut raw)
        .is_ok()
        && raw.len() <= INPUT
        && let Some(result) = evaluate(&raw)
    {
        let _ = std::io::stdout().write_all(result.as_bytes());
    }
    true
}

pub(super) async fn invoke<T: serde::de::DeserializeOwned>(
    data: &impl serde::Serialize,
) -> Result<T, &'static str> {
    use std::process::Stdio;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let bytes = serde_json::to_vec(data).map_err(|_| INVALID)?;
    if bytes.len() > INPUT {
        return Err("JavaScript input exceeds 8 MiB");
    }
    let task = async {
        let mut cmd = tokio::process::Command::new(std::env::current_exe()?);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        let mut child = cmd
            .arg(FLAG)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(&bytes).await?;
        drop(stdin);
        let mut out = Vec::new();
        child
            .stdout
            .take()
            .unwrap()
            .take(OUTPUT as u64 + 1)
            .read_to_end(&mut out)
            .await?;
        if out.len() > OUTPUT || !child.wait().await?.success() {
            return Err(std::io::Error::other(INVALID));
        }
        Ok(out)
    };
    let out = tokio::time::timeout(Duration::from_secs(3), task)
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
