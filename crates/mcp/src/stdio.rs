use super::{INVALID, LIMIT, LOST, Result, result};
use serde_json::{Value, json};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{mpsc, oneshot, watch},
    task::AbortHandle,
    time::timeout,
};

#[cfg(windows)]
mod job;

const PATH: &str = "Enter an absolute path to a local executable";
const ARGS: &str = "Enter arguments as a JSON array of strings";
const START: &str = "Could not start the MCP server";
const LARGE: &str = "MCP reply exceeds 1 MiB";

pub struct Launch {
    program: String,
    args: Vec<String>,
}

impl Launch {
    pub fn new(program: &str, arguments: &str) -> Result<Self> {
        let path = Path::new(program);
        if !path.is_absolute()
            || program.len() > 4096
            || program.chars().any(char::is_control)
            || program.starts_with(['\\'])
            || program.starts_with("//")
        {
            return Err(PATH);
        }
        #[cfg(windows)]
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
            || program[2..].contains(':')
        {
            return Err(PATH);
        }
        if arguments.len() > 16384 {
            return Err(ARGS);
        }
        let args: Vec<String> = serde_json::from_str(arguments).map_err(|_| ARGS)?;
        if args.len() > 128 || args.iter().any(|s| s.chars().any(char::is_control)) {
            return Err(ARGS);
        }
        Ok(Self {
            program: program.to_owned(),
            args,
        })
    }

    pub fn review(&self) -> String {
        format!("{}\n{}", self.program, json!(self.args))
    }

    fn child(&self) -> Result<Child> {
        let path = Path::new(&self.program);
        if !path.is_file() {
            return Err(PATH);
        }
        let mut cmd = Command::new(path);
        cmd.args(&self.args)
            .current_dir(path.parent().ok_or(PATH)?)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .env_clear();
        for name in [
            "PATH",
            "SystemRoot",
            "WINDIR",
            "PATHEXT",
            "HOME",
            "USERPROFILE",
            "APPDATA",
            "LOCALAPPDATA",
            "TEMP",
            "TMP",
            "TMPDIR",
            "LANG",
            "LC_ALL",
        ] {
            if let Some(value) = std::env::var_os(name) {
                cmd.env(name, value);
            }
        }
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        cmd.spawn().map_err(|_| START)
    }
}

type Reply = oneshot::Sender<Result<Value>>;
enum Work {
    Send(Vec<u8>, Option<u64>, Reply),
    Stop,
}
pub(super) struct Process {
    name: String,
    sender: mpsc::Sender<Work>,
    worker: AbortHandle,
    timeout: Duration,
    generation: watch::Receiver<u64>,
}

impl Drop for Process {
    fn drop(&mut self) {
        self.worker.abort()
    }
}

// A canceled call must not leave the next caller reading its reply.
struct InFlight(Option<AbortHandle>);
impl Drop for InFlight {
    fn drop(&mut self) {
        if let Some(task) = self.0.take() {
            task.abort()
        }
    }
}

impl Process {
    pub fn start(launch: Launch, timeout: Duration) -> Result<Self> {
        let mut child = launch.child()?;
        #[cfg(windows)]
        let job = job::attach(&child)?;
        let writer = child.stdin.take().ok_or(START)?;
        let reader = child.stdout.take().ok_or(START)?;
        let (sender, mut inbox) = mpsc::channel(1);
        let (counter, generation) = watch::channel(0);
        let task = tokio::spawn(async move {
            #[cfg(windows)]
            let _job = job;
            let mut pending = None;
            let finished = serve(
                &mut inbox,
                writer,
                BufReader::new(reader),
                &mut pending,
                &counter,
            )
            .await;
            if let Some((_, reply)) = pending {
                let _ = reply.send(Err(finished.err().unwrap_or(LOST)));
            }
            if finished.is_err() || timeout_wait(&mut child).await.is_err() {
                let _ = child.kill().await;
            }
            drop(inbox);
        });
        Ok(Self {
            name: launch.program,
            sender,
            worker: task.abort_handle(),
            timeout,
            generation,
        })
    }
    pub fn program(&self) -> &str {
        &self.name
    }
    pub fn closed(&self) -> bool {
        self.sender.is_closed() || self.worker.is_finished()
    }
    pub fn generation(&self) -> u64 {
        *self.generation.borrow()
    }
    pub fn changes(&self) -> watch::Receiver<u64> {
        let mut rx = self.generation.clone();
        rx.mark_unchanged();
        rx
    }
    pub async fn send(&self, method: &str, params: Value, id: Option<u64>) -> Result<Value> {
        let mut message = json!({"jsonrpc":"2.0","method":method,"params":params});
        if let Some(id) = id {
            message["id"] = Value::from(id);
        }
        let data = line(&message)?;
        let mut guard = InFlight(Some(self.worker.clone()));
        let exchange = async {
            let (tx, rx) = oneshot::channel();
            self.sender
                .send(Work::Send(data, id, tx))
                .await
                .map_err(|_| LOST)?;
            rx.await.map_err(|_| LOST)?
        };
        let response = timeout(self.timeout, exchange)
            .await
            .map_err(|_| "MCP timeout")?;
        guard.0 = None;
        response
    }
    pub async fn close(&self) {
        let shutdown = async {
            let _ = self.sender.send(Work::Stop).await;
            self.sender.closed().await;
        };
        if timeout(Duration::from_secs(2), shutdown).await.is_err() {
            self.worker.abort();
        }
    }
}

