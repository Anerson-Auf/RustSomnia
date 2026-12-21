# Kafka script checks

The optional Kafka feature uses the workspace Rust version. Cargo pins [jitpomi-rskafka 0.6.0](https://crates.io/crates/jitpomi-rskafka/0.6.0), a third-party crates.io build of [influxdata/rskafka at 05b54f7](https://github.com/influxdata/rskafka/commit/05b54f742451bc1a9a032095677e0b4359671b50). The runner and the driver both use Jiff for signed Unix millisecond timestamps. Before updating this pin, compare the crate’s `src/`, dependencies and features with the upstream revision listed in its `JITPOMI-SOURCE.md`.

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
    "request": {"topic": "orders", "partition": 0, "compression": "gzip", "value": {"id": 41}},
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

## Compression

Set `request.compression` in a produce step or assign `pm.request.compression = "lz4"` in its `before` script. Choose `none` (default), `gzip`, `snappy`, `lz4` or `zstd`. Use a codec supported by the target broker. Consumers read the codec from each record batch. A topic can contain a mix of codecs.

## Broker authentication

Use `kafkas://` for every authenticated connection, including loopback. The CLI verifies the certificate chain and the broker hostname. By default it trusts the system roots. Pass `--kafka-ca roots.pem` to restrict trust to a PEM bundle, and `--kafka-cert client.pem --kafka-key client.key` for mutual TLS. The client certificate and unencrypted PEM key must match. Protect the key with filesystem permissions.

Set credentials in the parent environment before launching the CLI. Keep them out of the steps file and command line.

| Option | Environment variables |
| --- | --- |
| `--sasl plain` | `RUSTSOMNIA_KAFKA_USERNAME` and `RUSTSOMNIA_KAFKA_PASSWORD` |
| `--sasl scram-sha-256` or `--sasl scram-sha-512` | The same username and password |
| `--sasl aws-msk-iam` | `RUSTSOMNIA_KAFKA_AWS_REGION`, `RUSTSOMNIA_KAFKA_AWS_ACCESS_KEY_ID`, `RUSTSOMNIA_KAFKA_AWS_SECRET_ACCESS_KEY`, optional `RUSTSOMNIA_KAFKA_AWS_SESSION_TOKEN` |
| `--sasl oauth2` | `RUSTSOMNIA_KAFKA_TOKEN_URL`, `RUSTSOMNIA_KAFKA_CLIENT_ID`, `RUSTSOMNIA_KAFKA_CLIENT_SECRET`, optional `RUSTSOMNIA_KAFKA_SCOPE` |
| `--sasl oauth2-refresh` | The OAuth client settings plus `RUSTSOMNIA_KAFKA_REFRESH_TOKEN` |
| `--sasl oauthbearer` | `RUSTSOMNIA_KAFKA_TOKEN` containing an access token without the Bearer prefix |

```powershell
rustsomnia-run --kafka checks.json --broker kafkas://broker.example.org:9093 --topic orders --sasl scram-sha-512 --kafka-ca roots.pem --allow-scripts
```

For [Amazon MSK IAM](https://docs.aws.amazon.com/msk/latest/developerguide/configure-clients-for-iam-access-control.html), use the cluster's IAM bootstrap address and region. Runner signs a 15-minute Connect token locally for each SASL connection and sends it through OAUTHBEARER. It never consults AWS profiles or the instance metadata service. Temporary credentials must remain valid during the run.

For a service account, `oauth2` exchanges client credentials at the configured HTTPS token endpoint using HTTP Basic authentication. Set the scope as a space-separated list. The token endpoint uses system trust independently of the broker. Redirects and retries are disabled. The CLI caches Bearer tokens in memory, renewing them 30 seconds before expiry or after one hour at most.

Use `oauth2-refresh` with a dedicated refresh token. If the issuer rotates it, the replacement stays in memory only for this run. The old token may become unusable. For interactive sign-in, supply an access token through `oauthbearer`.

Omit `--sasl` for TLS alone. The process reads credentials once per run. When passing an access token directly, use one valid for the duration of the checks. The JavaScript worker receives neither the process environment nor the TLS configuration.

## Limits

- Use `kafkas://host:port` with system TLS roots or a literal loopback IP for a plaintext bootstrap server. Only use trusted clusters. The client follows broker addresses from cluster metadata.
- Topics must already exist. Repeat `--topic` for each one. The producer uses the first partition if omitted. Use `acknowledgements` set to `all`. Runner validates compression before the run and after script edits.
- One invocation accepts 64 steps, 128 KiB of scripts and 2 MiB of input. Each step has 90 seconds, up to 16 topics, 64 partitions and 2 MiB of decoded messages. A record is limited to 256 KiB. Variables live for this invocation. Kafka scripts have no HTTP bridge.

To run the loopback integration test, use a Python environment with `confluent-kafka` and run `cargo test --locked -p insomnia-app --features kafka --test kafka -- --include-ignored`. Set `RUSTSOMNIA_TEST_KAFKA_PYTHON` to select the interpreter. The test starts an in-process mock broker and uses a separate CLI process.
