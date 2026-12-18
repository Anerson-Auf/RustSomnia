//! The preview process receives only a visualizer payload over stdin.
use super::{sandbox, visualizer, worker};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::process::Stdio;
use tokio::{io::AsyncWriteExt, process::Command};

#[path = "web_assets.rs"]
mod assets;
#[path = "web_window.rs"]
mod window;

pub(super) const FLAG: &str = "--runner-web-preview";
const FAILED: &str = "Could not open web preview. Check WebView2, the template and asset hashes";

pub async fn open_web_preview(
    input: &str,
    assets: Option<&std::path::Path>,
) -> Result<(), &'static str> {
    if input.len() > visualizer::MAX_FRAME || input.contains(['\n', '\r']) {
        return Err(FAILED);
    }
    let sdk = sandbox::installed()?.ok_or(FAILED)?;
    let mut cmd = Command::new(std::env::current_exe().map_err(|_| FAILED)?);
    cmd.arg(FLAG)
        .arg(sdk)
        .env_clear()
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .creation_flags(0x08000000);
    for name in [
        "SystemRoot",
        "TEMP",
        "TMP",
        "LOCALAPPDATA",
        "USERPROFILE",
        "ProgramFiles",
        "ProgramFiles(x86)",
    ] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    if let Some(path) = assets {
        cmd.arg(path);
    }
    let mut child = cmd.spawn().map_err(|_| FAILED)?;
    let mut pipe = child.stdin.take().ok_or(FAILED)?;
    pipe.write_all(input.as_bytes()).await.map_err(|_| FAILED)?;
    pipe.write_all(b"\n").await.map_err(|_| FAILED)?;
    drop(pipe);
    if child.wait().await.map_err(|_| FAILED)?.success() {
        Ok(())
    } else {
        Err(FAILED)
    }
}

pub(super) fn serve() -> Option<()> {
    let sdk = std::env::args_os().nth(2)?;
    let input = worker::read_frame(visualizer::MAX_FRAME + 1)?;
    let html = visualizer::compile_markup(&input, std::path::Path::new(&sdk))?;
    let payload: Value = serde_json::from_str(&input).ok()?;
    let files = match std::env::args_os().nth(3) {
        None => assets::Bundle::new(),
        Some(path) => assets::load(std::path::Path::new(&path))?,
    };
    let page = document(&payload, &html, &files)?;
    window::run(&page).ok()
}

fn document(payload: &Value, html: &str, files: &assets::Bundle) -> Option<String> {
    let template = payload.get("template")?.as_str()?;
    let data = payload.get("data").cloned().unwrap_or_else(|| json!({}));
    let envelope = STANDARD.encode(
        serde_json::to_vec(&json!({"template":template,"html":html,"data":data,"files":files}))
            .ok()?,
    );
    let nonce = uuid::Uuid::new_v4().simple().to_string();
    let script = include_str!("web.js");
    let page = format!(
        r#"<!doctype html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; script-src 'nonce-{nonce}'; script-src-attr 'none'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-src 'none'; worker-src 'none'; object-src 'none'">
<meta name="referrer" content="no-referrer"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>RustSomnia preview</title></head><body><script nonce="{nonce}" data-view="{envelope}">{script}</script></body></html>"#
    );
    (page.len() < 2 * 1024 * 1024).then_some(page)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn keeps_response_text_out_of_the_bootstrap() {
        let marker = "</script><script>stolen()</script>";
        let page = document(
            &json!({"template":"<p>{{a}}</p>","data":{"a":marker}}),
            marker,
            &assets::Bundle::new(),
        )
        .unwrap();
        assert!(!page.contains("stolen"));
        assert!(page.contains("script-src-attr 'none'"));
        assert_eq!(page.matches("<script ").count(), 1);
    }
}
