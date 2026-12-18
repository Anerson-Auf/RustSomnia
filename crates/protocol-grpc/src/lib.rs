//! Dynamic gRPC requests from local descriptors or server reflection.
mod live;
mod options;
pub use live::{StreamCall, Writer};
pub use options::{CallOptions, Reply};
use prost::Message;
use prost_reflect::{DescriptorPool, DynamicMessage, MessageDescriptor, MethodDescriptor};
use prost_types::{FileDescriptorProto, FileDescriptorSet};
use protox::file::{ChainFileResolver, File, FileResolver, GoogleFileResolver};
use serde_json::Value;
use std::{collections::BTreeMap, io::Read, path::PathBuf, time::Duration};
use tonic::{
    Request, Status,
    client::Grpc,
    codec::{Codec, DecodeBuf, Decoder, EncodeBuf, Encoder},
    transport::{Channel, ClientTlsConfig, Endpoint},
};
use tonic_reflection::pb::v1::{
    ServerReflectionRequest, server_reflection_client::ServerReflectionClient,
    server_reflection_request::MessageRequest, server_reflection_response::MessageResponse,
};

const MAX: usize = 4 * 1024 * 1024;
const MAX_MESSAGES: usize = 128;
const INVALID: &str = "Invalid or incomplete protobuf schema";
type Result<T> = std::result::Result<T, String>;

struct Selected(BTreeMap<String, String>);
impl FileResolver for Selected {
    fn open_file(&self, name: &str) -> std::result::Result<File, protox::Error> {
        let src = self
            .0
            .get(name)
            .ok_or_else(|| protox::Error::file_not_found(name))?;
        File::from_source(name, src)
    }
}

/// A schema can import well-known types and other files explicitly selected alongside it.
pub fn local(files: Vec<PathBuf>) -> Result<Schema> {
    if let [file] = files.as_slice()
        && file
            .extension()
            .and_then(|v| v.to_str())
            .is_some_and(|ext| matches!(ext, "binpb" | "protoset" | "fds"))
    {
        let mut bytes = Vec::new();
        std::fs::File::open(file)
            .and_then(|f| f.take((MAX + 1) as u64).read_to_end(&mut bytes))
            .map_err(|_| INVALID)?;
        return Schema::from_descriptor(&bytes);
    }
    let mut selected = BTreeMap::new();
    if files.is_empty() || files.len() > 64 {
        return Err("Choose up to 64 .proto files".into());
    }
    let mut remaining = MAX;
    for path in files {
        let name = path
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| s.ends_with(".proto"))
            .ok_or("Choose .proto files")?;
        let mut src = String::new();
        std::fs::File::open(&path)
            .and_then(|f| f.take((remaining + 1) as u64).read_to_string(&mut src))
            .map_err(|_| "Cannot read .proto file")?;
        remaining = remaining
            .checked_sub(src.len())
            .ok_or("Schema exceeds 4 MiB")?;
        if selected.insert(name.to_owned(), src).is_some() {
            return Err("Use unique file names".into());
        }
    }
    compile(selected)
}

fn compile(sources: BTreeMap<String, String>) -> Result<Schema> {
    let names: Vec<_> = sources.keys().cloned().collect();
    let mut resolver = ChainFileResolver::new();
    resolver.add(Selected(sources));
    resolver.add(GoogleFileResolver::new());
    let mut compiler = protox::Compiler::with_file_resolver(resolver);
    compiler.open_files(names).map_err(|_| INVALID)?;
    Schema::new(compiler.descriptor_pool())
}

#[derive(Clone)]
pub struct Schema {
    pool: DescriptorPool,
    methods: BTreeMap<String, MethodDescriptor>,
}
impl Schema {
    fn new(pool: DescriptorPool) -> Result<Self> {
        let mut methods = BTreeMap::new();
        for service in pool.services() {
            for m in service.methods() {
                let name = format!("{}/{}", service.full_name(), m.name());
                if methods.len() >= 10000 || name.len() > 512 {
                    return Err("Too many methods or method name too long".into());
                }
                methods.insert(name, m);
            }
        }
        if methods.is_empty() {
            return Err("No callable gRPC methods".into());
        }
        Ok(Self { methods, pool })
    }
    pub fn from_descriptor(bytes: &[u8]) -> Result<Self> {
        if bytes.len() > MAX {
            return Err("Schema exceeds 4 MiB".into());
        }
        Self::new(DescriptorPool::decode(bytes).map_err(|_| INVALID)?)
    }
    pub fn descriptor(&self) -> Result<Vec<u8>> {
        let bytes = self.pool.encode_to_vec();
        if bytes.len() > MAX {
            return Err("Schema exceeds 4 MiB".into());
        }
        Ok(bytes)
    }
    pub fn methods(&self) -> impl Iterator<Item = &str> {
        self.methods.keys().map(String::as_str)
    }
    pub fn validate_batch(&self, address: &str, name: &str, text: &str) -> Result<()> {
        origin(address)?;
        let method = self.methods.get(name).ok_or("Select a method")?;
        messages(method, text).map(|_| ())
    }

