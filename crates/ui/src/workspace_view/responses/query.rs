use serde_json::Value;
use std::io::Write;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

pub(super) struct Pending {
    pub stop: Arc<AtomicBool>,
    pub task: tokio::task::AbortHandle,
    pub previous: usize,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.task.abort();
    }
}

const STOP: &str = "JSONPath cancelled";
const COUNT: &str = "Narrow the search to 5,000 results";
const SIZE: &str = "Narrow the search to 2 MiB";
struct Output<'a> {
    buf: Vec<u8>,
    stop: &'a AtomicBool,
}
impl Write for Output<'_> {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if self.stop.load(Ordering::Acquire) || self.buf.len() + bytes.len() > 2 * 1024 * 1024 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        self.buf.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn evaluate(value: &Value, path: &str, stop: &AtomicBool) -> Result<String, &'static str> {
    if stop.load(Ordering::Acquire) {
        return Err(STOP);
    }
    if path.len() > 4096 {
        return Err("JSONPath exceeds 4 KiB");
    }
    let parsed = serde_json_path::JsonPath::parse(path).map_err(|_| "Invalid JSONPath")?;
    let mut nodes = Vec::new();
    // A simple top-level wildcard has no references to the original root.
    if let Some(items) = value.as_array()
        && let Some(suffix) = path.strip_prefix("$[*]")
        && !suffix.contains('$')
        && !suffix.contains('?')
    {
        let local = serde_json_path::JsonPath::parse(&format!("${suffix}"))
            .map_err(|_| "Invalid JSONPath")?;
        for item in items {
            if stop.load(Ordering::Acquire) {
                return Err(STOP);
            }
            nodes.extend(local.query(item).all());
            if nodes.len() > 5000 {
                return Err(COUNT);
            }
        }
    } else {
        nodes = parsed.query(value).all();
    }
    if stop.load(Ordering::Acquire) {
        return Err(STOP);
    }
    if nodes.len() > 5000 {
        return Err(COUNT);
    }
    let mut writer = Output {
        stop,
        buf: Vec::new(),
    };
    serde_json::to_writer_pretty(&mut writer, &nodes).map_err(|_| {
        if stop.load(Ordering::Acquire) {
            STOP
        } else {
            SIZE
        }
    })?;
    String::from_utf8(writer.buf).map_err(|_| "Invalid JSON result")
}

pub(super) fn start(
    value: Arc<Value>,
    path: String,
    stop: Arc<AtomicBool>,
) -> tokio::task::JoinHandle<Result<String, &'static str>> {
    static SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
    tokio::spawn(async move {
        let slot = SLOTS.acquire().await.map_err(|_| STOP)?;
        tokio::task::spawn_blocking(move || {
            let _slot = slot;
            evaluate(&value, &path, &stop)
        })
        .await
        .map_err(|_| STOP)?
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[tokio::test]
    async fn queries_match_reference_and_stale_tasks_cannot_publish() {
        let value = Arc::new(json!([{"x":{"n":3}},{"x":{"n":5}}]));
        for term in ["$[*]", "$[*].x.n", "$..n", "$[?(@.x.n > 3)]"] {
            let want = serde_json_path::JsonPath::parse(term)
                .unwrap()
                .query(&value)
                .all();
            let got = start(value.clone(), term.into(), Arc::default())
                .await
                .unwrap()
                .unwrap();
            assert_eq!(got, serde_json::to_string_pretty(&want).unwrap())
        }
        let stop = Arc::new(AtomicBool::new(false));
        let task = start(value, "$".into(), stop.clone());
        drop(Pending {
            task: task.abort_handle(),
            stop: stop.clone(),
            previous: 0,
        });
        assert!(stop.load(Ordering::Acquire));
        assert!(task.await.is_err());
    }
    #[test]
    fn enforce_limits_and_cancellation() {
        let stop = AtomicBool::new(false);
        assert!(evaluate(&Value::Null, "$[", &stop).is_err());
        assert_eq!(
            evaluate(&Value::Array(vec![Value::Null; 5001]), "$[*]", &stop),
            Err(COUNT)
        );
        assert_eq!(
            evaluate(&Value::String("x".repeat(2 * 1024 * 1024)), "$", &stop),
            Err(SIZE)
        );
        stop.store(true, Ordering::Release);
        assert_eq!(evaluate(&Value::Null, "$", &stop), Err(STOP));
    }
    #[tokio::test]
    #[ignore = "manual background dispatch benchmark"]
    async fn time_json_search() {
        let value = Arc::new(Value::Array(
            (0..10000)
                .map(|i| json!({"order":{"n":i,"total":i*2}}))
                .collect(),
        ));
        let mut dispatch = Vec::new();
        let mut elapsed = Vec::new();
        for run in 0..6 {
            let start_time = std::time::Instant::now();
            let task = start(
                value.clone(),
                "$[?(@.order.n >= 9000)].order.total".into(),
                Arc::default(),
            );
            let submitted = start_time.elapsed();
            let result = task.await.unwrap().unwrap();
            if run > 0 {
                dispatch.push(submitted);
                elapsed.push(start_time.elapsed())
            }
            assert_eq!(
                serde_json::from_str::<Vec<u64>>(&result).unwrap().len(),
                1000
            );
        }
        dispatch.sort();
        elapsed.sort();
        println!(
            "10000 objects, 1000 matches, median of five: dispatch {:?}, completion {:?}",
            dispatch[2], elapsed[2]
        );
    }
}
