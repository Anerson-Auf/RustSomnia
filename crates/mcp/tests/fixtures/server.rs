//! Standalone stdio peer. Built with rustc so stdout contains only protocol frames.
use std::{
    io::{self, BufRead, Write},
    time::Duration,
};

fn reply(id: u64, result: &str) {
    println!(r#"{{"jsonrpc":"2.0","id":{id},"result":{result}}}"#);
    io::stdout().flush().unwrap();
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_default();
    let mut pipe = io::stdin().lock().lines().map(Result::unwrap);
    let first = pipe.next().unwrap();
    assert!(first.contains(r#""method":"initialize""#));
    match mode.as_str() {
        "oversize" => {
            println!("{}", "a".repeat(1024 * 1024 + 4));
            return;
        }
        "malformed" => {
            println!("log on stdout");
            return;
        }
        "wrong" => {
            reply(2, "{}");
            return;
        }
        "eof" => return,
        _ => {}
    }
    if mode == "catalog" {
        reply(
            1,
            r#"{"protocolVersion":"2025-11-25","capabilities":{"resources":{},"prompts":{}}}"#,
        );
        assert!(pipe.next().unwrap().contains("notifications/initialized"));
        assert!(pipe.next().unwrap().contains("resources/list"));
        reply(
            2,
            r#"{"resources":[{"name":"Notes","uri":"file:///sample"}]}"#,
        );
        assert!(pipe.next().unwrap().contains("prompts/list"));
        reply(
            3,
            r#"{"prompts":[{"name":"draft","arguments":[{"name":"title"}]}]}"#,
        );
        let read = pipe.next().unwrap();
        assert!(read.contains("resources/read") && read.contains("file:///sample"));
        reply(
            4,
            r#"{"contents":[{"uri":"file:///sample","text":"from server"}]}"#,
        );
        let prompt = pipe.next().unwrap();
        assert!(prompt.contains("prompts/get") && prompt.contains(r#""title":"hello""#));
        reply(
            5,
            r#"{"messages":[{"role":"user","content":{"type":"text","text":"drafted"}}]}"#,
        );
        assert!(pipe.next().is_none());
        return;
    }
    eprintln!("diagnostics are separate from protocol frames");
    reply(
        1,
        r#"{"protocolVersion":"2025-11-25","capabilities":{"tools":{"listChanged":true}},"serverInfo":{"name":"Store","version":"1"}}"#,
    );
    let ready = pipe.next().unwrap();
    assert!(ready.contains("notifications/initialized") && !ready.contains(r#""id""#));
    assert!(pipe.next().unwrap().contains("tools/list"));
    println!(r#"{{"jsonrpc":"2.0","id":"p","method":"ping"}}"#);
    let ping = pipe.next().unwrap();
    assert!(ping.contains(r#""id":"p""#) && ping.contains(r#""result":{}"#));
    println!(r#"{{"jsonrpc":"2.0","id":22,"method":"sampling/createMessage"}}"#);
    assert!(pipe.next().unwrap().contains("-32601"));
    reply(
        2,
        r#"{"tools":[{"name":"stock","inputSchema":{"type":"object","properties":{"sku":{"type":"string"}}}}],"nextCursor":"more"}"#,
    );
    let next = pipe.next().unwrap();
    assert!(next.contains("tools/list") && next.contains(r#""cursor":"more""#));
    reply(
        3,
        r#"{"tools":[{"name":"orders","inputSchema":{"type":"object"}}]}"#,
    );
    if mode == "eof-check" {
        assert!(pipe.next().is_none());
        std::fs::write(std::env::args().nth(2).unwrap(), b"closed").unwrap();
        return;
    }
    let Some(call) = pipe.next() else { return };
    assert!(call.contains("tools/call") && call.contains("stock"));
    if mode == "hang" {
        std::thread::sleep(Duration::from_secs(30));
        return;
    }
    if mode == "change" {
        assert!(call.contains(r#""sku":"PEN""#));
        println!(r#"{{"jsonrpc":"2.0","method":"notifications/tools/list_changed"}}"#);
    }
    reply(4, r#"{"content":[{"type":"text","text":"42 units"}]}"#);
    if mode == "change" {
        assert!(pipe.next().unwrap().contains("tools/list"));
        reply(
            5,
            r#"{"tools":[{"name":"price","inputSchema":{"type":"object"}}]}"#,
        );
    }
    assert!(pipe.next().is_none());
}