    pub fn signature(&self, name: &str) -> Option<String> {
        let m = self.methods.get(name)?;
        Some(format!(
            "{}{} → {}{}",
            if m.is_client_streaming() {
                "stream "
            } else {
                ""
            },
            m.input().name(),
            if m.is_server_streaming() {
                "stream "
            } else {
                ""
            },
            m.output().name()
        ))
    }
}

fn origin(address: &str) -> Result<url::Url> {
    let invalid = "Enter an http or https server origin";
    let url = url::Url::parse(address.trim()).map_err(|_| invalid)?;
    if !matches!(url.scheme(), "http" | "https")
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
        || url.password().is_some()
        || !url.username().is_empty()
    {
        return Err(invalid.into());
    }
    Ok(url)
}
async fn connect(address: &str) -> Result<Channel> {
    let invalid = "Enter an http or https server origin";
    let url = origin(address)?;
    let mut endpoint = Endpoint::from_shared(url.origin().ascii_serialization())
        .map_err(|_| invalid)?
        .connect_timeout(Duration::from_secs(8));
    if url.scheme() == "https" {
        endpoint = endpoint
            .tls_config(ClientTlsConfig::new().with_native_roots())
            .map_err(|_| "Cannot configure TLS")?;
    }
    endpoint
        .connect()
        .await
        .map_err(|_| "Cannot connect to gRPC server".into())
}
fn status(error: Status) -> String {
    format!("gRPC {:?}", error.code())
}

async fn lookup(
    client: &mut ServerReflectionClient<Channel>,
    message: MessageRequest,
) -> Result<MessageResponse> {
    let request = ServerReflectionRequest {
        host: String::new(),
        message_request: Some(message),
    };
    let mut stream = client
        .server_reflection_info(tokio_stream::iter([request]))
        .await
        .map_err(status)?
        .into_inner();
    stream
        .message()
        .await
        .map_err(status)?
        .and_then(|m| m.message_response)
        .ok_or_else(|| INVALID.into())
}

/// Discover service descriptors through gRPC reflection v1.
pub async fn reflect(address: &str) -> Result<Schema> {
    let mut client = ServerReflectionClient::new(connect(address).await?);
    let MessageResponse::ListServicesResponse(list) =
        lookup(&mut client, MessageRequest::ListServices(String::new())).await?
    else {
        return Err("Reflection v1 is unavailable".into());
    };
    if list.service.len() > 128 {
        return Err("Reflection exceeds 128 services".into());
    }
    let mut files = BTreeMap::new();
    let mut remaining = MAX;
    for service in list.service {
        if service.name.starts_with("grpc.reflection.") {
            continue;
        }
        let MessageResponse::FileDescriptorResponse(set) = lookup(
            &mut client,
            MessageRequest::FileContainingSymbol(service.name),
        )
        .await?
        else {
            return Err(INVALID.into());
        };
        for bytes in set.file_descriptor_proto {
            let file = FileDescriptorProto::decode(bytes.as_slice()).map_err(|_| INVALID)?;
            let name = file.name().to_owned();
            if let Some(previous) = files.get(&name) {
                if previous != &file {
                    return Err(INVALID.into());
                }
                continue;
            }
            remaining = remaining
                .checked_sub(bytes.len())
                .ok_or("Schema exceeds 4 MiB")?;
            if files.len() >= 256 {
                return Err("Too many descriptors".into());
            }
            files.insert(name, file);
        }
    }
    let pool = DescriptorPool::from_file_descriptor_set(FileDescriptorSet {
        file: files.into_values().collect(),
    })
    .map_err(|_| INVALID)?;
    Schema::new(pool)
}

