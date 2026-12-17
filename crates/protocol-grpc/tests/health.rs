use insomnia_protocol_grpc::{invoke, local, reflect};
use std::time::Duration;
use tokio_stream::wrappers::TcpListenerStream;

const HEALTH: &str = r#"syntax = "proto3";
package grpc.health.v1;
message Input {string service=1;}
message Output {int32 status=1;}
service Health {rpc Check(Input) returns (Output);}"#;

#[tokio::test]
async fn local_schema_reflection_and_grpc_status() {
    let (_reporter, service) = tonic_health::server::health_reporter();
    let reflection = tonic_reflection::server::Builder::configure()
        .register_encoded_file_descriptor_set(tonic_health::pb::FILE_DESCRIPTOR_SET)
        .build_v1()
        .unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(
        tonic::transport::Server::builder()
            .add_service(service)
            .add_service(reflection)
            .serve_with_incoming(TcpListenerStream::new(listener)),
    );
    tokio::time::timeout(Duration::from_secs(8),async{
        let dir=tempfile::tempdir().unwrap();
        let file=dir.path().join("health.proto");
        std::fs::write(&file,HEALTH).unwrap();
        let schema=local(vec![file]).unwrap();
        let check="grpc.health.v1.Health/Check";
        assert_eq!(schema.methods().collect::<Vec<_>>(),[check]);
        let result=invoke(&schema,&address,check,"{}").await.unwrap();
        assert_eq!(serde_json::from_str::<serde_json::Value>(&result).unwrap()["status"],1);
        let schema=reflect(&address).await.unwrap();
        assert!(schema.signature("grpc.health.v1.Health/Watch").unwrap().contains("stream"));
        assert!(invoke(&schema,&address,check,"{}").await.unwrap().contains("SERVING"));
        let err=invoke(&schema,&address,check,r#"{"service":"missing"}"#).await.unwrap_err();
        assert!(err.contains("NotFound"));
        assert!(invoke(&schema,&address,check,r#"{"extra":true}"#).await.is_err());
        let file=dir.path().join("reflection.proto");
        std::fs::write(&file,r#"syntax = "proto3";
            package grpc.reflection.v1;
            message Ask {oneof message_request {string list_services=7;}}
            message Answer {message Services {repeated Info service=1;} Services list_services_response=6;}
            message Info {string name=1;}
            service ServerReflection {rpc ServerReflectionInfo(stream Ask) returns (stream Answer);}"#).unwrap();
        let bidi=local(vec![file]).unwrap();
        let method="grpc.reflection.v1.ServerReflection/ServerReflectionInfo";
        assert!(invoke(&bidi,&address,method,"{}").await.is_err());
        let replies=invoke(&bidi,&address,method,r#"[{"listServices":""},{"listServices":""}]"#).await.unwrap();
        let values=serde_json::from_str::<Vec<serde_json::Value>>(&replies).unwrap();
        assert_eq!(values.len(),2);
        assert!(values.iter().all(|v|v.to_string().contains("grpc.health.v1.Health")));
    }).await.unwrap();
    server.abort();
}

#[test]
fn imports_require_explicit_file_selection() {
    let dir = tempfile::tempdir().unwrap();
    let child = dir.path().join("types.proto");
    let file = dir.path().join("api.proto");
    std::fs::write(&child, r#"syntax = "proto3"; message Input{}"#).unwrap();
    std::fs::write(&file,r#"syntax = "proto3"; import "types.proto"; service Chat{rpc Send(stream Input) returns (stream Input);}"#).unwrap();
    assert!(local(vec![file.clone()]).is_err());
    let schema = local(vec![file, child]).unwrap();
    let binary = dir.path().join("chat.binpb");
    std::fs::write(&binary, schema.descriptor().unwrap()).unwrap();
    let schema = local(vec![binary]).unwrap();
    assert!(insomnia_protocol_grpc::Schema::from_descriptor(&[255, 0]).is_err());
    assert_eq!(
        schema.signature("Chat/Send").unwrap(),
        "stream Input → stream Input"
    );
}
