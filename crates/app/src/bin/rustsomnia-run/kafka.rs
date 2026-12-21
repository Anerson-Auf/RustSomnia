#[path = "kafka_auth.rs"]
mod auth;

use insomnia_ui::workspace_view::batch::KafkaScripts;
use jiff::Timestamp;
use rskafka::{
    client::{
        Client, ClientBuilder,
        partition::{Compression, OffsetAt, UnknownTopicHandling},
    },
    record::Record,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};
use tokio::time::{Instant, timeout, timeout_at};

pub(super) const USAGE: &str = "rustsomnia-run --kafka STEPS.json --broker URL --topic NAME [--topic NAME] --allow-scripts [--allow-writes] [--sasl MECHANISM] [--kafka-ca FILE] [--kafka-cert FILE --kafka-key FILE]";
const INPUT: &str = "Invalid Kafka step";
const DENIED: &str = "Kafka operation outside the approved broker, topics or write permissions";
const TRANSPORT: &str = "Kafka operation failed";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Step {
    mode: Mode,
    request: Value,
    #[serde(default)]
    before: String,
    #[serde(default)]
    on_message: String,
    #[serde(default)]
    after: String,
}
#[derive(Deserialize, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Produce,
    Consume,
}

struct Access {
    broker: String,
    topics: BTreeSet<String>,
    writes: bool,
    security: auth::Security,
}
impl Access {
    fn endpoint(&self) -> Result<(String, bool)> {
        let url = reqwest::Url::parse(&self.broker).map_err(|_| DENIED)?;
        let host = url.host_str().ok_or(DENIED)?;
        let port = url.port().filter(|n| *n != 0).ok_or(DENIED)?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !matches!(url.path(), "" | "/")
        {
            return Err(DENIED);
        }
        let tls = match url.scheme() {
            "kafkas" => true,
            "kafka"
                if host
                    .trim_matches(['[', ']'])
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback()) =>
            {
                false
            }
            _ => return Err("Use kafkas://host:port or kafka://127.0.0.1:port for local tests"),
        };
        Ok((format!("{host}:{port}"), tls))
    }

    fn validate(&self, mode: Mode, req: &Value) -> Result<Vec<String>> {
        if !req.is_object() || req.get("url").is_some_and(|url| url != &self.broker) {
            return Err(DENIED);
        }
        let topics = match mode {
            Mode::Produce if !self.writes => return Err(DENIED),
            Mode::Produce => vec![req["topic"].as_str().ok_or(INPUT)?.to_owned()],
            Mode::Consume => {
                serde_json::from_value::<Vec<String>>(req["topics"].clone()).map_err(|_| INPUT)?
            }
        };
        if topics.is_empty()
            || topics.len() > 16
            || topics.iter().any(|t| !self.topics.contains(t))
            || topics.iter().collect::<BTreeSet<_>>().len() != topics.len()
        {
            return Err(DENIED);
        }
        Ok(topics)
    }

    async fn connect(&self) -> Result<Client> {
        let (addr, _) = self.endpoint()?;
        let builder = ClientBuilder::new(vec![addr])
            .client_id("RustSomnia")
            .max_message_size(4 * 1024 * 1024);
        self.security
            .apply(builder)
            .build()
            .await
            .map_err(|_| TRANSPORT)
    }
}

fn bytes(req: &Value, key: &str) -> Result<Option<Vec<u8>>> {
    if let Some(raw) = req.get(format!("{key}Bytes")) {
        if !req[key].is_null() {
            return Err(INPUT);
        }
        return serde_json::from_value(raw.clone())
            .map(Some)
            .map_err(|_| INPUT);
    }
    Ok(match &req[key] {
        Value::Null => None,
        Value::String(s) => Some(s.as_bytes().to_vec()),
        other => Some(other.to_string().into_bytes()),
    })
}

fn compression(req: &Value) -> Result<Compression> {
    let Some(value) = req.get("compression") else {
        return Ok(Compression::NoCompression);
    };
    match value.as_str().ok_or(INPUT)?.to_ascii_lowercase().as_str() {
        "none" => Ok(Compression::NoCompression),
        "gzip" => Ok(Compression::Gzip),
        "snappy" => Ok(Compression::Snappy),
        "lz4" => Ok(Compression::Lz4),
        "zstd" => Ok(Compression::Zstd),
        _ => Err("Use Kafka compression none, gzip, snappy, lz4 or zstd"),
    }
}