#[derive(Clone)]
struct DynamicCodec(MessageDescriptor);
impl Codec for DynamicCodec {
    type Encode = DynamicMessage;
    type Decode = DynamicMessage;
    type Encoder = Self;
    type Decoder = Self;
    fn encoder(&mut self) -> Self {
        self.clone()
    }
    fn decoder(&mut self) -> Self {
        self.clone()
    }
}
impl Encoder for DynamicCodec {
    type Item = DynamicMessage;
    type Error = Status;
    fn encode(
        &mut self,
        item: DynamicMessage,
        dst: &mut EncodeBuf<'_>,
    ) -> std::result::Result<(), Status> {
        item.encode(dst)
            .map_err(|_| Status::invalid_argument("Invalid request"))
    }
}
impl Decoder for DynamicCodec {
    type Item = DynamicMessage;
    type Error = Status;
    fn decode(
        &mut self,
        src: &mut DecodeBuf<'_>,
    ) -> std::result::Result<Option<DynamicMessage>, Status> {
        DynamicMessage::decode(self.0.clone(), src)
            .map(Some)
            .map_err(|_| Status::data_loss("Invalid response"))
    }
}

fn messages(method: &MethodDescriptor, text: &str) -> Result<Vec<DynamicMessage>> {
    if text.len() > 1024 * 1024 {
        return Err("Request exceeds 1 MiB".into());
    }
    let value: Value = serde_json::from_str(text).map_err(|_| "Invalid JSON")?;
    let values = if method.is_client_streaming() {
        let Value::Array(values) = value else {
            return Err("Enter an array for a client stream".into());
        };
        values
    } else {
        vec![value]
    };
    if values.len() > MAX_MESSAGES {
        return Err("Limit streams to 128 messages".into());
    }
    values
        .into_iter()
        .map(|value| {
            DynamicMessage::deserialize(method.input(), value)
                .map_err(|_| "JSON does not match the request type".into())
        })
        .collect()
}

/// Dispatch one unary call or a finite sequence of client messages. Drop the future to cancel.
pub async fn invoke(schema: &Schema, address: &str, name: &str, text: &str) -> Result<String> {
    Ok(
        invoke_with(schema, address, name, text, CallOptions::default())
            .await?
            .json,
    )
}

pub async fn invoke_with(
    schema: &Schema,
    address: &str,
    name: &str,
    text: &str,
    options: CallOptions,
) -> Result<Reply> {
    Ok(
        invoke_sequence(schema, address, name, text, options, Sequence::default())
            .await?
            .reply,
    )
}

/// Finite input, optional request pacing and an explicit prefix for long-lived server streams.
#[derive(Clone, Copy, Default)]
pub struct Sequence {
    pub take: Option<usize>,
    pub gap: Duration,
    pub wait_for_reply: bool,
}
impl Sequence {
    fn validate(&self, m: &MethodDescriptor) -> Result<()> {
        if self.take.is_some_and(|n| {
            !(1..=MAX_MESSAGES).contains(&n) || !m.is_server_streaming() || m.is_client_streaming()
        }) {
            return Err("Sample 1 to 128 replies from a server stream".into());
        }
        if self.wait_for_reply && !(m.is_server_streaming() && m.is_client_streaming()) {
            return Err("Reply pacing requires bidirectional streaming".into());
        }
        if !self.gap.is_zero() && (!m.is_client_streaming() || self.gap > Duration::from_secs(60)) {
            return Err("Use a message interval from 0 to 60000 ms".into());
        }
        Ok(())
    }
}

pub struct SequenceReply {
    pub reply: Reply,
    pub sent: usize,
    pub received: usize,
    pub first_ms: Option<u64>,
    pub sampled: bool,
    pub sent_at: Vec<u64>,
    pub received_at: Vec<u64>,
}

pub async fn invoke_sequence(
    schema: &Schema,
    address: &str,
    name: &str,
    text: &str,
    options: CallOptions,
    sequence: Sequence,
) -> Result<SequenceReply> {
    invoke_observed(schema, address, name, text, options, sequence, None).await
}

/// Runs inline so a failed message check cancels the stream before the next paced send.
pub trait Observer: Send {
    fn message<'a>(
        &'a mut self,
        json: &'a [u8],
        timestamp: u64,
        sent: &'a [u64],
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<()>> + Send + 'a>>;
}

fn timestamp() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub async fn invoke_observed(
    schema: &Schema,
    address: &str,
    name: &str,
    text: &str,
    options: CallOptions,
    sequence: Sequence,
    observer: Option<&mut dyn Observer>,
) -> Result<SequenceReply> {
    let limit = options.limit;
    options::bounded(
        limit,
        invoke_inner(schema, address, name, text, options, sequence, observer),
    )
    .await
}

