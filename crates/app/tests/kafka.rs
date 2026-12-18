#![cfg(feature = "kafka")]

use serde_json::{Value, json};
use std::process::Command;

fn run(steps: Value, flags: &[&str], code: i32) -> String {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("steps.json"), steps.to_string()).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustsomnia-run"));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let output = cmd
        .current_dir(dir.path())
        .args([
            "--kafka",
            "steps.json",
            "--broker",
            "kafka://127.0.0.1:1",
            "--topic",
            "orders",
        ])
        .args(flags)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(code), "{output:?}");
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

#[test]
fn checks_all_steps_for_permissions_before_connecting() {
    let steps = json!([
        {"mode":"consume","request":{"topics":["orders"],"stopAfter":{"type":"count","value":2}}},
        {"mode":"produce","request":{"topic":"orders"}}
    ]);
    assert!(run(steps.clone(), &["--allow-writes"], 2).contains("--allow-scripts"));
    assert!(run(steps, &["--allow-scripts"], 2).contains("outside the approved"));
}

#[test]
#[ignore = "Requires the verified Postman archive"]
fn skips_without_a_broker_and_denies_scripted_destination_changes() {
    for (script, expected) in [
        ("pm.execution.skipRequest()", "skipped"),
        ("pm.request.topic='unapproved'", "outside the approved"),
        (
            "pm.request.url='kafka://127.0.0.1:2'",
            "outside the approved",
        ),
        ("pm.request.compression='invalid'", "compression none"),
        ("pm.request.acknowledgements=0", "acknowledgements all"),
    ] {
        let steps = json!([{"mode":"produce","request":{"topic":"orders","value":"hello"},"before":script}]);
        let result = run(
            steps,
            &["--allow-scripts", "--allow-writes"],
            if expected == "skipped" { 0 } else { 2 },
        );
        assert!(result.contains(expected), "{result}");
    }
}

#[test]
#[ignore = "Requires the Postman archive and a Python interpreter with confluent-kafka"]
fn all_five_hooks_share_state_on_a_loopback_mock_broker() {
    let dir = tempfile::tempdir().unwrap();
    let steps = json!([{
        "mode":"produce","request":{"topic":"orders","partition":0,"value":{"id":123},"headers":{"source":"app"}},
        "before":r#"pm.expect(pm.info.eventName).to.eql("beforeProduce")
pm.request.key=Uint8Array.of(254,255)
pm.request.value.id+=1
pm.environment.set("id",String(pm.request.value.id))"#,
        "after":r#"pm.expect(pm.info.eventName).to.eql("afterProduce")
pm.expect(pm.response.topic).to.eql("orders")
pm.expect(pm.response.partition).to.eql(0)
pm.expect(pm.response.offset).to.be.at.least(0)"#
    },{
        "mode":"consume","request":{"topics":["orders"],"partition":0,"stopAfter":{"type":"count","value":2}},
        "before":r#"pm.expect(pm.info.eventName).to.eql("beforeConsume")
    pm.request.startPosition={type:"beginning"}"#,
        "onMessage":r#"pm.expect(pm.info.eventName).to.eql("message")
pm.expect(pm.message.topic).to.eql("orders")
pm.environment.set("seen",String(Number(pm.environment.get("seen")||0)+1))"#,
        "after":r#"pm.expect(pm.info.eventName).to.eql("afterConsume")
pm.expect(pm.environment.get("seen")).to.eql("2")
pm.expect(pm.response.reason).to.eql("count")
const records=pm.response.messages
pm.expect(records[0].key).to.be.undefined
pm.expect(records[1].value.id).to.eql(Number(pm.environment.get("id")))
pm.expect(records[1].key[0]).to.eql(254)
pm.expect(records[1].headers.source).to.eql("app")"#
    }]);
    std::fs::write(dir.path().join("steps.json"), steps.to_string()).unwrap();
    let mut cmd = Command::new(
        std::env::var_os("RUSTSOMNIA_TEST_KAFKA_PYTHON").unwrap_or_else(|| "python".into()),
    );
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    let output = cmd
        .current_dir(dir.path())
        .arg("-c")
        .arg(
            r#"from confluent_kafka import Producer
import json,sys,subprocess
p=Producer({'test.mock.num.brokers':1,'log_level':0})
b=next(iter(p.list_topics(timeout=4).brokers.values()))
assert b.host=='127.0.0.1'
p.produce('orders', b'{"ok":1}',partition=0)
assert p.flush(4)==0
sys.exit(subprocess.run([sys.argv[1],"--kafka","steps.json","--topic","orders","--broker",
    f"kafka://127.0.0.1:{b.port}","--allow-scripts","--allow-writes"],timeout=30).returncode)
"#,
        )
        .arg(env!("CARGO_BIN_EXE_rustsomnia-run"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(String::from_utf8_lossy(&output.stdout).contains("Step 2 passed"));
}