async fn timeout_wait(child: &mut Child) -> Result<()> {
    timeout(Duration::from_millis(750), child.wait())
        .await
        .map_err(|_| LOST)?
        .map_err(|_| LOST)?;
    Ok(())
}

fn line(message: &Value) -> Result<Vec<u8>> {
    let mut bytes = serde_json::to_vec(message).map_err(|_| INVALID)?;
    bytes.push(b'\n');
    Ok(bytes)
}

async fn serve(
    inbox: &mut mpsc::Receiver<Work>,
    mut writer: ChildStdin,
    mut reader: BufReader<tokio::process::ChildStdout>,
    pending: &mut Option<(u64, Reply)>,
    generation: &watch::Sender<u64>,
) -> Result<()> {
    let mut buf = Vec::new();
    loop {
        // read_until preserves partial bytes if a queued request wins the select.
        let mut frame = (&mut reader).take((LIMIT + 2 - buf.len()) as u64);
        tokio::select! {
            work = inbox.recv(), if pending.is_none() => {
                let Some(Work::Send(data, id, tx)) = work else { return Ok(()) };
                writer.write_all(&data).await.map_err(|_| LOST)?;
                if let Some(id) = id {
                    *pending = Some((id, tx));
                } else {
                    let _ = tx.send(Ok(Value::Null));
                }
            }
            received = frame.read_until(b'\n', &mut buf) => {
                if received.map_err(|_| LOST)? == 0 { return Err(LOST) }
                let message = decode(&mut buf)?;
                buf.clear();
                if let Some(bytes) = dispatch(message, pending, generation)? {
                    writer.write_all(&bytes).await.map_err(|_| LOST)?;
                }
            }
        }
    }
}

fn decode(buf: &mut Vec<u8>) -> Result<Value> {
    if buf.len() >= LIMIT + 2 && !buf.ends_with(b"\r\n") {
        return Err(LARGE);
    }
    if buf.pop() != Some(b'\n') {
        return Err(INVALID);
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    if buf.len() > LIMIT {
        return Err(LARGE);
    }
    serde_json::from_slice(buf).map_err(|_| INVALID)
}

fn dispatch(
    message: Value,
    pending: &mut Option<(u64, Reply)>,
    generation: &watch::Sender<u64>,
) -> Result<Option<Vec<u8>>> {
    if message["jsonrpc"] != "2.0" {
        return Err(INVALID);
    }
    if let Some(method) = message.get("method") {
        let method = method.as_str().ok_or(INVALID)?;
        if message.get("result").is_some() || message.get("error").is_some() {
            return Err(INVALID);
        }
        if let Some(id) = message.get("id") {
            if !(id.is_string() || id.is_i64() || id.is_u64()) {
                return Err(INVALID);
            }
            let answer = if method == "ping" {
                json!({"jsonrpc":"2.0","id":id,"result":{}})
            } else {
                json!({"jsonrpc":"2.0","id":id,"error":{"code":-32601,"message":"Method not found"}})
            };
            return line(&answer).map(Some);
        }
        if matches!(
            method,
            "notifications/tools/list_changed"
                | "notifications/prompts/list_changed"
                | "notifications/resources/list_changed"
        ) {
            generation.send_modify(|n| *n = n.wrapping_add(1));
        }
        return Ok(None);
    }
    let (id, _) = pending.as_ref().ok_or(INVALID)?;
    if message["id"].as_u64() != Some(*id)
        || message.get("result").is_some() == message.get("error").is_some()
    {
        return Err(INVALID);
    }
    let response = result(message, *id);
    if matches!(response, Err(INVALID)) {
        return Err(INVALID);
    }
    let (_, tx) = pending.take().ok_or(INVALID)?;
    tx.send(response).map_err(|_| LOST)?;
    Ok(None)
}