async fn invoke_inner(
    schema: &Schema,
    address: &str,
    name: &str,
    text: &str,
    options: CallOptions,
    sequence: Sequence,
    mut observer: Option<&mut dyn Observer>,
) -> Result<SequenceReply> {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use tokio_stream::StreamExt;
    let start = std::time::Instant::now();
    let method = schema.methods.get(name).ok_or("Select a method")?;
    sequence.validate(method)?;
    let inputs = messages(method, text)?;
    let path = format!("/{name}")
        .parse()
        .map_err(|_| "Invalid method name")?;
    let mut grpc = Grpc::new(connect(address).await?).max_decoding_message_size(MAX);
    grpc.ready()
        .await
        .map_err(|_| "gRPC channel is not ready")?;
    let expected = inputs.len();
    let sent = Arc::new(AtomicUsize::new(0));
    let progress = sent.clone();
    let stamps = observer
        .as_ref()
        .map(|_| Arc::new(std::sync::Mutex::new(Vec::new())));
    let log = stamps.clone();
    let sent_times = || {
        stamps
            .as_ref()
            .map(|s| s.lock().unwrap_or_else(|e| e.into_inner()).clone())
            .unwrap_or_default()
    };
    let mut received_at = vec![];
    let (acks, received) = tokio::sync::watch::channel(0usize);
    // Let tonic pull the next message. No detached producer survives cancellation.
    let requests = tokio_stream::iter(inputs.into_iter().enumerate())
        .then(move |(i, msg)| {
            let mut received = received.clone();
            let progress = progress.clone();
            let log = log.clone();
            async move {
                if i > 0 {
                    if sequence.wait_for_reply
                        && received.wait_for(|count| *count >= i).await.is_err()
                    {
                        return None;
                    }
                    if !sequence.gap.is_zero() {
                        tokio::time::sleep(sequence.gap).await;
                    }
                }
                if received.has_changed().is_err() {
                    return None;
                }
                if let Some(log) = log {
                    log.lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(timestamp());
                }
                progress.fetch_add(1, Ordering::Release);
                Some(msg)
            }
        })
        .map_while(|m| m);
    let reply = grpc
        .streaming(options.wrap(requests), path, DynamicCodec(method.output()))
        .await
        .map_err(status)?;
    let initial = options::display(reply.metadata());
    let mut stream = reply.into_inner();
    use std::io::Write;
    let mut output = BoundedJson(Vec::new());
    let mut count = 0;
    let mut sampled = false;
    let mut first_ms = None;
    const SIZE: &str = "Response exceeds 4 MiB";
    if method.is_server_streaming() {
        output.write_all(b"[\n").map_err(|_| SIZE)?;
    }
    while let Some(value) = stream.message().await.map_err(status)? {
        count += 1;
        if count == 1 {
            first_ms = Some(start.elapsed().as_millis() as u64);
        }
        if sequence.wait_for_reply && count > sent.load(Ordering::Acquire) {
            return Err("Unexpected bidirectional reply count".into());
        }
        if count > MAX_MESSAGES || (!method.is_server_streaming() && count > 1) {
            return Err("Unexpected response count or stream exceeds 128 messages".into());
        }
        if count > 1 {
            output.write_all(b",\n").map_err(|_| SIZE)?;
        }
        let offset = output.0.len();
        let at = observer.as_ref().map(|_| timestamp());
        serde_json::to_writer_pretty(&mut output, &value).map_err(|_| SIZE)?;
        if let (Some(hook), Some(at)) = (observer.as_deref_mut(), at) {
            received_at.push(at);
            hook.message(&output.0[offset..], at, &sent_times()).await?;
        }
        if sequence.wait_for_reply {
            acks.send_replace(count);
        }
        if sequence.take == Some(count) {
            sampled = true;
            break;
        }
    }
    if sequence.take.is_some() && !sampled {
        return Err("Stream ended before the requested sample".into());
    }
    let sent = sent.load(Ordering::Acquire);
    if sent != expected || sequence.wait_for_reply && count != expected {
        return Err("Stream ended before all messages were exchanged".into());
    }
    if method.is_server_streaming() {
        output.write_all(b"\n]").map_err(|_| SIZE)?;
    }
    let bytes = output.0;
    if method.is_server_streaming() || count == 1 {
        let json = String::from_utf8(bytes).map_err(|_| "Invalid JSON".to_owned())?;
        // A sample deliberately stops listening before the final status and trailers.
        let trailers = if sampled {
            None
        } else {
            stream.trailers().await.map_err(status)?
        };
        let metadata = options::finish(initial, trailers);
        Ok(SequenceReply {
            reply: Reply { json, metadata },
            sent,
            received: count,
            first_ms,
            sampled,
            sent_at: sent_times(),
            received_at,
        })
    } else {
        Err("Missing unary response".into())
    }
}

struct BoundedJson(Vec<u8>);
impl std::io::Write for BoundedJson {
    fn write(&mut self, chunk: &[u8]) -> std::io::Result<usize> {
        if chunk.len() > MAX - self.0.len() {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        self.0.extend_from_slice(chunk);
        Ok(chunk.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
