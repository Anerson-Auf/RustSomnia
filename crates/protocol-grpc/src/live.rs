use super::*;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;

/// A bounded input queue. Dropping the last handle half-closes the request.
pub struct Writer {
    input: MessageDescriptor,
    tx: mpsc::Sender<DynamicMessage>,
}

impl Writer {
    pub fn send(&self, text: &str) -> Result<()> {
        if text.len() > 1024 * 1024 {
            return Err("Request exceeds 1 MiB".into());
        }
        let value: Value = serde_json::from_str(text).map_err(|_| "Invalid JSON")?;
        let message = DynamicMessage::deserialize(self.input.clone(), value)
            .map_err(|_| "JSON does not match the request type")?;
        self.tx.try_send(message).map_err(|error| match error {
            mpsc::error::TrySendError::Full(_) => "Stream busy. Try again".to_owned(),
            mpsc::error::TrySendError::Closed(_) => "Stream closed".to_owned(),
        })
    }
}

/// Run on a worker and drop the future to cancel the whole RPC.
pub struct StreamCall {
    input: mpsc::Receiver<DynamicMessage>,
    method: MethodDescriptor,
    path: http::uri::PathAndQuery,
}

impl Schema {
    pub fn streaming(&self, name: &str) -> Option<(bool, bool)> {
        let method = self.methods.get(name)?;
        Some((method.is_client_streaming(), method.is_server_streaming()))
    }

    /// Server-only streams take one initial request. For client streams the
    /// caller decides when to send the first message and when to half-close.
    pub fn open_stream(&self, name: &str, initial: &str) -> Result<(Option<Writer>, StreamCall)> {
        let method = self.methods.get(name).ok_or("Select a method")?.clone();
        if !method.is_client_streaming() && !method.is_server_streaming() {
            return Err("Select a streaming method".into());
        }
        let path = format!("/{name}")
            .parse()
            .map_err(|_| "Invalid method name")?;
        let (tx, input) = mpsc::channel(4);
        let writer = Writer {
            tx,
            input: method.input(),
        };
        let outgoing = if method.is_client_streaming() {
            Some(writer)
        } else {
            writer.send(initial)?;
            None
        };
        Ok((
            outgoing,
            StreamCall {
                input,
                method,
                path,
            },
        ))
    }
}

impl StreamCall {
    pub async fn run(self, address: &str, replies: mpsc::Sender<String>) -> Result<()> {
        self.run_with(address, replies, CallOptions::default())
            .await
            .map(|_| ())
    }

    pub async fn run_with(
        self,
        address: &str,
        replies: mpsc::Sender<String>,
        options: CallOptions,
    ) -> Result<String> {
        options::bounded(options.limit, self.drive(address, replies, options)).await
    }

    async fn drive(
        self,
        address: &str,
        replies: mpsc::Sender<String>,
        options: CallOptions,
    ) -> Result<String> {
        let mut grpc = Grpc::new(connect(address).await?).max_decoding_message_size(MAX);
        grpc.ready()
            .await
            .map_err(|_| "gRPC channel is not ready")?;
        let response = grpc
            .streaming(
                options.wrap(ReceiverStream::new(self.input)),
                self.path,
                DynamicCodec(self.method.output()),
            )
            .await
            .map_err(status)?;
        let initial = options::display(response.metadata());
        let mut stream = response.into_inner();
        let mut received = false;
        while let Some(value) = stream.message().await.map_err(status)? {
            if received && !self.method.is_server_streaming() {
                return Err("Unexpected response count".into());
            }
            received = true;
            let mut output = BoundedJson(Vec::new());
            serde_json::to_writer_pretty(&mut output, &value)
                .map_err(|_| "Response exceeds 4 MiB")?;
            let text = String::from_utf8(output.0).map_err(|_| "Invalid JSON")?;
            replies.send(text).await.map_err(|_| "Stream closed")?;
        }
        if !received && !self.method.is_server_streaming() {
            return Err("Missing unary response".into());
        }
        Ok(options::finish(
            initial,
            stream.trailers().await.map_err(status)?,
        ))
    }
}
