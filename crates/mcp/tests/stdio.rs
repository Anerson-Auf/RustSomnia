use insomnia_mcp::{Launch, Session};
use serde_json::json;
use std::{
    process::Command,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

struct Peer {
    _dir: tempfile::TempDir,
    program: String,
}

fn peer() -> Arc<Peer> {
    static EXE: Mutex<Weak<Peer>> = Mutex::new(Weak::new());
    let mut slot = EXE.lock().unwrap();
    if let Some(binary) = slot.upgrade() {
        return binary;
    }
    let dir = tempfile::tempdir().unwrap();
    let target = dir
        .path()
        .join(format!("Test peer{}", std::env::consts::EXE_SUFFIX));
    let mut compiler = Command::new(std::env::var_os("RUSTC").unwrap_or_else(|| "rustc".into()));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        compiler.creation_flags(0x08000000);
    }
    let status = compiler
        .args(["--edition=2024", "tests/fixtures/server.rs", "-o"])
        .arg(&target)
        .status()
        .unwrap();
    assert!(status.success());
    let binary = Arc::new(Peer {
        _dir: dir,
        program: target.to_str().unwrap().to_owned(),
    });
    *slot = Arc::downgrade(&binary);
    binary
}

async fn start(peer: &Peer, mode: &str) -> Result<Session, &'static str> {
    let spec = Launch::new(&peer.program, &json!([mode]).to_string()).unwrap();
    Session::spawn(spec, Duration::from_secs(4)).await
}

#[tokio::test]
async fn resource_and_prompt_only_server_receives_exactly_the_selected_operations() {
    let peer = peer();
    let s = start(&peer, "catalog").await.unwrap();
    assert_eq!(s.tools().count(), 0);
    assert_eq!(s.entries().count(), 2);
    assert!(s.call("Prompt draft", "{}").await.is_err());
    assert!(s.inspect("Resource file:///unlisted", "{}").await.is_err());
    assert!(s.inspect("Prompt draft", r#"{"title":1}"#).await.is_err());
    assert!(
        s.inspect("Resource file:///sample", "{}")
            .await
            .unwrap()
            .contains("from server")
    );
    assert!(
        s.inspect("Prompt draft", r#"{"title":"hello"}"#)
            .await
            .unwrap()
            .contains("drafted")
    );
    s.close().await;
}

#[tokio::test]
async fn stdio_lists_calls_and_refreshes_in_one_process() {
    let peer = peer();
    let s = start(&peer, "change").await.unwrap();
    let mut updates = s.changes().unwrap();
    assert_eq!(s.tools().collect::<Vec<_>>(), ["orders", "stock"]);
    assert_eq!(s.endpoint(), peer.program);
    assert!(s.call("missing", "{}").await.is_err());
    assert!(s.call("stock", "[]").await.is_err());
    assert!(
        s.call("stock", r#"{"sku":"PEN"}"#)
            .await
            .unwrap()
            .contains("42 units")
    );
    assert!(updates.has_changed().unwrap());
    updates.mark_unchanged();
    assert!(s.catalog_changed());
    assert!(s.call("orders", "{}").await.is_err());
    let fresh = s.refresh().await.unwrap();
    assert_eq!(fresh.tools().collect::<Vec<_>>(), ["price"]);
    assert!(!fresh.catalog_changed());
    assert!(s.catalog_changed());
    fresh.close().await;
    assert!(updates.changed().await.is_err());
    assert!(fresh.disconnected());
}

#[tokio::test]
async fn disconnect_sends_eof_and_waits_for_exit() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("closed by peer");
    let args = json!(["eof-check", marker]).to_string();
    let peer = peer();
    let launch = Launch::new(&peer.program, &args).unwrap();
    let s = Session::spawn(launch, Duration::from_secs(4))
        .await
        .unwrap();
    s.close().await;
    assert_eq!(std::fs::read(marker).unwrap(), b"closed");
}

#[tokio::test]
async fn canceled_call_ends_the_transport() {
    let peer = peer();
    let session = start(&peer, "hang").await.unwrap();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), session.call("stock", "{}"))
            .await
            .is_err()
    );
    tokio::time::timeout(Duration::from_secs(2), async {
        while !session.disconnected() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
    assert!(session.call("stock", "{}").await.is_err());
}

#[tokio::test]
async fn bad_frames_wrong_ids_and_early_exit_fail() {
    let peer = peer();
    for mode in ["malformed", "wrong", "oversize", "eof"] {
        assert!(start(&peer, mode).await.is_err(), "{mode}");
    }
}

#[test]
fn accepts_only_local_executable_and_explicit_argument_list() {
    for path in [
        "server",
        "https://example.test/peer",
        r"\\example.test\share\tool.exe",
        "//example.test/share",
    ] {
        assert!(Launch::new(path, "[]").is_err());
    }
    #[cfg(windows)]
    assert!(Launch::new(r"C:\test\tool.cmd", "[]").is_err());
    for bad in ["null", "--port 9000", "[1]", r#"["line\nbreak"]"#] {
        assert!(Launch::new(std::env::current_exe().unwrap().to_str().unwrap(), bad).is_err());
    }
}