fn record(req: &Value) -> Result<Record> {
    if req
        .get("acknowledgements")
        .is_some_and(|v| v != "all" && v != -1)
    {
        return Err("Use Kafka acknowledgements all");
    }
    let timestamp = match req.get("timestamp") {
        None => Timestamp::now(),
        Some(v) => Timestamp::from_millisecond(v.as_i64().ok_or(INPUT)?).map_err(|_| INPUT)?,
    };
    let mut headers = BTreeMap::new();
    if let Some(input) = req.get("headers") {
        for (k, v) in input.as_object().ok_or(INPUT)? {
            if k.is_empty() || k.len() > 256 || headers.len() >= 128 {
                return Err(INPUT);
            }
            let data = match v {
                Value::String(s) => s.as_bytes().to_vec(),
                other => serde_json::from_value::<Vec<u8>>(other.clone()).map_err(|_| INPUT)?,
            };
            headers.insert(k.clone(), data);
        }
    }
    let record = Record {
        headers,
        timestamp: chrono::DateTime::from_timestamp_millis(timestamp.as_millisecond())
            .ok_or(INPUT)?,
        key: bytes(req, "key")?,
        value: bytes(req, "value")?,
    };
    if record.approximate_size() > 256 * 1024 {
        return Err(INPUT);
    }
    Ok(record)
}

fn message(topic: &str, partition: i32, offset: i64, record: Record) -> Result<Value> {
    if record.approximate_size() > 256 * 1024 {
        return Err("Kafka record exceeds 256 KiB");
    }
    // The driver's UTC type accepts dates outside the runner's Jiff range.
    let timestamp = record.timestamp.timestamp_millis();
    Timestamp::from_millisecond(timestamp).map_err(|_| TRANSPORT)?;
    let mut msg = json!({"topic":topic,"partition":partition,"offset":offset,"timestamp":timestamp,"headers":{}});
    for (name, data) in record.headers {
        msg["headers"][name] = match String::from_utf8(data) {
            Ok(s) => s.into(),
            Err(e) => json!(e.into_bytes()),
        };
    }
    for (field, raw) in [("key", record.key), ("value", record.value)] {
        if let Some(raw) = raw {
            match serde_json::from_slice::<Value>(&raw) {
                Ok(value) => msg[field] = value,
                Err(_) => msg[format!("{field}Bytes")] = json!(raw),
            }
        }
    }
    Ok(msg)
}

fn partition(request: &Value) -> Result<Option<i32>> {
    request
        .get("partition")
        .map(|v| v.as_u64().and_then(|n| i32::try_from(n).ok()).ok_or(INPUT))
        .transpose()
}

async fn partitions(
    client: &Client,
    topics: &[String],
    selected: Option<i32>,
) -> Result<Vec<(String, i32)>> {
    let catalog = client.list_topics().await.map_err(|_| TRANSPORT)?;
    let mut result = Vec::new();
    for topic in topics {
        let entry = catalog
            .iter()
            .find(|t| &t.name == topic)
            .ok_or("Unknown Kafka topic")?;
        if entry.partitions.is_empty() || selected.is_some_and(|p| !entry.partitions.contains(&p)) {
            return Err("Unknown Kafka partition");
        }
        for &p in &entry.partitions {
            if selected.is_none_or(|n| n == p) {
                if result.len() >= 64 {
                    return Err("Select up to 64 partitions");
                }
                result.push((topic.clone(), p));
            }
        }
    }
    Ok(result)
}

async fn produce(
    client: &Client,
    topics: &[String],
    req: &Value,
    record: Record,
    codec: Compression,
) -> Result<Value> {
    let partitions = partitions(client, topics, partition(req)?).await?;
    let (topic, p) = partitions.first().ok_or(INPUT)?;
    let output = client
        .partition_client(topic, *p, UnknownTopicHandling::Error)
        .await
        .map_err(|_| TRANSPORT)?;
    let at = record.timestamp.timestamp_millis();
    let offsets = output
        .produce(vec![record], codec)
        .await
        .map_err(|_| TRANSPORT)?;
    Ok(
        json!({"topic":topic,"partition":p,"offset":offsets.first().ok_or(TRANSPORT)?,"timestamp":at}),
    )
}

enum Stop {
    Count(usize),
    Duration(Duration),
    Idle(Duration),
}
impl Stop {
    fn parse(value: &Value) -> Result<Self> {
        let n = value["value"].as_u64().ok_or(INPUT)?;
        match value["type"].as_str() {
            Some("count") if (1..=128).contains(&n) => Ok(Self::Count(n as usize)),
            Some("duration") if (1..=60000).contains(&n) => {
                Ok(Self::Duration(Duration::from_millis(n)))
            }
            Some("idleTimeout") if (1..=60000).contains(&n) => {
                Ok(Self::Idle(Duration::from_millis(n)))
            }
            _ => Err(INPUT),
        }
    }
    fn deadline(&self, start: Instant, last: Instant) -> (Instant, &'static str) {
        match self {
            Self::Duration(t) => (start + *t, "duration"),
            Self::Idle(t) => (last + *t, "idleTimeout"),
            Self::Count(_) => (start + Duration::from_secs(60), "timeout"),
        }
    }
}

