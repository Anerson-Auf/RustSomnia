# Kafka script checks

Build the optional Kafka client and [install the Postman sandbox](javascript.md#postman-sandbox). The CLI reads a JSON array of steps. Keep the broker and approved topics on the command line. Scripts cannot change which cluster you select or grant permission to write.

```powershell
cargo build --locked -p insomnia-app --bin rustsomnia-run --features kafka
rustsomnia-run --kafka checks.json --broker kafka://127.0.0.1:9092 --topic orders --allow-scripts --allow-writes
```

Use a dedicated test topic. This example writes a record to partition 0, keeps its offset and reads it back.

```json
[
  {
    "mode": "produce",
    "request": {"topic": "orders", "partition": 0, "value": {"id": 41}},
    "before": "pm.request.value.id += 1",
    "after": "pm.environment.set('offset', String(pm.response.offset))"
  },
  {
    "mode": "consume",
    "request": {
      "topics": ["orders"],
      "partition": 0,
      "stopAfter": {"type": "count", "value": 1}
    },
    "before": "pm.request.startPosition = {type:'offset', offset:Number(pm.environment.get('offset'))}",
    "onMessage": "pm.expect(pm.message.value.id).to.eql(42)",
    "after": "pm.expect(pm.response.messages).to.have.lengthOf(1)"
  }
]
```

`before` runs before connecting. Change `pm.request` or call `pm.execution.skipRequest()` there. Produce requires `--allow-writes`. Its `after` script sees the acknowledgement or a failure in `pm.response.error`. A broker error fails the step even when the script handles it. An assertion failure cannot undo a write.

A consumer starts at `latest` by default. Choose `beginning` or `offset` in `startPosition.type` to read retained data. Each record runs `onMessage`. The final `after` sees `pm.response.messages` and `reason`. Use `count` for 1 to 128 records, or `duration` or `idleTimeout` for 1 to 60,000 milliseconds. Offsets stay local. No consumer group is created.

For outgoing data, strings become UTF-8, objects become JSON and a script can assign a `Uint8Array`. In a JSON file use `keyBytes` or `valueBytes` for a byte array. A received JSON value is decoded, other bytes become a `Uint8Array`. Missing keys stay undefined. Headers are a map of names to strings or byte arrays. Timestamps use Unix milliseconds.

## Limits

- Use `kafkas://host:port` with system TLS roots or a literal loopback IP for a plaintext bootstrap server. Only use trusted clusters. The client follows broker addresses from cluster metadata. This mode supports clusters without SASL.
- Topics must already exist. Repeat `--topic` for each one. The producer uses the first partition if omitted. Use `acknowledgements` set to `all` and `compression` set to `none`. Unsupported settings fail before producing. Use uncompressed records for consumption.
- One invocation accepts 64 steps, 128 KiB of scripts and 2 MiB of input. Each step has 90 seconds, up to 16 topics, 64 partitions and 2 MiB of decoded messages. A record is limited to 256 KiB. Variables live for this invocation. Kafka scripts have no HTTP bridge.

To run the loopback integration test, use a Python environment with `confluent-kafka` and run `cargo test --locked -p insomnia-app --features kafka --test kafka -- --include-ignored`. Set `RUSTSOMNIA_TEST_KAFKA_PYTHON` to select the interpreter. The test starts an in-process mock broker and uses a separate CLI process.
