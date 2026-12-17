use super::*;
use insomnia_protocol_grpc as rpc;

pub(in crate::workspace_view) struct Unary {
    pub schema: Arc<rpc::Schema>,
    pub address: String,
    pub method: String,
    pub body: String,
    pub metadata: String,
    pub deadline: String,
}
impl Unary {
    pub(in crate::workspace_view) fn validate(&self) -> Result<(), String> {
        rpc::CallOptions::parse(&self.metadata, &self.deadline)?;
        self.schema.validate_unary(&self.method, &self.body)
    }

    pub(super) async fn execute(
        &self,
        plan: &Plan,
        index: usize,
        expected: Option<&str>,
    ) -> Outcome {
        let target = plan.order[index];
        let step = &plan.targets[target].step;
        let start = std::time::Instant::now();
        let reply = tokio::time::timeout(plan.timeout, async {
            let options = rpc::CallOptions::parse(&self.metadata, &self.deadline)?;
            rpc::invoke_with(
                &self.schema,
                &self.address,
                &self.method,
                &self.body,
                options,
            )
            .await
        })
        .await;
        let elapsed_ms = start.elapsed().as_millis() as u64;
        let mut record = engine::Record {
            number: index + 1,
            target,
            status: None,
            elapsed_ms,
            bytes: 0,
            issue: None,
            success: false,
        };
        let (failure, preview) = match reply {
            Ok(Ok(reply)) => {
                let body = reply.json.into_bytes();
                let body_size = body.len() as u64;
                let response = ExecutionResponse {
                    status: 0,
                    headers: vec![],
                    body,
                    body_size,
                    headers_elapsed: Duration::ZERO,
                    dns: Duration::ZERO,
                    connect: Duration::ZERO,
                    details: String::new(),
                    full_body: None,
                    elapsed: start.elapsed(),
                };
                record.status = Some(0);
                record.bytes = body_size;
                record.issue = step.check(&response, elapsed_ms, expected).err();
                record.success = record.issue.is_none();
                (None, Some(engine::preview(&response)))
            }
            Ok(Err(_)) => (Some("gRPC call failed"), None),
            Err(_) => (Some("gRPC call timed out"), None),
        };
        if let Some(message) = failure {
            record.issue = Some(message);
        }
        Outcome {
            record,
            preview,
            ..Default::default()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use tokio_stream::wrappers::TcpListenerStream;
    #[tokio::test]
    async fn unary_health_check_and_failed_assertion() {
        let (_reporter, service) = tonic_health::server::health_reporter();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let task = tokio::spawn(
            tonic::transport::Server::builder()
                .add_service(service)
                .serve_with_incoming(TcpListenerStream::new(listener)),
        );
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("health.proto");
        std::fs::write(&file,r#"syntax = "proto3";
            package grpc.health.v1;
            message Input {string service=1;}
            message Output {int32 status=1;}
            service Health {rpc Check(Input) returns (Output);rpc Watch(Input) returns (stream Output);}"#).unwrap();
        let schema = Arc::new(rpc::local(vec![file]).unwrap());
        assert!(
            schema
                .validate_unary("grpc.health.v1.Health/Watch", "{}")
                .is_err()
        );
        let unary = Arc::new(Unary {
            schema,
            address,
            method: "grpc.health.v1.Health/Check".into(),
            body: "{}".into(),
            metadata: r#"{"x-test":"private"}"#.into(),
            deadline: "3".into(),
        });
        unary.validate().unwrap();
        for (value, ok) in [("1", true), ("2", false)] {
            let step = scenario::Step {
                pointer: "/status".into(),
                expected: value.into(),
                ..Default::default()
            };
            let plan = Plan {
                targets: Arc::new(vec![Target {
                    rpc: Some(unary.clone()),
                    step,
                    ..Default::default()
                }]),
                order: vec![0].into(),
                timeout: Duration::from_secs(4),
                ..Default::default()
            };
            let result = unary.execute(&plan, 0, None).await;
            assert_eq!(result.record.status, Some(0));
            assert_eq!(result.record.success, ok);
            assert!(!result.preview.unwrap().contains("private"));
        }
        task.abort()
    }
}
