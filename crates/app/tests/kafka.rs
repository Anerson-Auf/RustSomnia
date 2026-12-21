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
fn rejects_authentication_over_plaintext_before_scripts_or_io() {
    for flags in [
        ["--sasl", "PLAIN"],
        ["--sasl", "SCRAM-SHA-256"],
        ["--sasl", "SCRAM-SHA-512"],
        ["--sasl", "OAUTHBEARER"],
        ["--kafka-ca", "missing.pem"],
        ["--kafka-key", "missing.pem"],
    ] {
        let out = run(json!([]), &["--allow-scripts", flags[0], flags[1]], 2);
        assert!(out.contains("require kafkas://"), "{out}");
    }
}

#[test]
fn validates_credentials_without_echoing_them_or_starting_a_worker() {
    for (flag, value, reason) in [
        ("--sasl", "plain", "invalid Kafka credentials"),
        ("--sasl", "scram-sha-256", "invalid Kafka credentials"),
        ("--sasl", "scram-sha-512", "invalid Kafka credentials"),
        ("--sasl", "oauthbearer", "invalid Kafka credentials"),
        ("--sasl", "unknown", "Use plain"),
        ("--kafka-cert", "missing.pem", "together"),
        ("--kafka-key", "missing.pem", "together"),
        ("--kafka-ca", "missing.pem", "trust store"),
    ] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_rustsomnia-run"));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x08000000);
        }
        let out = cmd
            .args([
                "--kafka",
                "missing.json",
                "--topic",
                "orders",
                "--allow-scripts",
                "--broker",
                "kafkas://127.0.0.1:1",
                flag,
                value,
            ])
            .env("RUSTSOMNIA_KAFKA_USERNAME", "fixture-only")
            .env("RUSTSOMNIA_KAFKA_PASSWORD", "")
            .env("RUSTSOMNIA_KAFKA_TOKEN", "fixture-only invalid")
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2));
        assert!(err.contains(reason), "{err}");
        assert!(!err.contains("fixture-only") && out.stdout.is_empty());
    }
}

#[test]
fn rejects_an_invalid_codec_in_a_later_step_before_the_first_send() {
    let steps = json!([
        {"mode":"produce","request":{"topic":"orders","compression":"gzip"}},
        {"mode":"produce","request":{"topic":"orders","compression":"unknown"}}
    ]);
    let result = run(steps, &["--allow-scripts", "--allow-writes"], 2);
    assert!(result.contains("Use Kafka compression"), "{result}");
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
    let mut steps = json!([{
        "mode":"produce","request":{"topic":"orders","partition":0,"timestamp":1_734_567_890_123_i64,"value":{"id":123},"headers":{"source":"app"}},
        "before":r#"pm.expect(pm.info.eventName).to.eql("beforeProduce")
pm.request.key=Uint8Array.of(254,255)
pm.request.value.id+=1
pm.environment.set("id",String(pm.request.value.id))"#,
        "after":r#"pm.expect(pm.info.eventName).to.eql("afterProduce")
pm.expect(pm.response.topic).to.eql("orders")
pm.expect(pm.response.partition).to.eql(0)
pm.expect(pm.response.timestamp).to.eql(1734567890123)
pm.expect(pm.response.offset).to.be.at.least(0)"#
    },{
        "mode":"consume","request":{"topics":["orders"],"partition":0,"stopAfter":{"type":"count","value":2}},
        "before":r#"pm.expect(pm.info.eventName).to.eql("beforeConsume")
    pm.request.startPosition={type:"beginning"}"#,
        "onMessage":r#"pm.expect(pm.info.eventName).to.eql("message")
pm.expect(pm.message.topic).to.eql("orders")
pm.environment.set("seen",String(Number(pm.environment.get("seen")||0)+1))"#,
        "after":r#"pm.expect(pm.info.eventName).to.eql("afterConsume")
pm.expect(pm.environment.get("seen")).to.eql("6")
pm.expect(pm.response.reason).to.eql("count")
const records=pm.response.messages
pm.expect(records[0].key).to.be.undefined
pm.expect(records[5].value.id).to.eql(Number(pm.environment.get("id")))
for (let i=1;i<=5;i++) {
    pm.expect(records[i].value.id).to.eql(123+i)
    pm.expect(records[i].timestamp).to.eql(1734567890123)
    pm.expect(records[i].key[0]).to.eql(254)
    pm.expect(records[i].headers.source).to.eql("app")
}"#
    }]);
    let mut cases = Vec::new();
    for (i, codec) in ["none", "gzip", "snappy", "lz4", "zstd"]
        .into_iter()
        .enumerate()
    {
        let mut send = steps[0].clone();
        send["request"]["value"]["id"] = json!(123 + i);
        if i % 2 == 0 {
            send["request"]["compression"] = json!(codec);
        } else {
            send["before"] = json!(format!(
                "pm.request.compression='{codec}'\n{}",
                send["before"].as_str().unwrap()
            ));
        }
        cases.push(send);
    }
    let receive = steps.get_mut(1).unwrap();
    receive["request"]["stopAfter"]["value"] = json!(6);
    cases.push(receive.take());
    std::fs::write(
        dir.path().join("steps.json"),
        serde_json::to_vec(&cases).unwrap(),
    )
    .unwrap();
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
    assert!(String::from_utf8_lossy(&output.stdout).contains("Step 6 passed"));
}
