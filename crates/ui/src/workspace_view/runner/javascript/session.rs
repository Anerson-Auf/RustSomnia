use super::{FLAG, MAX_FRAME, sanitize};
use serde::{Deserialize, Serialize};
use std::process::Stdio;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdout, Command},
    time::{Duration, timeout},
};

const ERROR: &str = "Visualizer stopped or exceeded its limits";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub id: u32,
    pub kind: String,
    pub label: String,
    pub value: String,
    pub checked: bool,
    pub options: Vec<String>,
    pub selected: usize,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub html: String,
    pub controls: Vec<Control>,
}

pub struct Session {
    child: Child,
    reader: BufReader<ChildStdout>,
}

impl Session {
    pub async fn start(input: &str) -> Result<(Self, Frame), &'static str> {
        if input.len() > MAX_FRAME || input.contains(['\n', '\r']) {
            return Err(ERROR);
        }
        let sdk = super::super::sandbox::installed()?.ok_or(ERROR)?;
        let executable = std::env::current_exe().map_err(|_| ERROR)?;
        #[cfg(test)]
        let executable = std::env::var_os("RUSTSOMNIA_TEST_RUNNER")
            .map(std::path::PathBuf::from)
            .unwrap_or(executable);
        let mut cmd = Command::new(executable);
        #[cfg(windows)]
        cmd.creation_flags(0x08000000);
        let mut child = cmd
            .arg(FLAG)
            .arg(sdk)
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|_| ERROR)?;
        let reader = BufReader::new(child.stdout.take().ok_or(ERROR)?);
        let mut session = Self { child, reader };
        let frame = session.request(input.as_bytes()).await?;
        Ok((session, frame))
    }

    pub async fn dispatch(&mut self, id: u32, value: &str) -> Result<Frame, &'static str> {
        if value.len() > 4096 {
            return Err(ERROR);
        }
        let msg =
            serde_json::to_vec(&serde_json::json!({"id":id,"value":value})).map_err(|_| ERROR)?;
        self.request(&msg).await
    }

    async fn request(&mut self, msg: &[u8]) -> Result<Frame, &'static str> {
        let task = async {
            let input = self.child.stdin.as_mut().ok_or(ERROR)?;
            input.write_all(msg).await.map_err(|_| ERROR)?;
            input.write_all(b"\n").await.map_err(|_| ERROR)?;
            input.flush().await.map_err(|_| ERROR)?;
            let mut line = Vec::new();
            (&mut self.reader)
                .take(MAX_FRAME as u64 + 2)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|_| ERROR)?;
            if line.len() > MAX_FRAME + 1 || !line.ends_with(b"\n") {
                return Err(ERROR);
            }
            let mut frame: Frame = serde_json::from_slice(&line).map_err(|_| ERROR)?;
            let mut ids = std::collections::BTreeSet::new();
            if frame.controls.len() > 32
                || frame.controls.iter().any(|c| {
                    !ids.insert(c.id)
                        || !matches!(
                            c.kind.as_str(),
                            "button" | "text" | "checkbox" | "radio" | "select"
                        )
                        || c.label.len() > 512
                        || c.value.len() > 4096
                        || c.options.len() > 64
                        || c.options.iter().any(|o| o.len() > 512)
                        || c.selected >= c.options.len().max(1)
                })
            {
                return Err(ERROR);
            }
            frame.html = sanitize(&frame.html).ok_or(ERROR)?;
            Ok(frame)
        };
        timeout(Duration::from_secs(3), task)
            .await
            .map_err(|_| ERROR)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "Requires the verified visualizer bundles and runner binary"]
    async fn callbacks_keep_state_and_never_receive_host_bindings() {
        let template = r#"<p id="result">start</p><button id="next">Next</button><input id="query" placeholder="Find"><input type="checkbox" id="toggle">
        <select id="sort"><option value="az">Name</option><option value="za">Price</option></select>
        <script>
        pm.getData((err,data)=>{
            if (typeof fetch !== 'undefined' || typeof process !== 'undefined' || pm.vault || pm.sendRequest) throw Error()
            let n=data.n
            const get=k=>document.getElementById(k)
            const show=v=>{get('result').textContent=v}
            get('next').addEventListener('click',()=>show(++n))
            get('query').addEventListener('input',e=>show(e.target.value))
            get('toggle').addEventListener('change',e=>show(String(e.target.checked)))
            get('sort').addEventListener('change',e=>show(e.target.value))
        })
        </script>"#;
        let input = serde_json::json!({"template":template,"data":{"n":40}}).to_string();
        let (mut session, frame) = Session::start(&input).await.unwrap();
        assert_eq!(frame.controls.len(), 4);
        assert!(frame.html.contains("start") && !frame.html.contains("script"));
        for (i, value, expected) in [
            (0, "", "41"),
            (0, "", "42"),
            (1, "<img src=x>", "&lt;img"),
            (2, "", "true"),
            (3, "1", "za"),
            (0, "", "43"),
        ] {
            let reply = session.dispatch(frame.controls[i].id, value).await.unwrap();
            assert!(
                reply.html.contains(expected),
                "{expected} got {}",
                reply.html
            );
        }
    }

    #[tokio::test]
    #[ignore = "Requires the verified visualizer bundles and runner binary"]
    async fn reset_respects_cancellation_and_radio_groups_belong_to_their_form() {
        let template = r#"<form id="a">
<input id="name" value="old"/><input id="check" type="checkbox" checked/>
<select><option value="A">Alpha</option><option value="B" selected>Beta</option></select>
<input type="radio" name="color" checked><input type="radio" name="color">
<button type="reset">Reset</button><button type="submit">Submit</button></form>
<form id="b"><input type="radio" name="color" checked></form>
<p id="info"></p>
<script>
const name=document.getElementById("name");
const show=v=>{document.getElementById('info').textContent=v};
document.getElementById('a').addEventListener('reset',e=>{show('reset');if(name.value==='keep') e.preventDefault()});
document.getElementById('a').addEventListener('submit',e=>{e.preventDefault();show(name.value+':'+document.querySelector("select").value)});
</script>"#;
        let input = serde_json::json!({"template":template}).to_string();
        let (mut session, frame) = Session::start(&input).await.unwrap();
        assert_eq!(frame.controls.len(), 8);
        let id = |i: usize| frame.controls[i].id;
        for (i, value) in [(0, "keep"), (1, ""), (2, "0"), (4, ""), (5, "")] {
            session.dispatch(id(i), value).await.unwrap();
        }
        let edited = session.dispatch(id(6), "").await.unwrap();
        assert!(edited.html.contains("keep:A"));
        assert!(!edited.controls[1].checked && !edited.controls[3].checked);
        assert!(edited.controls[4].checked && edited.controls[7].checked);
        session.dispatch(id(0), "clear").await.unwrap();
        session.dispatch(id(5), "").await.unwrap();
        let reset = session.dispatch(id(6), "").await.unwrap();
        assert!(reset.html.contains("old:B"));
        assert!(reset.controls[1].checked && reset.controls[3].checked);
        assert!(!reset.controls[4].checked && reset.controls[7].checked);
    }

    #[tokio::test]
    #[ignore = "Requires the verified visualizer bundles and runner binary"]
    async fn interrupts_runaway_event_handlers() {
        let input=serde_json::json!({"template":"<button>Go</button><script>document.querySelector('button').addEventListener('click',()=>{while(true){}})</script>"}).to_string();
        let (mut session, frame) = Session::start(&input).await.unwrap();
        assert!(session.dispatch(frame.controls[0].id, "").await.is_err());
    }
}