async fn consume(
    client: &Client,
    topics: &[String],
    req: &Value,
    stop: Stop,
    scripts: &mut KafkaScripts,
    source: &str,
) -> Result<Value> {
    let mut cursors = Vec::new();
    for (topic, p) in partitions(client, topics, partition(req)?).await? {
        let reader = client
            .partition_client(topic, p, UnknownTopicHandling::Error)
            .await
            .map_err(|_| TRANSPORT)?;
        let start = &req["startPosition"];
        let offset = match &start["type"] {
            Value::Null if start.is_null() => reader
                .get_offset(OffsetAt::Latest)
                .await
                .map_err(|_| TRANSPORT)?,
            v if v == "latest" => reader
                .get_offset(OffsetAt::Latest)
                .await
                .map_err(|_| TRANSPORT)?,
            v if v == "beginning" => reader
                .get_offset(OffsetAt::Earliest)
                .await
                .map_err(|_| TRANSPORT)?,
            v if v == "offset" => start["offset"].as_i64().filter(|x| *x >= 0).ok_or(INPUT)?,
            _ => return Err(INPUT),
        };
        cursors.push((reader, offset));
    }
    let start = Instant::now();
    let mut last = start;
    let mut messages = Vec::new();
    let mut budget = 2 * 1024 * 1024usize;
    let reason = 'read: loop {
        for (reader, offset) in &mut cursors {
            let (until, reason) = stop.deadline(start, last);
            if Instant::now() >= until {
                break 'read reason;
            }
            let records =
                match timeout_at(until, reader.fetch_records(*offset, 1..524288, 100)).await {
                    Ok(Ok((records, _))) => records,
                    Ok(Err(_)) => return Err(TRANSPORT),
                    Err(_) => break 'read reason,
                };
            for entry in records {
                let (until, reason) = stop.deadline(start, last);
                if Instant::now() >= until {
                    break 'read reason;
                }
                if entry.offset < *offset {
                    continue;
                }
                *offset = entry.offset.checked_add(1).ok_or(TRANSPORT)?;
                let msg = message(
                    reader.topic(),
                    reader.partition(),
                    entry.offset,
                    entry.record,
                )?;
                budget = budget
                    .checked_sub(msg.to_string().len())
                    .ok_or("Kafka messages exceed 2 MiB")?;
                if messages.len() >= 128 {
                    return Err("Kafka consume exceeds 128 records");
                }
                if !source.trim().is_empty() {
                    scripts
                        .invoke("message", source, req, Value::Null, msg.clone())
                        .await?
                        .ok_or(INPUT)?;
                }
                messages.push(msg);
                last = Instant::now();
                if matches!(stop, Stop::Count(count) if messages.len() == count) {
                    break 'read "count";
                }
            }
        }
    };
    if reason == "timeout" {
        return Err("Kafka record count was not reached");
    }
    Ok(json!({"messages":messages,"reason":reason}))
}

