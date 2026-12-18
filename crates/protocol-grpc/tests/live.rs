use insomnia_protocol_grpc::{CallOptions, Schema, Sequence, invoke_sequence, local, reflect};
use std::time::Duration;
use tokio::{sync::mpsc, time::timeout};
use tokio_stream::wrappers::TcpListenerStream;
use tonic::{
    Request, Response, Status, Streaming,
    body::Body,
    codegen::{BoxFuture, Service},
};

fn schema(text: &str) -> Schema {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("calls.proto");
    std::fs::write(&file, text).unwrap();
    local(vec![file]).unwrap()
}

const REFLECTION: &str = r#"syntax="proto3"; package grpc.reflection.v1;
message Ask {oneof message_request {string list_services=7;}}
message Answer {message Services {repeated Info service=1;} Services list_services_response=6;}
message Info {string name=1;}
service ServerReflection {rpc ServerReflectionInfo(stream Ask) returns (stream Answer);}"#;
const BIDI: &str = "grpc.reflection.v1.ServerReflection/ServerReflectionInfo";
const QUERY: &str = r#"{"listServices":""}"#;

#[tokio::test]
async fn read_each_reply_before_sending_the_next_message() {
    let reflection = tonic_reflection::server::Builder::configure()
        .register_encoded_file_descriptor_set(tonic_health::pb::FILE_DESCRIPTOR_SET)
        .build_v1()
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(reflection)
            .serve_with_incoming(TcpListenerStream::new(listener)),
    );
    timeout(Duration::from_secs(8), async {
        let reflection = schema(REFLECTION);
        let batch = serde_json::to_string(&vec![
            serde_json::from_str::<serde_json::Value>(QUERY)
                .unwrap();
            8
        ])
        .unwrap();
        for wait_for_reply in [false, true] {
            let reply = invoke_sequence(
                &reflection,
                &origin,
                BIDI,
                &batch,
                CallOptions::default(),
                Sequence {
                    gap: Duration::from_millis(2),
                    wait_for_reply,
                    ..Default::default()
                },
            )
            .await
            .unwrap();
            assert_eq!((reply.sent, reply.received, reply.sampled), (8, 8, false));
            assert!(reply.first_ms.is_some());
            let items: Vec<serde_json::Value> = serde_json::from_str(&reply.reply.json).unwrap();
            assert_eq!(items.len(), 8);
            assert!(
                items
                    .iter()
                    .all(|i| i.to_string().contains("grpc.health.v1.Health"))
            );
        }
        let (writer, call) = reflection.open_stream(BIDI, "").unwrap();
        let writer = writer.unwrap();
        let (tx, mut rx) = mpsc::channel(1);
        let job = tokio::spawn(async move { call.run(&origin, tx).await });
        assert!(writer.send(r#"{"unknown":0}"#).is_err());
        for _ in 0..3 {
            writer.send(QUERY).unwrap();
            let answer = rx.recv().await.unwrap();
            assert!(answer.contains("grpc.health.v1.Health"));
        }
        drop(writer);
        job.await.unwrap().unwrap();
        assert_eq!(rx.recv().await, None);
    })
    .await
    .unwrap();
    server.abort();
}

#[tokio::test]
async fn server_stream_shows_changes_before_completion_and_can_be_cancelled() {
    use tonic_health::ServingStatus;
    let (reporter, health) = tonic_health::server::health_reporter();
    let reflection = tonic_reflection::server::Builder::configure()
        .register_encoded_file_descriptor_set(tonic_health::pb::FILE_DESCRIPTOR_SET)
        .build_v1()
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(health)
            .add_service(reflection)
            .serve_with_incoming(TcpListenerStream::new(listener)),
    );
    timeout(Duration::from_secs(8), async {
        let schema = reflect(&origin).await.unwrap();
        assert!(
            schema
                .open_stream("grpc.health.v1.Health/Check", "{}")
                .is_err()
        );
        let (writer, call) = schema
            .open_stream("grpc.health.v1.Health/Watch", "{}")
            .unwrap();
        assert!(writer.is_none());
        let (tx, mut rx) = mpsc::channel(1);
        let job = tokio::spawn(async move { call.run(&origin, tx).await });
        assert!(rx.recv().await.unwrap().contains("SERVING"));
        reporter
            .set_service_status("", ServingStatus::NotServing)
            .await;
        assert!(rx.recv().await.unwrap().contains("NOT_SERVING"));
        job.abort();
        assert!(job.await.unwrap_err().is_cancelled());
        assert_eq!(rx.recv().await, None);
    })
    .await
    .unwrap();
    server.abort();
}

