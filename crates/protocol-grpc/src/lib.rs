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
    pub fn validate_unary(&self, name: &str, text: &str) -> Result<()> {
        let method = self.methods.get(name).ok_or("Select a method")?;
        if method.is_client_streaming() || method.is_server_streaming() {
            return Err("Runner accepts unary methods only".into());
        }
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

async fn connect(address: &str) -> Result<Channel> {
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
    let limit = options.limit;
    options::bounded(limit, invoke_inner(schema, address, name, text, options)).await
}

async fn invoke_inner(
    schema: &Schema,
    address: &str,
    name: &str,
    text: &str,
    options: CallOptions,
) -> Result<Reply> {
    let method = schema.methods.get(name).ok_or("Select a method")?;
    let inputs = messages(method, text)?;
    let path = format!("/{name}")
        .parse()
        .map_err(|_| "Invalid method name")?;
    let mut grpc = Grpc::new(connect(address).await?).max_decoding_message_size(MAX);
    grpc.ready()
        .await
        .map_err(|_| "gRPC channel is not ready")?;
    let reply = grpc
        .streaming(
            options.wrap(tokio_stream::iter(inputs)),
            path,
            DynamicCodec(method.output()),
        )
        .await
        .map_err(status)?;
    let initial = options::display(reply.metadata());
    let mut stream = reply.into_inner();
    use std::io::Write;
    let mut output = BoundedJson(Vec::new());
    let mut count = 0;
    const SIZE: &str = "Response exceeds 4 MiB";
    if method.is_server_streaming() {
        output.write_all(b"[\n").map_err(|_| SIZE)?;
    }
    while let Some(value) = stream.message().await.map_err(status)? {
        count += 1;
        if count > MAX_MESSAGES || (!method.is_server_streaming() && count > 1) {
            return Err("Unexpected response count or stream exceeds 128 messages".into());
        }
        if count > 1 {
            output.write_all(b",\n").map_err(|_| SIZE)?;
        }
        serde_json::to_writer_pretty(&mut output, &value).map_err(|_| SIZE)?;
    }
    if method.is_server_streaming() {
        output.write_all(b"\n]").map_err(|_| SIZE)?;
    }
    let bytes = output.0;
    if method.is_server_streaming() || count == 1 {
        let json = String::from_utf8(bytes).map_err(|_| "Invalid JSON".to_owned())?;
        let metadata = options::finish(initial, stream.trailers().await.map_err(status)?);
        Ok(Reply { json, metadata })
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