async fn step(step: Step, access: &Access, scripts: &mut KafkaScripts) -> Result<bool> {
    let (before, after) = match step.mode {
        Mode::Produce => ("beforeProduce", "afterProduce"),
        Mode::Consume => ("beforeConsume", "afterConsume"),
    };
    let mut req = step.request;
    req["url"] = json!(access.broker);
    let Some(req) = scripts
        .invoke(before, &step.before, &req, Value::Null, Value::Null)
        .await?
    else {
        return Ok(false);
    };
    if req["url"] != access.broker {
        return Err(DENIED);
    }
    let topics = access.validate(step.mode, &req)?;
    let response = match step.mode {
        Mode::Produce => {
            let codec = compression(&req)?;
            let record = record(&req)?;
            let result = async {
                let client = access.connect().await?;
                produce(&client, &topics, &req, record, codec).await
            }
            .await;
            match result {
                Ok(reply) => reply,
                Err(e) => {
                    scripts
                        .invoke(
                            after,
                            &step.after,
                            &req,
                            json!({"error":{"message":e}}),
                            Value::Null,
                        )
                        .await?;
                    return Err(e);
                }
            }
        }
        Mode::Consume => {
            let stop = Stop::parse(&req["stopAfter"])?;
            let client = access.connect().await?;
            consume(&client, &topics, &req, stop, scripts, &step.on_message).await?
        }
    };
    scripts
        .invoke(after, &step.after, &req, response, Value::Null)
        .await?
        .ok_or(INPUT)?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn broker_policy_requires_tls_away_from_loopback() {
        for broker in [
            "kafka://example.test:9092",
            "kafkas://user@host:9092",
            "kafkas://host:9092/x",
            "kafka://127.0.0.1:0",
        ] {
            let a = Access {
                broker: broker.to_string(),
                topics: BTreeSet::new(),
                writes: false,
                security: auth::Security::default(),
            };
            assert!(a.endpoint().is_err());
        }
    }

    #[test]
    fn record_timestamps_round_trip_as_unix_milliseconds() {
        let min = Timestamp::MIN.as_millisecond();
        let max = Timestamp::MAX.as_millisecond();
        for ms in [min, -1234, -1, 0, 1, 1_734_567_890_123, max] {
            let item = record(&json!({"timestamp": ms})).unwrap();
            assert_eq!(message("events", 0, 1, item).unwrap()["timestamp"], ms);
        }
        for bad in [
            json!(i64::MIN),
            json!(min - 1),
            json!(max + 1),
            json!(i64::MAX),
            json!(1.5),
            json!("123"),
        ] {
            assert!(record(&json!({"timestamp": bad})).is_err());
        }
    }

    #[test]
    fn rejects_broker_timestamps_outside_the_runner_range() {
        for ms in [
            Timestamp::MIN.as_millisecond() - 1,
            Timestamp::MAX.as_millisecond() + 1,
        ] {
            let mut item = record(&json!({})).unwrap();
            item.timestamp = chrono::DateTime::from_timestamp_millis(ms).unwrap();
            assert_eq!(message("events", 0, 1, item), Err(TRANSPORT));
        }
    }

    #[test]
    fn bounded_intervals_and_raw_message_bytes() {
        for value in [
            json!({"type":"count","value":129}),
            json!({"type":"duration","value":0}),
            json!({"type":"idleTimeout","value":60001}),
        ] {
            assert!(Stop::parse(&value).is_err())
        }
        let msg = message(
            "orders",
            0,
            1,
            record(&json!({"valueBytes":[0,255]})).unwrap(),
        )
        .unwrap();
        assert_eq!(msg["valueBytes"], json!([0, 255]));
        assert!(msg.get("key").is_none());
    }
}

pub(super) async fn run(mut args: impl Iterator<Item = String>) -> Result<bool> {
    let file = args.next().ok_or(USAGE)?;
    let mut access = Access {
        broker: String::new(),
        topics: BTreeSet::new(),
        writes: false,
        security: auth::Security::default(),
    };
    let mut auth = auth::Settings::default();
    let mut scripts = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--topic" => {
                let topic = args.next().ok_or(USAGE)?;
                if topic.is_empty()
                    || topic.len() > 249
                    || topic.starts_with("__")
                    || !topic
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                {
                    return Err(USAGE);
                }
                access.topics.insert(topic);
            }
            "--broker" if access.broker.is_empty() => access.broker = args.next().ok_or(USAGE)?,
            "--sasl" if auth.mechanism.is_none() => {
                auth.mechanism = Some(args.next().ok_or(USAGE)?)
            }
            "--kafka-ca" if auth.ca.is_none() => auth.ca = Some(args.next().ok_or(USAGE)?),
            "--kafka-cert" if auth.cert.is_none() => auth.cert = Some(args.next().ok_or(USAGE)?),
            "--kafka-key" if auth.key.is_none() => auth.key = Some(args.next().ok_or(USAGE)?),
            "--allow-writes" => access.writes = true,
            "--allow-scripts" => scripts = true,
            _ => return Err(USAGE),
        }
    }
    if !scripts || access.topics.is_empty() {
        return Err(USAGE);
    }
    access.security = auth.configure(access.endpoint()?.1)?;
    let steps: Vec<Step> =
        serde_json::from_slice(&super::read(&file, 2 * 1024 * 1024)?).map_err(|_| INPUT)?;
    if !(1..=64).contains(&steps.len()) {
        return Err(INPUT);
    }
    let mut sources = Vec::new();
    for s in &steps {
        if !s.request.is_object() || matches!(s.mode, Mode::Produce) && !s.on_message.is_empty() {
            return Err(INPUT);
        }
        access.validate(s.mode, &s.request)?;
        if matches!(s.mode, Mode::Produce) {
            compression(&s.request)?;
        }
        sources.extend([s.before.clone(), s.on_message.clone(), s.after.clone()]);
    }
    KafkaScripts::validate(&sources).await?;
    let mut scripts = KafkaScripts::default();
    for (i, s) in steps.into_iter().enumerate() {
        let sent = timeout(Duration::from_secs(90), step(s, &access, &mut scripts))
            .await
            .map_err(|_| "Kafka step timed out")??;
        println!("Step {} {}", i + 1, if sent { "passed" } else { "skipped" });
    }
    Ok(true)
}