#[tokio::test]
async fn batch_limits_and_direction_errors_precede_connection() {
    let s = schema(REFLECTION);
    let addr = "http://127.0.0.1:1";
    assert!(s.validate_batch(addr, BIDI, QUERY).is_err());
    assert!(
        s.validate_batch(addr, BIDI, &format!("[{}]", vec![QUERY; 129].join(",")))
            .is_err()
    );
    assert!(s.validate_batch(addr, BIDI, "[{\"wrong\":1}]").is_err());
    assert!(s.validate_batch("bad", BIDI, "[]").is_err());
    let result = invoke_sequence(
        &s,
        addr,
        BIDI,
        "[]",
        CallOptions::default(),
        Sequence {
            take: Some(1),
            ..Default::default()
        },
    )
    .await;
    assert!(result.err().unwrap().contains("server stream"));
}
#[test]
fn sender_backpressure_and_invalid_messages_do_not_enqueue_extra_data() {
    let (writer, call) = schema(REFLECTION).open_stream(BIDI, "").unwrap();
    let writer = writer.unwrap();
    assert!(writer.send("[").is_err());
    assert!(writer.send(&"a".repeat(1024 * 1024 + 1)).is_err());
    for _ in 0..4 {
        writer.send(QUERY).unwrap();
    }
    assert!(writer.send(QUERY).unwrap_err().contains("busy"));
    drop(call);
    assert!(writer.send(QUERY).unwrap_err().contains("closed"));
}

#[derive(Clone, prost::Message)]
struct Number {
    #[prost(int32, tag = "1")]
    value: i32,
}
#[derive(Clone)]
struct Sum;
impl tonic::server::NamedService for Sum {
    const NAME: &'static str = "Sum";
}
impl tonic::server::ClientStreamingService<Number> for Sum {
    type Response = Number;
    type Future = BoxFuture<Response<Number>, Status>;
    fn call(&mut self, req: Request<Streaming<Number>>) -> Self::Future {
        Box::pin(async move {
            if req.metadata().get("x-team").and_then(|v| v.to_str().ok()) != Some("qa") {
                return Err(Status::invalid_argument("missing metadata"));
            }
            let mut messages = req.into_inner();
            let mut value = 0;
            while let Some(n) = messages.message().await? {
                value += n.value;
            }
            let mut response = Response::new(Number { value });
            response
                .metadata_mut()
                .insert("x-reply", "accepted".parse().unwrap());
            Ok(response)
        })
    }
}
impl Service<http::Request<Body>> for Sum {
    type Response = http::Response<Body>;
    type Error = std::convert::Infallible;
    type Future = BoxFuture<Self::Response, Self::Error>;
    fn poll_ready(
        &mut self,
        _: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Result<(), Self::Error>> {
        std::task::Poll::Ready(Ok(()))
    }
    fn call(&mut self, req: http::Request<Body>) -> Self::Future {
        Box::pin(async move {
            let mut grpc = tonic::server::Grpc::new(tonic_prost::ProstCodec::default());
            Ok(grpc.client_streaming(Sum, req).await)
        })
    }
}

#[tokio::test]
async fn half_close_allows_client_stream_to_receive_its_final_reply() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(Sum)
            .serve_with_incoming(TcpListenerStream::new(listener)),
    );
    timeout(Duration::from_secs(8), async {
        let schema = schema(
            r#"syntax="proto3"; message Number{ int32 value=1; }
            service Sum{rpc Total(stream Number) returns(Number);}"#,
        );
        let batch = r#"[{"value":12},{"value":30}]"#;
        let opts = CallOptions::parse(r#"{"x-team":"qa"}"#, "5").unwrap();
        let reply = invoke_sequence(
            &schema,
            &origin,
            "Sum/Total",
            batch,
            opts,
            Sequence {
                gap: Duration::from_millis(4),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!((reply.sent, reply.received, reply.sampled), (2, 1, false));
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&reply.reply.json).unwrap()["value"],
            42
        );
        assert!(reply.reply.metadata.contains("accepted"));
        let (writer, call) = schema.open_stream("Sum/Total", "").unwrap();
        let writer = writer.unwrap();
        let (tx, mut rx) = mpsc::channel(1);
        let opts = insomnia_protocol_grpc::CallOptions::parse(r#"{"x-team":"qa"}"#, "5").unwrap();
        let job = tokio::spawn(async move { call.run_with(&origin, tx, opts).await });
        writer.send(r#"{"value":12}"#).unwrap();
        writer.send(r#"{"value":30}"#).unwrap();
        drop(writer);
        let result = rx.recv().await.unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&result).unwrap()["value"],
            42
        );
        assert!(job.await.unwrap().unwrap().contains("accepted"));
    })
    .await
    .unwrap();
    server.abort();
}
